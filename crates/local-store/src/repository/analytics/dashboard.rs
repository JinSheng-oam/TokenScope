use super::super::models::{
    DailyUsage, DashboardObservations, DashboardQuery, DashboardSnapshot, RemoteDailyUsage,
    SourceHealth,
};
use super::super::rollup::{daily_rows, Source};
use super::super::LocalStore;
use crate::error::{pos_u64, Result, StoreError};
use crate::schema;
use rusqlite::params;
use std::time::Instant;

fn read_daily_usage(row: &rusqlite::Row<'_>, offset: usize) -> Result<DailyUsage> {
    let records = pos_u64(row.get(offset + 7)?)?;
    let priced = pos_u64(row.get(offset + 8)?)?;
    Ok(DailyUsage {
        date: row.get(offset)?,
        total_tokens: pos_u64(row.get(offset + 1)?)?,
        input_tokens: pos_u64(row.get(offset + 2)?)?,
        output_tokens: pos_u64(row.get(offset + 3)?)?,
        cache_read_tokens: pos_u64(row.get(offset + 4)?)?,
        cache_write_tokens: pos_u64(row.get(offset + 5)?)?,
        unclassified_tokens: pos_u64(row.get(offset + 6)?)?,
        record_count: records,
        priced_records: priced,
        unpriced_records: records
            .checked_sub(priced)
            .ok_or(StoreError::IntegerOutOfRange)?,
        estimated_cost_microusd: if priced > 0 {
            Some(row.get(offset + 9)?)
        } else {
            None
        },
    })
}

impl LocalStore {
    /// Read-only dashboard aggregate. Daily ranges are calculated by the Agent
    /// with the device IANA timezone, so DST boundaries are not assumed to be 24h.
    pub fn dashboard_snapshot(&self, query: DashboardQuery<'_>) -> Result<DashboardSnapshot> {
        self.dashboard_snapshot_with_details(query, true)
    }

