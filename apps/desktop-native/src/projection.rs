use std::collections::HashMap;
use std::fmt;

use chrono::NaiveDate;
use tokenscope_local_store::{
    DailyUsage, DashboardSnapshot, RemoteDailyUsage, RemoteUsageBreakdown, RemoteUsageTotals,
    UsageBreakdown, UsageTotals,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceScope {
    Local,
    All,
    Remote(String),
}

impl Default for DeviceScope {
    fn default() -> Self {
        Self::All
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelSortBy {
    Tokens,
    Cost,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectionError {
    Overflow(&'static str),
}

impl fmt::Display for ProjectionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Overflow(field) => write!(formatter, "{field} 数值超出安全范围"),
        }
    }
}

impl std::error::Error for ProjectionError {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TokenShares {
    pub cache_read_fraction: Option<f64>,
    pub input_fraction: Option<f64>,
    pub output_fraction: Option<f64>,
    pub cache_fraction: Option<f64>,
    pub reasoning_fraction: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelLabelParts {
    pub name: String,
    pub provider: Option<String>,
    pub accessible_title: String,
}

fn checked_add_u64(left: u64, right: u64, field: &'static str) -> Result<u64, ProjectionError> {
    left.checked_add(right)
        .ok_or(ProjectionError::Overflow(field))
}

fn add_known_cost(left: Option<i64>, right: Option<i64>) -> Result<Option<i64>, ProjectionError> {
    if left.is_none() && right.is_none() {
        return Ok(None);
    }
    let value = i128::from(left.unwrap_or(0)) + i128::from(right.unwrap_or(0));
    i64::try_from(value)
        .map(Some)
        .map_err(|_| ProjectionError::Overflow("estimated_cost_microusd"))
}

fn sums_to_total(totals: &UsageTotals) -> Result<u64, ProjectionError> {
    checked_add_u64(
        totals.input_tokens,
        totals.cache_read_tokens,
        "cache_read_tokens",
    )
    .and_then(|value| checked_add_u64(value, totals.cache_write_tokens, "cache_write_tokens"))
    .and_then(|value| checked_add_u64(value, totals.output_tokens, "output_tokens"))
    .and_then(|value| checked_add_u64(value, totals.unclassified_tokens, "unclassified_tokens"))
}

fn remote_totals_to_usage(remote: &RemoteUsageTotals) -> UsageTotals {
    UsageTotals {
        total_tokens: remote.total_tokens,
        input_tokens: remote.input_tokens,
        cache_read_tokens: remote.cache_read_tokens,
        cache_write_tokens: remote.cache_write_tokens,
        output_tokens: remote.output_tokens,
        unclassified_tokens: remote.unclassified_tokens,
        reasoning_tokens: remote.reasoning_tokens,
        reasoning_known_records: remote.reasoning_known_records,
        record_count: remote.record_count,
        estimated_cost_microusd: remote.estimated_cost_microusd,
        estimated_cache_savings_microusd: remote.estimated_cache_savings_microusd,
        priced_records: remote.priced_records,
        unpriced_records: remote.unpriced_records,
        exact_records: remote.exact_records,
        aggregate_records: remote.aggregate_records,
        estimated_records: remote.estimated_records,
        unknown_precision_records: remote.unknown_precision_records,
    }
}

pub fn zero_totals() -> UsageTotals {
    UsageTotals::default()
}

pub fn add_totals(left: &UsageTotals, right: &UsageTotals) -> Result<UsageTotals, ProjectionError> {
    Ok(UsageTotals {
        total_tokens: checked_add_u64(left.total_tokens, right.total_tokens, "total_tokens")?,
        input_tokens: checked_add_u64(left.input_tokens, right.input_tokens, "input_tokens")?,
        cache_read_tokens: checked_add_u64(
            left.cache_read_tokens,
            right.cache_read_tokens,
            "cache_read_tokens",
        )?,
        cache_write_tokens: checked_add_u64(
            left.cache_write_tokens,
            right.cache_write_tokens,
            "cache_write_tokens",
        )?,
        output_tokens: checked_add_u64(left.output_tokens, right.output_tokens, "output_tokens")?,
        unclassified_tokens: checked_add_u64(
            left.unclassified_tokens,
            right.unclassified_tokens,
            "unclassified_tokens",
        )?,
        reasoning_tokens: checked_add_u64(
            left.reasoning_tokens,
            right.reasoning_tokens,
            "reasoning_tokens",
        )?,
        reasoning_known_records: checked_add_u64(
            left.reasoning_known_records,
            right.reasoning_known_records,
            "reasoning_known_records",
        )?,
        record_count: checked_add_u64(left.record_count, right.record_count, "record_count")?,
        estimated_cost_microusd: add_known_cost(
            left.estimated_cost_microusd,
            right.estimated_cost_microusd,
        )?,
        estimated_cache_savings_microusd: add_known_cost(
            left.estimated_cache_savings_microusd,
            right.estimated_cache_savings_microusd,
        )?,
        priced_records: checked_add_u64(
            left.priced_records,
            right.priced_records,
            "priced_records",
        )?,
        unpriced_records: checked_add_u64(
            left.unpriced_records,
            right.unpriced_records,
            "unpriced_records",
        )?,
        exact_records: checked_add_u64(left.exact_records, right.exact_records, "exact_records")?,
        aggregate_records: checked_add_u64(
            left.aggregate_records,
            right.aggregate_records,
            "aggregate_records",
        )?,
        estimated_records: checked_add_u64(
            left.estimated_records,
            right.estimated_records,
            "estimated_records",
        )?,
        unknown_precision_records: checked_add_u64(
            left.unknown_precision_records,
            right.unknown_precision_records,
            "unknown_precision_records",
        )?,
    })
}

pub fn resolve_scoped_totals(
    snapshot: &DashboardSnapshot,
    scope: &DeviceScope,
) -> Result<UsageTotals, ProjectionError> {
    match scope {
        DeviceScope::Local => Ok(snapshot.local.clone()),
        DeviceScope::All => {
            let remote = remote_totals_to_usage(&snapshot.remote);
            add_totals(&snapshot.local, &remote)
        }
        DeviceScope::Remote(device_id) => Ok(snapshot
            .remote_by_device
            .iter()
            .find(|device| &device.owner_device_id == device_id)
            .map(|device| remote_totals_to_usage(&device.usage))
            .unwrap_or_default()),
    }
}

fn breakdown_from_remote(row: &RemoteUsageBreakdown) -> UsageBreakdown {
    UsageBreakdown {
        key: row.key.clone(),
        label: row.label.clone(),
        total_tokens: row.total_tokens,
        record_count: row.record_count,
        estimated_cost_microusd: row.estimated_cost_microusd,
        exact_records: row.exact_records,
        aggregate_records: row.aggregate_records,
        estimated_records: row.estimated_records,
        unknown_precision_records: row.unknown_precision_records,
        untimed_records: row.untimed_records,
        tool_ids: row.tool_ids.clone(),
    }
}

fn merge_tool_ids(existing: &[String], incoming: &[String]) -> Vec<String> {
    let mut merged = Vec::with_capacity(existing.len() + incoming.len());
    for id in existing.iter().chain(incoming.iter()) {
        if !id.is_empty() && !merged.contains(id) {
            merged.push(id.clone());
        }
    }
    merged
}

pub(crate) fn merge_breakdown(
    target: &mut UsageBreakdown,
    incoming: &UsageBreakdown,
) -> Result<(), ProjectionError> {
    target.total_tokens = checked_add_u64(
        target.total_tokens,
        incoming.total_tokens,
        "breakdown.total_tokens",
    )?;
    target.record_count = checked_add_u64(
        target.record_count,
        incoming.record_count,
        "breakdown.record_count",
    )?;
    target.estimated_cost_microusd = add_known_cost(
        target.estimated_cost_microusd,
        incoming.estimated_cost_microusd,
    )?;
    target.exact_records = checked_add_u64(
        target.exact_records,
        incoming.exact_records,
        "exact_records",
    )?;
    target.aggregate_records = checked_add_u64(
        target.aggregate_records,
        incoming.aggregate_records,
        "aggregate_records",
    )?;
    target.estimated_records = checked_add_u64(
        target.estimated_records,
        incoming.estimated_records,
        "estimated_records",
    )?;
    target.unknown_precision_records = checked_add_u64(
        target.unknown_precision_records,
        incoming.unknown_precision_records,
        "unknown_precision_records",
    )?;
    target.untimed_records = checked_add_u64(
        target.untimed_records,
        incoming.untimed_records,
        "untimed_records",
    )?;
    target.tool_ids = merge_tool_ids(&target.tool_ids, &incoming.tool_ids);
    Ok(())
}

pub fn resolve_scoped_breakdown(
    local_rows: &[UsageBreakdown],
    remote_rows: &[RemoteUsageBreakdown],
    scope: &DeviceScope,
) -> Result<Vec<UsageBreakdown>, ProjectionError> {
    if matches!(scope, DeviceScope::Local) {
        return Ok(local_rows.to_vec());
    }

    let mut rows = Vec::<UsageBreakdown>::new();
    let mut indices = HashMap::<String, usize>::new();
    if matches!(scope, DeviceScope::All) {
        for row in local_rows {
            let mut copy = row.clone();
            copy.tool_ids = merge_tool_ids(&[], &copy.tool_ids);
            indices.insert(copy.key.clone(), rows.len());
            rows.push(copy);
        }
    }

    for remote_row in remote_rows {
        if let DeviceScope::Remote(device_id) = scope {
            if &remote_row.owner_device_id != device_id {
                continue;
            }
        }
        let incoming = breakdown_from_remote(remote_row);
        if let Some(index) = indices.get(&incoming.key).copied() {
            merge_breakdown(&mut rows[index], &incoming)?;
        } else {
            indices.insert(incoming.key.clone(), rows.len());
            rows.push(incoming);
        }
    }
    rows.sort_by(|left, right| right.total_tokens.cmp(&left.total_tokens));
    Ok(rows)
}

pub(crate) fn unnamed_project(row: &UsageBreakdown) -> bool {
    matches!(row.label.trim(), "" | "项目名称未提供" | "no-project")
        || (row.key.starts_with("prj_") && row.label == row.key)
}

#[derive(Default)]
pub(crate) struct ProjectGroups {
    pub(crate) rows: Vec<UsageBreakdown>,
    pub(crate) workspaces: HashMap<String, Vec<UsageBreakdown>>,
    pub(crate) unassigned: u64,
}

pub(crate) fn group_projects(
    rows: Vec<UsageBreakdown>,
    merge: bool,
) -> Result<ProjectGroups, String> {
    let mut groups = ProjectGroups::default();
    let mut names = HashMap::<String, usize>::new();
    for row in rows {
        if row.key == "no-project" || row.label == "未关联项目" {
            groups.unassigned = groups
                .unassigned
                .checked_add(row.total_tokens)
                .ok_or("未关联项目用量超出范围")?;
            continue;
        }
        let index = if merge && !unnamed_project(&row) {
            *names
                .entry(row.label.trim().to_lowercase())
                .or_insert(groups.rows.len())
        } else {
            groups.rows.len()
        };
        if let Some(group) = groups.rows.get_mut(index) {
            merge_breakdown(group, &row).map_err(|error| error.to_string())?;
        } else {
            groups.rows.push(row.clone());
        }
        groups
            .workspaces
            .entry(groups.rows[index].key.clone())
            .or_default()
            .push(row);
    }
    groups.rows.sort_by(|left, right| {
        right
            .total_tokens
            .cmp(&left.total_tokens)
            .then_with(|| unnamed_project(left).cmp(&unnamed_project(right)))
    });
    Ok(groups)
}

pub fn empty_daily(date: &str) -> DailyUsage {
    DailyUsage {
        date: date.to_owned(),
        total_tokens: 0,
        input_tokens: 0,
        output_tokens: 0,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
        unclassified_tokens: 0,
        record_count: 0,
        priced_records: 0,
        unpriced_records: 0,
        estimated_cost_microusd: None,
    }
}

fn add_daily(left: &DailyUsage, right: &DailyUsage) -> Result<DailyUsage, ProjectionError> {
    let total_tokens =
        checked_add_u64(left.total_tokens, right.total_tokens, "daily.total_tokens")?;
    let input_tokens =
        checked_add_u64(left.input_tokens, right.input_tokens, "daily.input_tokens")?;
    let output_tokens = checked_add_u64(
        left.output_tokens,
        right.output_tokens,
        "daily.output_tokens",
    )?;
    let cache_read_tokens = checked_add_u64(
        left.cache_read_tokens,
        right.cache_read_tokens,
        "daily.cache_read_tokens",
    )?;
    let cache_write_tokens = checked_add_u64(
        left.cache_write_tokens,
        right.cache_write_tokens,
        "daily.cache_write_tokens",
    )?;
    let unclassified_tokens = checked_add_u64(
        left.unclassified_tokens,
        right.unclassified_tokens,
        "daily.unclassified_tokens",
    )?;
    let record_count =
        checked_add_u64(left.record_count, right.record_count, "daily.record_count")?;
    let priced_records = checked_add_u64(
        left.priced_records,
        right.priced_records,
        "daily.priced_records",
    )?;
    let unpriced_records = checked_add_u64(
        left.unpriced_records,
        right.unpriced_records,
        "daily.unpriced_records",
    )?;
    let left_cost_known = left.priced_records == 0 || left.estimated_cost_microusd.is_some();
    let right_cost_known = right.priced_records == 0 || right.estimated_cost_microusd.is_some();
    let estimated_cost_microusd = if priced_records == 0 || !left_cost_known || !right_cost_known {
        None
    } else {
        add_known_cost(left.estimated_cost_microusd, right.estimated_cost_microusd)?
    };
    Ok(DailyUsage {
        date: left.date.clone(),
        total_tokens,
        input_tokens,
        output_tokens,
        cache_read_tokens,
        cache_write_tokens,
        unclassified_tokens,
        record_count,
        priced_records,
        unpriced_records,
        estimated_cost_microusd,
    })
}

fn add_remote_daily(
    left: &DailyUsage,
    right: &RemoteDailyUsage,
) -> Result<DailyUsage, ProjectionError> {
    add_daily(
        left,
        &DailyUsage {
            date: right.usage.date.clone(),
            total_tokens: right.usage.total_tokens,
            input_tokens: right.usage.input_tokens,
            output_tokens: right.usage.output_tokens,
            cache_read_tokens: right.usage.cache_read_tokens,
            cache_write_tokens: right.usage.cache_write_tokens,
            unclassified_tokens: right.usage.unclassified_tokens,
            record_count: right.usage.record_count,
            priced_records: right.usage.priced_records,
            unpriced_records: right.usage.unpriced_records,
            estimated_cost_microusd: right.usage.estimated_cost_microusd,
        },
    )
}

pub fn resolve_scoped_daily(
    snapshot: &DashboardSnapshot,
    scope: &DeviceScope,
) -> Result<Vec<DailyUsage>, ProjectionError> {
    if matches!(scope, DeviceScope::Local) {
        let mut rows = snapshot.daily.clone();
        rows.sort_by(|left, right| left.date.cmp(&right.date));
        return Ok(rows);
    }

    let mut days = HashMap::<String, DailyUsage>::new();
    for day in &snapshot.daily {
        let value = if matches!(scope, DeviceScope::All) {
            day.clone()
        } else {
            empty_daily(&day.date)
        };
        days.insert(day.date.clone(), value);
    }
    for day in &snapshot.remote_daily {
        if let DeviceScope::Remote(device_id) = scope {
            if &day.owner_device_id != device_id {
                continue;
            }
        }
        let entry = days
            .get(&day.usage.date)
            .cloned()
            .unwrap_or_else(|| empty_daily(&day.usage.date));
        let merged = add_remote_daily(&entry, day)?;
        days.insert(day.usage.date.clone(), merged);
    }
    let mut rows = days.into_values().collect::<Vec<_>>();
    rows.sort_by(|left, right| left.date.cmp(&right.date));
    Ok(rows)
}

pub fn split_model_label(label: &str) -> ModelLabelParts {
    match label.rfind('/') {
        Some(slash) if slash > 0 && slash + 1 < label.len() => {
            let provider = label[..slash].to_owned();
            let name = label[slash + 1..].to_owned();
            ModelLabelParts {
                accessible_title: format!("供应商：{provider} · 标识：{label}"),
                name,
                provider: Some(provider),
            }
        }
        _ => ModelLabelParts {
            name: label.to_owned(),
            provider: None,
            accessible_title: label.to_owned(),
        },
    }
}

pub fn sort_models(rows: &mut [UsageBreakdown], sort_by: &ModelSortBy) {
    rows.sort_by(|left, right| match sort_by {
        ModelSortBy::Cost => (right.estimated_cost_microusd.unwrap_or(0))
            .cmp(&left.estimated_cost_microusd.unwrap_or(0)),
        ModelSortBy::Tokens => right.total_tokens.cmp(&left.total_tokens),
    });
}

pub fn token_shares(totals: &UsageTotals) -> Result<TokenShares, ProjectionError> {
    let cache_denominator = checked_add_u64(
        totals.input_tokens,
        totals.cache_read_tokens,
        "cache denominator",
    )
    .and_then(|value| checked_add_u64(value, totals.cache_write_tokens, "cache denominator"))?;
    let cache_tokens = checked_add_u64(
        totals.cache_read_tokens,
        totals.cache_write_tokens,
        "cache_tokens",
    )?;
    let ratio = |numerator: u64, denominator: u64| {
        (denominator > 0).then(|| numerator as f64 / denominator as f64)
    };
    Ok(TokenShares {
        cache_read_fraction: ratio(totals.cache_read_tokens, cache_denominator),
        input_fraction: ratio(totals.input_tokens, totals.total_tokens),
        output_fraction: ratio(totals.output_tokens, totals.total_tokens),
        cache_fraction: ratio(cache_tokens, totals.total_tokens),
        reasoning_fraction: ratio(totals.reasoning_tokens, totals.output_tokens),
    })
}

pub fn usage_total_matches_parts(totals: &UsageTotals) -> Result<bool, ProjectionError> {
    Ok(sums_to_total(totals)? == totals.total_tokens)
}

pub fn add_ranges_have_same_day(start: NaiveDate, end: NaiveDate, date: NaiveDate) -> bool {
    start <= date && date <= end
}
