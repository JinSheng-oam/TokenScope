use super::super::{
    analytics::usage::{cache_savings_by_owner, cache_savings_total},
    models::{tool_display_name, RemoteDeviceUsage, RemoteUsageBreakdown, RemoteUsageTotals},
    rollup::{usage_rows, Source, UNTIMED},
    sync::read_remote_totals,
    LocalStore,
};
use crate::error::{pos_u64, Result, StoreError};
use std::collections::BTreeMap;

pub(super) struct RemoteDashboard {
    pub(super) total: RemoteUsageTotals,
    pub(super) devices: Vec<RemoteDeviceUsage>,
    pub(super) tools: Vec<RemoteUsageBreakdown>,
    pub(super) models: Vec<RemoteUsageBreakdown>,
    pub(super) projects: Vec<RemoteUsageBreakdown>,
}

#[derive(Default)]
struct Group {
    usage: RemoteUsageTotals,
    untimed: u64,
    tool_tokens: BTreeMap<String, u64>,
}

type Groups = BTreeMap<(String, Option<String>), Group>;

fn add_usage(target: &mut RemoteUsageTotals, source: &RemoteUsageTotals) -> Result<()> {
    macro_rules! add {
        ($($field:ident),+ $(,)?) => {$({
            target.$field = target.$field.checked_add(source.$field)
                .ok_or(StoreError::IntegerOutOfRange)?;
        })+};
    }
    add!(
        total_tokens,
        input_tokens,
        cache_read_tokens,
        cache_write_tokens,
        output_tokens,
        unclassified_tokens,
        reasoning_tokens,
        reasoning_known_records,
        record_count,
        priced_records,
        unpriced_records,
        exact_records,
        aggregate_records,
        estimated_records,
        unknown_precision_records,
    );
    if let Some(cost) = source.estimated_cost_microusd {
        target.estimated_cost_microusd = Some(
            target
                .estimated_cost_microusd
                .unwrap_or_default()
                .checked_add(cost)
                .ok_or(StoreError::IntegerOutOfRange)?,
        );
    }
    if let Some(savings) = source.estimated_cache_savings_microusd {
        target.estimated_cache_savings_microusd = Some(
            target
                .estimated_cache_savings_microusd
                .unwrap_or_default()
                .checked_add(savings)
                .ok_or(StoreError::IntegerOutOfRange)?,
        );
    }
    Ok(())
}

fn add_group(
    groups: &mut Groups,
    owner: &str,
    key: Option<String>,
    tool_id: Option<&str>,
    usage: &RemoteUsageTotals,
    untimed: u64,
) -> Result<()> {
    let group = groups.entry((owner.to_owned(), key)).or_default();
    add_usage(&mut group.usage, usage)?;
    group.untimed = group
        .untimed
        .checked_add(untimed)
        .ok_or(StoreError::IntegerOutOfRange)?;
    if let Some(tool) = tool_id.filter(|id| !id.is_empty()) {
        let next = group
            .tool_tokens
            .get(tool)
            .copied()
            .unwrap_or_default()
            .checked_add(usage.total_tokens)
            .ok_or(StoreError::IntegerOutOfRange)?;
        group.tool_tokens.insert(tool.to_owned(), next);
    }
    Ok(())
}

