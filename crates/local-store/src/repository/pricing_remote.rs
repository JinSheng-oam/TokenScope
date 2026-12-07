use super::{LocalStore, PriceBookCache};
use crate::error::{Result, StoreError};
use crate::{DailyUsage, DashboardSnapshot, RemoteUsageTotals};
use rusqlite::{params_from_iter, types::Value};
use std::collections::{HashMap, HashSet};
use tokenscope_core_domain::CanonicalRecord;

#[derive(Default)]
struct Estimate {
    cost: Option<i64>,
    count: u64,
}

fn add_cost(current: &mut Option<i64>, cost: i64) -> Result<()> {
    *current = Some(
        current
            .unwrap_or_default()
            .checked_add(cost)
            .ok_or(StoreError::IntegerOutOfRange)?,
    );
    Ok(())
}

impl Estimate {
    fn add(&mut self, cost: i64) -> Result<()> {
        add_cost(&mut self.cost, cost)?;
        self.count += 1;
        Ok(())
    }

    fn apply(&self, totals: &mut RemoteUsageTotals) -> Result<()> {
        if let Some(cost) = self.cost {
            add_cost(&mut totals.estimated_cost_microusd, cost)?;
            totals.priced_records += self.count;
            totals.unpriced_records -= self.count;
        }
        Ok(())
    }

    fn apply_daily(&self, usage: &mut DailyUsage) -> Result<()> {
        if let Some(cost) = self.cost {
            add_cost(&mut usage.estimated_cost_microusd, cost)?;
            usage.priced_records += self.count;
            usage.unpriced_records = usage
                .unpriced_records
                .checked_sub(self.count)
                .ok_or(StoreError::IntegerOutOfRange)?;
        }
        Ok(())
    }
}

type BreakdownCosts = HashMap<(String, String), Option<i64>>;

impl LocalStore {
    /// Fill display-only estimates for peers that have not priced their records yet.
    pub(in crate::repository) fn estimate_remote_dashboard_costs(
        &self,
        snapshot: &mut DashboardSnapshot,
        start_ms: Option<i64>,
        end_ms: Option<i64>,
        daily_ranges: &[(String, i64, i64)],
    ) -> Result<()> {
        let needs_totals = snapshot.remote.unpriced_records > 0;
        let unpriced_days: HashSet<_> = snapshot
            .remote_daily
            .iter()
            .filter(|day| day.usage.unpriced_records > 0)
            .map(|day| day.usage.date.as_str())
            .collect();
        let mut ranges: Vec<_> = daily_ranges
            .iter()
            .filter(|(date, _, _)| unpriced_days.contains(date.as_str()))
            .collect();
        ranges.sort_unstable_by_key(|(_, start, _)| *start);
        if !needs_totals && ranges.is_empty() {
            return Ok(());
        }
        // Prefix maxima permit overlapping ranges without scanning every day
        // for every remote record. Normal dashboard ranges do not overlap.
        let mut max_end = i64::MIN;
        let prefix_ends: Vec<_> = ranges
            .iter()
            .map(|(_, _, end)| {
                max_end = max_end.max(*end);
                max_end
            })
            .collect();
        let mut total = Estimate::default();
        let mut devices = HashMap::<String, Estimate>::new();
        let mut days = HashMap::<(String, String), Estimate>::new();
        let mut tools = BreakdownCosts::new();
        let mut models = BreakdownCosts::new();
        let mut projects = BreakdownCosts::new();
        let mut prices = PriceBookCache::new(&self.conn)?;
        if !prices.has_rates() {
            return Ok(());
        }
        let mut sql = String::from(
            "SELECT payload_json FROM remote_usage_cache
            WHERE is_deleted=0 AND json_extract(payload_json, '$.scope')='device_local'
            AND json_extract(payload_json, '$.estimated_cost_microusd') IS NULL",
        );
        let mut args = Vec::<Value>::new();
        let mut bounds = Vec::new();
        if needs_totals {
            let mut range = String::from("1=1");
            if let Some(start) = start_ms {
                range.push_str(" AND json_extract(payload_json, '$.event_at_ms')>=?");
                args.push(start.into());
            }
            if let Some(end) = end_ms {
                range.push_str(" AND json_extract(payload_json, '$.event_at_ms')<?");
                args.push(end.into());
            }
            bounds.push(format!("({range})"));
        }
        if let (Some(first), Some(last)) = (ranges.first(), prefix_ends.last()) {
            bounds.push("(json_extract(payload_json, '$.event_at_ms')>=? AND json_extract(payload_json, '$.event_at_ms')<?)".into());
            args.push(first.1.into());
            args.push((*last).into());
        }
        sql.push_str(&format!(" AND ({})", bounds.join(" OR ")));
        let mut query = self.conn.prepare(&sql)?;
        let mut rows = query.query(params_from_iter(args))?;
        while let Some(row) = rows.next()? {
            let payload: String = row.get(0)?;
            let Ok(record) = serde_json::from_str::<CanonicalRecord>(&payload) else {
                continue;
            };
            if let Some(cost) = prices.estimate_current(&record)? {
                if let Some(event) = record.event_at_ms {
                    let mut index = ranges.partition_point(|(_, start, _)| *start <= event);
                    while index > 0 && prefix_ends[index - 1] > event {
                        index -= 1;
                        let (date, start, end) = ranges[index];
                        if event >= *start && event < *end {
                            days.entry((record.owner_device_id.clone(), date.clone()))
                                .or_default()
                                .add(cost)?;
                        }
                    }
                }
                let in_totals = needs_totals
                    && start_ms
                        .is_none_or(|start| record.event_at_ms.is_some_and(|event| event >= start))
                    && end_ms.is_none_or(|end| record.event_at_ms.is_some_and(|event| event < end));
                if !in_totals {
                    continue;
                }
                total.add(cost)?;
                devices
                    .entry(record.owner_device_id.clone())
                    .or_default()
                    .add(cost)?;
                let owner = record.owner_device_id;
                for (map, key) in [
                    (&mut tools, record.tool_id),
                    (
                        &mut models,
                        record.model_id.unwrap_or_else(|| "unknown-model".into()),
                    ),
                    (
                        &mut projects,
                        record.project_id.unwrap_or_else(|| "no-project".into()),
                    ),
                ] {
                    add_cost(map.entry((owner.clone(), key)).or_default(), cost)?;
                }
            }
        }
        for day in &mut snapshot.remote_daily {
            if let Some(estimate) = days.get(&(day.owner_device_id.clone(), day.usage.date.clone()))
            {
                estimate.apply_daily(&mut day.usage)?;
            }
        }
        total.apply(&mut snapshot.remote)?;
        for device in &mut snapshot.remote_by_device {
            if let Some(estimate) = devices.get(&device.owner_device_id) {
                estimate.apply(&mut device.usage)?;
                device.estimated_cost_microusd = device.usage.estimated_cost_microusd;
            }
        }
        for (rows, mut costs) in [
            (&mut snapshot.remote_by_tool, tools),
            (&mut snapshot.remote_by_model, models),
            (&mut snapshot.remote_by_project, projects),
        ] {
            for row in rows {
                if let Some(Some(cost)) =
                    costs.remove(&(row.owner_device_id.clone(), row.key.clone()))
                {
                    add_cost(&mut row.estimated_cost_microusd, cost)?;
                }
            }
        }
        Ok(())
    }
}
