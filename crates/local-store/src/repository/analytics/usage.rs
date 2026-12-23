use super::super::models::{
    tool_display_name, BudgetUsageTotals, ModelActivityBreakdown, ToolUsageOverview,
    UsageBreakdown, UsageOverview, UsageTotals,
};
use super::super::pricing::{PriceBookCache, RATE_SCALE};
use super::super::rollup::{usage_rows, Source, UNTIMED};
use super::super::{LocalStore, PROJECT_LABEL_TOOL_ID};
use crate::error::{pos_u64, Result, StoreError};
use rusqlite::params;
use std::collections::{BTreeMap, HashMap};

fn sorted_tool_ids(tool_tokens: BTreeMap<String, u64>) -> Vec<String> {
    let mut entries: Vec<(String, u64)> = tool_tokens.into_iter().collect();
    entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    entries.into_iter().map(|(tool_id, _)| tool_id).collect()
}

pub(super) fn cache_savings_by_owner(
    conn: &rusqlite::Connection,
    source: Source,
    owner_device_id: Option<&str>,
    from_ms: Option<i64>,
    to_ms: Option<i64>,
) -> Result<(Option<i64>, HashMap<String, i64>)> {
    let rows = usage_rows(source, from_ms, to_ms);
    let local_owner_clause = if matches!(source, Source::Local) {
        " AND owner_device_id=?1"
    } else {
        ""
    };
    let sql = format!(
        "{rows} SELECT owner_device_id,tool_id,NULLIF(model_key,char(0)),SUM(cache_read_tokens)
         FROM usage_rows WHERE scope='device_local'{local_owner_clause}
         GROUP BY owner_device_id,tool_id,model_key HAVING SUM(cache_read_tokens)>0"
    );
    let mut statement = conn.prepare(&sql)?;
    let mut results = HashMap::<String, i64>::new();
    let mut prices = PriceBookCache::new(conn)?;
    let mut matched = false;
    let mut total = 0_i64;
    let mut rows = if matches!(source, Source::Local) {
        statement.query([owner_device_id.unwrap_or_default()])?
    } else {
        statement.query([])?
    };
    while let Some(row) = rows.next()? {
        let owner: String = row.get(0)?;
        let tool: Option<String> = row.get(1)?;
        let model: Option<String> = row.get(2)?;
        let tokens: i64 = row.get(3)?;
        let (Some(tool), Some(model)) = (tool, model) else {
            continue;
        };
        let Some(delta) = prices.cache_read_savings_delta(&tool, &model)? else {
            continue;
        };
        matched = true;
        let savings = cache_savings_amount(tokens, delta)?;
        total = total
            .checked_add(savings)
            .ok_or(StoreError::IntegerOutOfRange)?;
        let owner_total = results.entry(owner).or_default();
        *owner_total = owner_total
            .checked_add(savings)
            .ok_or(StoreError::IntegerOutOfRange)?;
    }
    Ok((matched.then_some(total), results))
}

pub(super) fn cache_savings_total(
    conn: &rusqlite::Connection,
    source: Source,
    owner_device_id: Option<&str>,
    from_ms: Option<i64>,
    to_ms: Option<i64>,
) -> Result<Option<i64>> {
    let rows = usage_rows(source, from_ms, to_ms);
    let owner_filter = if matches!(source, Source::Local) {
        " AND owner_device_id=?1"
    } else {
        ""
    };
    let sql = format!(
        "{rows} SELECT tool_id,NULLIF(model_key,char(0)),SUM(cache_read_tokens)
         FROM usage_rows WHERE scope='device_local'{owner_filter}
         GROUP BY tool_id,model_key HAVING SUM(cache_read_tokens)>0"
    );
    let mut statement = conn.prepare(&sql)?;
    let mut prices = PriceBookCache::new(conn)?;
    let mut matched = false;
    let mut total = 0_i64;
    let mut groups = if matches!(source, Source::Local) {
        statement.query([owner_device_id.unwrap_or_default()])?
    } else {
        statement.query([])?
    };
    while let Some(row) = groups.next()? {
        let tool: Option<String> = row.get(0)?;
        let model: Option<String> = row.get(1)?;
        let tokens: i64 = row.get(2)?;
        let (Some(tool), Some(model)) = (tool, model) else {
            continue;
        };
        let Some(delta) = prices.cache_read_savings_delta(&tool, &model)? else {
            continue;
        };
        matched = true;
        total = total
            .checked_add(cache_savings_amount(tokens, delta)?)
            .ok_or(StoreError::IntegerOutOfRange)?;
    }
    Ok(matched.then_some(total))
}