    pub(super) fn dashboard_snapshot_with_details(
        &self,
        query: DashboardQuery<'_>,
        include_details: bool,
    ) -> Result<DashboardSnapshot> {
        let DashboardQuery {
            range,
            from_ms,
            to_ms,
            daily_ranges,
            generated_at_ms,
            time_zone,
            time_zone_valid,
            session_offset,
        } = query;
        if !["today", "7d", "30d", "all", "custom"].contains(&range)
            || generated_at_ms < 0
            || to_ms.is_some_and(|v| v < 0)
            || from_ms.is_some_and(|v| v < 0)
            || from_ms.zip(to_ms).is_some_and(|(a, b)| a >= b)
            || daily_ranges.len() > 3_660
        {
            return Err(StoreError::InvalidInput("dashboard query"));
        }
        let transaction = self.conn.unchecked_transaction()?;
        let data_revision = self.dashboard_revisions()?.0;
        let identity = self.identity()?;
        let owner_device_id = identity
            .as_ref()
            .map(|v| v.device_id.as_str())
            .unwrap_or("");
        let daily_started = Instant::now();
        let (daily, remote_daily) = self.daily_usage(owner_device_id, daily_ranges)?;
        if std::env::var_os("TOKENSCOPE_DASHBOARD_PROFILE").is_some() {
            eprintln!("daily: {:?}", daily_started.elapsed());
        }
        let source_health = self.source_health()?;
        let profile = std::env::var_os("TOKENSCOPE_DASHBOARD_PROFILE").is_some();
        macro_rules! timed {
            ($label:literal, $expr:expr) => {{
                let started = Instant::now();
                let value = $expr;
                if profile {
                    eprintln!("dashboard {}: {:?}", $label, started.elapsed());
                }
                value
            }};
        }
        let remote = timed!("remote_grouped", self.remote_dashboard(from_ms, to_ms)?);
        let (local, unassigned, account_global) = timed!(
            "usage_totals_by_scope",
            self.usage_totals_by_scope(owner_device_id, from_ms, to_ms)?
        );
        let mut snapshot = DashboardSnapshot {
            data_revision,
            schema_version: schema::VERSION,
            generated_at_ms,
            range: range.into(),
            range_start_ms: from_ms,
            range_end_ms: to_ms,
            time_zone,
            time_zone_valid,
            identity: identity.clone(),
            local,
            remote: remote.total,
            remote_by_device: remote.devices,
            remote_by_tool: remote.tools,
            remote_by_model: remote.models,
            remote_by_project: remote.projects,
            unassigned,
            account_global,
            by_tool: timed!(
                "by_tool",
                self.usage_breakdown("tool_id", owner_device_id, "device_local", from_ms, to_ms)?
            ),
            by_model: timed!(
                "by_model",
                self.usage_breakdown("model_id", owner_device_id, "device_local", from_ms, to_ms)?
            ),
            model_activity: if include_details {
                timed!(
                    "model_activity",
                    self.model_activity_breakdown(from_ms, to_ms)?
                )
            } else {
                Vec::new()
            },
            by_project: timed!(
                "by_project",
                self.usage_breakdown(
                    "project_id",
                    owner_device_id,
                    "device_local",
                    from_ms,
                    to_ms
                )?
            ),
            session_usage: timed!(
                "session_usage",
                self.session_usage_page(
                    owner_device_id,
                    from_ms,
                    to_ms,
                    session_offset,
                    if include_details { 50 } else { 10 },
                    include_details
                )?
            ),
            daily,
            remote_daily,
            source_health,
            antigravity_quota: timed!("antigravity_quota", self.antigravity_quota_snapshots(200)?),
            codex_quota: timed!("codex_quota", self.codex_quota_snapshots(32)?),
            antigravity_activity: timed!(
                "antigravity_activity",
                self.antigravity_activity_summary()?
            ),
            sync_status: timed!("sync_status", self.sync_outbox_status(generated_at_ms)?),
        };
        timed!(
            "remote_pricing",
            self.estimate_remote_dashboard_costs(&mut snapshot, from_ms, to_ms, daily_ranges)?
        );
        transaction.commit()?;
        Ok(snapshot)
    }
    /// Constant-size polling, independent of the number of usage records.
    pub fn dashboard_revisions(&self) -> Result<(u64, u64)> {
        let (full, observations): (i64, i64) = self.conn.query_row(
            "SELECT full_revision,observation_revision FROM dashboard_revisions WHERE singleton=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok((pos_u64(full)?, pos_u64(observations)?))
    }

    pub fn dashboard_observations(&self, now: i64) -> Result<DashboardObservations> {
        let transaction = self.conn.unchecked_transaction()?;
        let observations = DashboardObservations {
            observed_at_ms: now,
            source_health: self.source_health()?,
            codex_quota: self.codex_quota_snapshots(32)?,
            antigravity_quota: self.antigravity_quota_snapshots(200)?,
            sync_status: self.sync_outbox_status(now)?,
        };
        transaction.commit()?;
        Ok(observations)
    }

    fn source_health(&self) -> Result<Vec<SourceHealth>> {
        let mut stmt = self.conn.prepare(
            "WITH health AS (
                SELECT tool_id, MAX(last_scan_ms) AS latest_scan,
                       MAX(last_complete_scan_ms) AS latest_complete, COUNT(*) AS source_count
                FROM source_checkpoints GROUP BY tool_id
             )
             SELECT h.tool_id, h.latest_scan, h.latest_complete,
                    (SELECT s.last_status FROM source_checkpoints s
                     WHERE s.tool_id=h.tool_id AND s.last_scan_ms=h.latest_scan
                     ORDER BY s.source_key DESC LIMIT 1),
                    h.source_count
             FROM health h ORDER BY h.tool_id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(SourceHealth {
                tool_id: r.get(0)?,
                last_scan_ms: r.get(1)?,
                last_complete_scan_ms: r.get(2)?,
                status: r.get(3)?,
                source_count: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The Agent supplies actual timezone boundaries (including DST days).
    /// Two batched range joins replace one full aggregate call per calendar day.
    fn daily_usage(
        &self,
        owner: &str,
        ranges: &[(String, i64, i64)],
    ) -> Result<(Vec<DailyUsage>, Vec<RemoteDailyUsage>)> {
        for (date, start, end) in ranges {
            if date.len() != 10 || *start < 0 || end <= start {
                return Err(StoreError::InvalidInput("dashboard daily range"));
            }
        }
        let ranges_json = serde_json::to_string(ranges)
            .map_err(|_| StoreError::InvalidInput("dashboard daily ranges"))?;
        let local_rows = daily_rows(Source::Local);
        let mut stmt = self.conn.prepare(&format!(
            "{local_rows} SELECT d.day,COALESCE(SUM(p.tokens),0),
             COALESCE(SUM(p.input),0),COALESCE(SUM(p.output),0),
             COALESCE(SUM(p.cache_read),0),COALESCE(SUM(p.cache_write),0),
             COALESCE(SUM(p.unclassified),0),COALESCE(SUM(p.records),0),
             COALESCE(SUM(p.priced),0),COALESCE(SUM(p.cost),0)
             FROM ranges d LEFT JOIN points p ON p.day_idx=d.day_idx
             GROUP BY d.day_idx ORDER BY CAST(d.day_idx AS INTEGER)"
        ))?;
        let mut rows = stmt.query(params![ranges_json, owner])?;
        let mut local = Vec::with_capacity(ranges.len());
        while let Some(row) = rows.next()? {
            local.push(read_daily_usage(row, 0)?);
        }
        let remote_rows = daily_rows(Source::Remote);
        let mut stmt = self.conn.prepare(&format!(
            "{remote_rows} SELECT p.owner,d.day,SUM(p.tokens),SUM(p.input),SUM(p.output),
             SUM(p.cache_read),SUM(p.cache_write),SUM(p.unclassified),SUM(p.records),
             SUM(p.priced),SUM(p.cost)
             FROM ranges d JOIN points p ON p.day_idx=d.day_idx
             GROUP BY p.owner,d.day_idx ORDER BY p.owner,CAST(d.day_idx AS INTEGER)"
        ))?;
        let mut rows = stmt.query([ranges_json])?;
        let mut remote = Vec::new();
        while let Some(row) = rows.next()? {
            remote.push(RemoteDailyUsage {
                owner_device_id: row.get(0)?,
                usage: read_daily_usage(row, 1)?,
            });
        }
        Ok((local, remote))
    }
}