impl LocalStore {
    /// Aggregate each remote dimension from one SQL scan. Keep raw nullable
    /// keys separate until projection, just as SQLite GROUP BY does.
    pub(super) fn remote_dashboard(
        &self,
        from_ms: Option<i64>,
        to_ms: Option<i64>,
    ) -> Result<RemoteDashboard> {
        let source = usage_rows(Source::Remote, from_ms, to_ms);
        let sql = format!(
            "{source} SELECT owner_device_id,tool_id,NULLIF(model_key,char(0)),NULLIF(project_key,char(0)),
             SUM(input_uncached_tokens),SUM(cache_read_tokens),SUM(cache_write_tokens),SUM(output_tokens),
             SUM(unclassified_tokens),SUM(reasoning_tokens),SUM(reasoning_known),SUM(records),SUM(priced),
             SUM(exact),SUM(aggregate),SUM(estimated),SUM(unknown),SUM(CASE WHEN priced>0 THEN cost END),
             SUM(CASE WHEN hour={UNTIMED} THEN records ELSE 0 END)
             FROM usage_rows GROUP BY 1,2,3,4"
        );
        let mut statement = self.conn.prepare(&sql)?;
        let mut rows = statement.query([])?;
        let mut total = RemoteUsageTotals::default();
        let mut devices = BTreeMap::<String, RemoteUsageTotals>::new();
        let mut tools = Groups::new();
        let mut models = Groups::new();
        let mut projects = Groups::new();
        while let Some(row) = rows.next()? {
            let owner: String = row.get(0)?;
            let tool: Option<String> = row.get(1)?;
            let model: Option<String> = row.get(2)?;
            let project: Option<String> = row.get(3)?;
            let usage = read_remote_totals(row, 4)?;
            let untimed = pos_u64(row.get(18)?)?;
            add_usage(&mut total, &usage)?;
            add_usage(devices.entry(owner.clone()).or_default(), &usage)?;
            add_group(&mut tools, &owner, tool.clone(), None, &usage, untimed)?;
            add_group(&mut models, &owner, model, None, &usage, untimed)?;
            add_group(
                &mut projects,
                &owner,
                project,
                tool.as_deref(),
                &usage,
                untimed,
            )?;
        }
        let (_, savings_by_owner) =
            cache_savings_by_owner(&self.conn, Source::Remote, None, from_ms, to_ms)?;
        total.estimated_cache_savings_microusd =
            cache_savings_total(&self.conn, Source::Remote, None, from_ms, to_ms)?;
        for (owner, savings) in savings_by_owner {
            if let Some(device) = devices.get_mut(&owner) {
                device.estimated_cache_savings_microusd = Some(savings);
            }
        }
        let devices = devices
            .into_iter()
            .map(|(owner_device_id, usage)| RemoteDeviceUsage {
                owner_device_id,
                total_tokens: usage.total_tokens,
                record_count: usage.record_count,
                estimated_cost_microusd: usage.estimated_cost_microusd,
                usage,
            })
            .collect();
        Ok(RemoteDashboard {
            total,
            devices,
            tools: self.remote_groups(tools, "tool_id")?,
            models: self.remote_groups(models, "model_id")?,
            projects: self.remote_groups(projects, "project_id")?,
        })
    }

    fn remote_groups(
        &self,
        groups: Groups,
        dimension: &'static str,
    ) -> Result<Vec<RemoteUsageBreakdown>> {
        if groups.len() > 1000 {
            return Err(StoreError::InvalidInput(
                "remote breakdown cardinality exceeds 1000",
            ));
        }
        let project_names = if dimension == "project_id" && !groups.is_empty() {
            Some(self.project_display_names_map()?)
        } else {
            None
        };
        let mut groups: Vec<_> = groups.into_iter().collect();
        groups.sort_by_key(|b| std::cmp::Reverse(b.1.usage.total_tokens));
        groups
            .into_iter()
            .map(|((owner_device_id, raw_key), group)| {
                let key = raw_key.unwrap_or_else(|| match dimension {
                    "tool_id" => "unknown-tool".into(),
                    "model_id" => "unknown-model".into(),
                    _ => "no-project".into(),
                });
                let label = match dimension {
                    "project_id" => project_names
                        .as_ref()
                        .and_then(|names| names.get(&key).cloned())
                        .unwrap_or_else(|| "项目名称未提供".into()),
                    "tool_id" => tool_display_name(&key),
                    "model_id" if key == "unknown-model" => "来源未提供模型".into(),
                    _ => key.clone(),
                };
                Ok(RemoteUsageBreakdown {
                    owner_device_id,
                    key,
                    label,
                    total_tokens: group.usage.total_tokens,
                    record_count: group.usage.record_count,
                    estimated_cost_microusd: group.usage.estimated_cost_microusd,
                    exact_records: group.usage.exact_records,
                    aggregate_records: group.usage.aggregate_records,
                    estimated_records: group.usage.estimated_records,
                    unknown_precision_records: group.usage.unknown_precision_records,
                    untimed_records: group.untimed,
                    tool_ids: if dimension == "project_id" {
                        let mut tools: Vec<(String, u64)> = group.tool_tokens.into_iter().collect();
                        tools.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                        tools.into_iter().map(|(id, _)| id).collect()
                    } else {
                        Vec::new()
                    },
                })
            })
            .collect()
    }
}