fn cache_savings_amount(tokens: i64, delta: i64) -> Result<i64> {
    let numerator = i128::from(tokens)
        .checked_mul(i128::from(delta))
        .and_then(|value| value.checked_add(RATE_SCALE / 2))
        .ok_or(StoreError::IntegerOutOfRange)?;
    numerator
        .checked_div(RATE_SCALE)
        .and_then(|value| i64::try_from(value).ok())
        .ok_or(StoreError::IntegerOutOfRange)
}
impl LocalStore {
    pub fn budget_usage_by_tool(
        &self,
        owner_device_id: &str,
        from_ms: i64,
        to_ms: i64,
    ) -> Result<Vec<BudgetUsageTotals>> {
        if from_ms < 0 || to_ms <= from_ms {
            return Err(StoreError::InvalidInput("budget time range"));
        }
        let rows = usage_rows(Source::Local, Some(from_ms), Some(to_ms));
        let mut statement = self.conn.prepare(&format!(
            "{rows} SELECT tool_id,COALESCE(SUM(cost),0),COALESCE(SUM(priced),0),
                    COALESCE(SUM(records-priced),0)
             FROM usage_rows WHERE owner_device_id=?1 AND scope='device_local'
             GROUP BY tool_id ORDER BY tool_id"
        ))?;
        let values = statement.query_map([owner_device_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })?;
        values
            .map(|row| {
                let (tool_id, spent_microusd, priced_records, unpriced_records) = row?;
                Ok(BudgetUsageTotals {
                    tool_id,
                    spent_microusd,
                    priced_records: pos_u64(priced_records)?,
                    unpriced_records: pos_u64(unpriced_records)?,
                })
            })
            .collect()
    }

    pub fn earliest_dashboard_event_ms(&self, owner_device_id: &str) -> Result<Option<i64>> {
        let (local, remote): (Option<i64>, Option<i64>) = self.conn.query_row(
            "SELECT
                (SELECT MIN(event_at_ms) FROM usage_records
                 WHERE owner_dict_id=(SELECT id FROM usage_text_dict WHERE val=?1) AND scope='device_local' AND is_deleted=0),
                (SELECT MIN(json_extract(payload_json,'$.event_at_ms')) FROM remote_usage_cache
                 WHERE is_deleted=0 AND json_extract(payload_json,'$.scope')='device_local')",
            [owner_device_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok(local.into_iter().chain(remote).min())
    }

    /// Aggregates local `device_local`, `unknown`, and `account_global` totals
    /// in a single table scan instead of three separate range queries.
    pub(super) fn usage_totals_by_scope(
        &self,
        owner_device_id: &str,
        from_ms: Option<i64>,
        to_ms: Option<i64>,
    ) -> Result<(UsageTotals, UsageTotals, UsageTotals)> {
        let source = usage_rows(Source::Local, from_ms, to_ms);
        let mut stmt = self.conn.prepare(&format!(
            "{source} SELECT scope, \
             COALESCE(SUM(input_uncached_tokens + cache_read_tokens + cache_write_tokens + output_tokens + unclassified_tokens),0), \
             COALESCE(SUM(input_uncached_tokens),0), COALESCE(SUM(cache_read_tokens),0), \
             COALESCE(SUM(cache_write_tokens),0), COALESCE(SUM(output_tokens),0), \
             COALESCE(SUM(unclassified_tokens),0), COALESCE(SUM(COALESCE(reasoning_tokens,0)),0), \
             SUM(reasoning_known), SUM(records), SUM(cost), SUM(priced), SUM(records-priced), \
             SUM(exact), SUM(aggregate), SUM(estimated), SUM(unknown) \
             FROM usage_rows WHERE owner_device_id=?1 \
             AND scope IN ('device_local','unknown','account_global') \
             GROUP BY scope",
        ))?;
        let mut local = UsageTotals::default();
        let mut unassigned = UsageTotals::default();
        let mut account_global = UsageTotals::default();
        let mut rows = stmt.query([owner_device_id])?;
        while let Some(r) = rows.next()? {
            let scope: String = r.get(0)?;
            let priced = r.get::<_, i64>(11)?;
            let cost = r.get::<_, i64>(10)?;
            let totals = UsageTotals {
                total_tokens: pos_u64(r.get(1)?)?,
                input_tokens: pos_u64(r.get(2)?)?,
                cache_read_tokens: pos_u64(r.get(3)?)?,
                cache_write_tokens: pos_u64(r.get(4)?)?,
                output_tokens: pos_u64(r.get(5)?)?,
                unclassified_tokens: pos_u64(r.get(6)?)?,
                reasoning_tokens: pos_u64(r.get(7)?)?,
                reasoning_known_records: pos_u64(r.get(8)?)?,
                record_count: pos_u64(r.get(9)?)?,
                estimated_cost_microusd: if priced > 0 { Some(cost) } else { None },
                estimated_cache_savings_microusd: None,
                priced_records: pos_u64(priced)?,
                unpriced_records: pos_u64(r.get(12)?)?,
                exact_records: pos_u64(r.get(13)?)?,
                aggregate_records: pos_u64(r.get(14)?)?,
                estimated_records: pos_u64(r.get(15)?)?,
                unknown_precision_records: pos_u64(r.get(16)?)?,
            };
            match scope.as_str() {
                "device_local" => local = totals,
                "unknown" => unassigned = totals,
                "account_global" => account_global = totals,
                _ => {}
            }
        }
        local.estimated_cache_savings_microusd = cache_savings_by_owner(
            &self.conn,
            Source::Local,
            Some(owner_device_id),
            from_ms,
            to_ms,
        )?
        .0;
        Ok((local, unassigned, account_global))
    }

    /// Bounded aggregate used by the diagnostics panel; never builds the full
    /// dashboard projection or scans per-record history in application memory.
    pub fn usage_overview(&self) -> Result<UsageOverview> {
        let mut stmt = self.conn.prepare(
            "SELECT tool_id, \
             COALESCE(SUM(input_uncached_tokens + cache_read_tokens + cache_write_tokens + output_tokens + unclassified_tokens),0), \
             COUNT(*), MAX(event_at_ms) \
             FROM usage_records WHERE scope='device_local' AND is_deleted=0 \
             AND owner_dict_id=(SELECT id FROM usage_text_dict WHERE val=(SELECT device_id FROM local_identity WHERE singleton=1)) \
             GROUP BY tool_id ORDER BY 2 DESC,1",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, Option<i64>>(3)?,
            ))
        })?;
        let mut overview = UsageOverview::default();
        for row in rows {
            let (tool_id, total, count, last_event_at_ms) = row?;
            let total = pos_u64(total)?;
            let count = pos_u64(count)?;
            overview.total_tokens = overview.total_tokens.saturating_add(total);
            overview.record_count = overview.record_count.saturating_add(count);
            if let (Some(current), Some(next)) = (overview.last_event_at_ms, last_event_at_ms) {
                overview.last_event_at_ms = Some(current.max(next));
            } else if overview.last_event_at_ms.is_none() {
                overview.last_event_at_ms = last_event_at_ms;
            }
            overview.tools.push(ToolUsageOverview {
                tool_id,
                total_tokens: total,
                record_count: count,
                last_event_at_ms,
            });
        }
        Ok(overview)
    }

    pub(super) fn usage_breakdown(
        &self,
        column: &'static str,
        owner_device_id: &str,
        scope: &str,
        from_ms: Option<i64>,
        to_ms: Option<i64>,
    ) -> Result<Vec<UsageBreakdown>> {
        // `column` is a compile-time allowlist supplied only by dashboard_snapshot.
        if !["tool_id", "model_id", "project_id"].contains(&column) {
            return Err(StoreError::InvalidInput("dashboard breakdown column"));
        }
        let dimension = match column {
            "model_id" => "NULLIF(model_key,char(0))",
            "project_id" => "NULLIF(project_key,char(0))",
            _ => "tool_id",
        };
        let include_tools = column == "project_id";
        let group_by = if include_tools { "1, 2" } else { "1" };
        let tool_expr = if include_tools { "tool_id" } else { "''" };
        let source = usage_rows(Source::Local, from_ms, to_ms);
        let sql = format!(
            "{source} SELECT {dimension}, {tool_expr}, SUM(records), \
             COALESCE(SUM(input_uncached_tokens + cache_read_tokens + cache_write_tokens + output_tokens + unclassified_tokens),0), \
             SUM(cost), SUM(priced), SUM(exact), SUM(aggregate), SUM(estimated), SUM(unknown), \
             SUM(CASE WHEN hour={UNTIMED} THEN records ELSE 0 END) \
             FROM usage_rows WHERE owner_device_id=?1 AND scope=?2 \
             GROUP BY {group_by}"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![owner_device_id, scope], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, i64>(9)?,
                r.get::<_, i64>(10)?,
            ))
        })?;
        #[derive(Default)]
        struct BreakdownAccum {
            count: i64,
            total: i64,
            cost: i64,
            priced: i64,
            exact: i64,
            aggregate: i64,
            estimated: i64,
            unknown: i64,
            untimed: i64,
            tool_tokens: BTreeMap<String, u64>,
        }
        let mut grouped = BTreeMap::<Option<String>, BreakdownAccum>::new();
        for row in rows {
            let (
                raw_key,
                tool_id,
                count,
                total,
                cost,
                priced,
                exact,
                aggregate,
                estimated,
                unknown,
                untimed,
            ) = row?;
            let entry = grouped.entry(raw_key).or_default();
            entry.count += count;
            entry.total += total;
            entry.cost += cost;
            entry.priced += priced;
            entry.exact += exact;
            entry.aggregate += aggregate;
            entry.estimated += estimated;
            entry.unknown += unknown;
            entry.untimed += untimed;
            if include_tools {
                if let Some(tool) = tool_id.filter(|id| !id.is_empty()) {
                    let tokens = pos_u64(total)?;
                    *entry.tool_tokens.entry(tool).or_default() += tokens;
                }
            }
        }
        let mut ordered: Vec<_> = grouped.into_iter().collect();
        ordered.sort_by(|a, b| b.1.total.cmp(&a.1.total).then_with(|| a.0.cmp(&b.0)));
        let project_names = if column == "project_id" {
            Some(self.project_display_names_map()?)
        } else {
            None
        };
        let mut result = Vec::with_capacity(ordered.len());
        for (raw_key, acc) in ordered {
            let (key, label) = match (column, raw_key) {
                ("tool_id", Some(value)) => (value.clone(), tool_display_name(&value)),
                ("model_id", Some(value)) => (value.clone(), value),
                ("project_id", Some(value)) => {
                    let label = project_names
                        .as_ref()
                        .and_then(|names| names.get(&value).cloned())
                        .unwrap_or_else(|| "项目名称未提供".into());
                    (value, label)
                }
                ("tool_id", None) => ("unknown-tool".into(), "未知工具".into()),
                ("model_id", None) => ("unknown-model".into(), "来源未提供模型".into()),
                ("project_id", None) => ("no-project".into(), "未关联项目".into()),
                _ => return Err(StoreError::InvalidInput("dashboard breakdown column")),
            };
            result.push(UsageBreakdown {
                key,
                label,
                total_tokens: pos_u64(acc.total)?,
                record_count: pos_u64(acc.count)?,
                estimated_cost_microusd: if acc.priced > 0 { Some(acc.cost) } else { None },
                exact_records: pos_u64(acc.exact)?,
                aggregate_records: pos_u64(acc.aggregate)?,
                estimated_records: pos_u64(acc.estimated)?,
                unknown_precision_records: pos_u64(acc.unknown)?,
                untimed_records: pos_u64(acc.untimed)?,
                tool_ids: if include_tools {
                    sorted_tool_ids(acc.tool_tokens)
                } else {
                    Vec::new()
                },
            });
        }
        Ok(result)
    }

    pub fn model_activity_breakdown(
        &self,
        from_ms: Option<i64>,
        to_ms: Option<i64>,
    ) -> Result<Vec<ModelActivityBreakdown>> {
        let mut activity = Vec::new();
        let mut stmt = self.conn.prepare(
            "SELECT COALESCE(d_model.val,'unknown-model'),COUNT(*) \
             FROM usage_records u \
             LEFT JOIN usage_text_dict d_model ON d_model.id=u.model_dict_id \
             WHERE u.tool_id='codex' AND u.scope='device_local' AND u.is_deleted=0 \
               AND (?1 IS NULL OR u.event_at_ms >= ?1) AND (?2 IS NULL OR u.event_at_ms < ?2) \
               AND u.record_id IN ( \
                   SELECT rs.record_id FROM source_checkpoints cp \
                   CROSS JOIN source_keys sk ON sk.tool_id=cp.tool_id AND sk.source_key=cp.source_key \
                   CROSS JOIN record_sources rs ON rs.source_id=sk.source_id \
                   WHERE cp.tool_id='codex' AND cp.source_fingerprint LIKE '%\"mode\":\"modern\"%' \
               ) \
             GROUP BY u.model_dict_id ORDER BY 2 DESC,1",
        )?;
        let rows = stmt.query_map(params![from_ms, to_ms], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        for row in rows {
            let (model_id, response_count) = row?;
            activity.push(ModelActivityBreakdown {
                tool_id: "codex".into(),
                model_id,
                response_count: pos_u64(response_count)?,
                time_scope: "selected_range".into(),
            });
        }
        // The source snapshot has counts but no event times. On bounded ranges,
        // only actual responses with a recorded event time can be attributed.
        let all_time = from_ms.is_none() && to_ms.is_none();
        let sql = if all_time {
            "SELECT model_id,SUM(response_count) FROM antigravity_model_activity
             GROUP BY model_id ORDER BY 2 DESC,1"
        } else {
            "SELECT model_id,SUM(response_count) FROM (
               SELECT COALESCE(d_model.val,'unknown-model') AS model_id,COUNT(*) AS response_count
               FROM usage_records u
               LEFT JOIN usage_text_dict d_model ON d_model.id=u.model_dict_id
               WHERE u.tool_id='antigravity' AND u.scope='device_local' AND u.is_deleted=0
                 AND u.precision IN ('exact','aggregate') AND u.event_at_ms IS NOT NULL
                 AND (?1 IS NULL OR u.event_at_ms >= ?1) AND (?2 IS NULL OR u.event_at_ms < ?2)
               GROUP BY u.model_dict_id
               UNION ALL
               SELECT model_id,response_count FROM antigravity_dated_unmeasured_activity
               WHERE (?1 IS NULL OR event_at_ms >= ?1) AND (?2 IS NULL OR event_at_ms < ?2)
             ) GROUP BY model_id ORDER BY 2 DESC,1"
        };
        let mut stmt = self.conn.prepare(sql)?;
        let bounds: &[&dyn rusqlite::ToSql] = if all_time { &[] } else { &[&from_ms, &to_ms] };
        let rows = stmt.query_map(bounds, |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        for row in rows {
            let (model_id, response_count) = row?;
            activity.push(ModelActivityBreakdown {
                tool_id: "antigravity".into(),
                model_id,
                response_count: pos_u64(response_count)?,
                time_scope: if all_time {
                    "all_time"
                } else {
                    "selected_range"
                }
                .into(),
            });
        }
        activity.sort_by(|a, b| {
            b.response_count
                .cmp(&a.response_count)
                .then_with(|| a.tool_id.cmp(&b.tool_id))
                .then_with(|| a.model_id.cmp(&b.model_id))
        });
        Ok(activity)
    }
    pub(in crate::repository) fn project_display_names_map(
        &self,
    ) -> Result<HashMap<String, String>> {
        let mut stmt = self.conn.prepare(
            "SELECT substr(session_id, 9), name FROM session_names \
             WHERE session_id >= 'project:' AND session_id < 'project;' AND tool_id=?1",
        )?;
        let rows = stmt.query_map([PROJECT_LABEL_TOOL_ID], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<HashMap<_, _>>>()?)
    }
}
