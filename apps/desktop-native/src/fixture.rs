use std::collections::HashMap;

use chrono::{Duration, NaiveDate};
use tokenscope_local_store::{
    AntigravityActivitySummary, AntigravityQuota, CodexQuota, DailyUsage, DashboardSnapshot,
    LocalIdentity, ModelActivityBreakdown, RemoteDailyUsage, RemoteDeviceUsage,
    RemoteUsageBreakdown, RemoteUsageTotals, SessionUsage, SessionUsagePage, SourceHealth,
    SyncOutboxStatus, UsageBreakdown, UsageTotals,
};

use crate::data::{
    ActivityState, BudgetRuleStatus, BudgetStatusSnapshot, OutputSpeedView, RangeSelection,
    SessionActivityView, SubscriptionPlan, SupplementalAvailability, SupplementalData,
};
use crate::projection::empty_daily;

const LOCAL_DEVICE_ID: &str = "dev-local";
const PROJECT_MAIN: &str = "prj_1111111111111111111111111111111111111111111111111111111111111111";
const PROJECT_LONG: &str = "prj_2222222222222222222222222222222222222222222222222222222222222222";
const PROJECT_SYNC: &str = "prj_3333333333333333333333333333333333333333333333333333333333333333";
const LONG_PROJECT_NAME: &str =
    "跨地区多租户财务结算数据核对与历史审批记录迁移后的回归验证专题项目（超长中文名称）";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PrecisionKind {
    Exact,
    Aggregate,
    Estimated,
    Unknown,
}

#[derive(Clone, Copy, Debug)]
struct SyntheticRecord {
    model: &'static str,
    tool: &'static str,
    project: Option<(&'static str, &'static str)>,
    input: u64,
    cache_read: u64,
    cache_write: u64,
    output: u64,
    unclassified: u64,
    reasoning: Option<u64>,
    cost_microusd: Option<i64>,
    savings_microusd: Option<i64>,
    precision: PrecisionKind,
}

impl SyntheticRecord {
    fn total_tokens(&self) -> u64 {
        self.input
            .checked_add(self.cache_read)
            .and_then(|value| value.checked_add(self.cache_write))
            .and_then(|value| value.checked_add(self.output))
            .and_then(|value| value.checked_add(self.unclassified))
            .expect("synthetic token total")
    }
}

fn local_records_for_offset(offset: i64) -> Vec<SyntheticRecord> {
    match offset {
        0 => vec![SyntheticRecord {
            model: "openai/gpt-6",
            tool: "codex",
            project: Some((PROJECT_MAIN, "TokenScope 原生总览试点")),
            input: 26_000_000_000,
            cache_read: 1_000_000,
            cache_write: 300_000,
            output: 36_000_000,
            unclassified: 56_148,
            reasoning: Some(10_000_000),
            cost_microusd: Some(4_200_000),
            savings_microusd: Some(650_000),
            precision: PrecisionKind::Exact,
        }],
        1 => vec![
            SyntheticRecord {
                model: "anthropic/shared-model",
                tool: "claude",
                project: Some((PROJECT_SYNC, "跨端同步")),
                input: 40_000_000,
                cache_read: 0,
                cache_write: 0,
                output: 500_000,
                unclassified: 0,
                reasoning: Some(100_000),
                cost_microusd: Some(1_500_000),
                savings_microusd: None,
                precision: PrecisionKind::Exact,
            },
            SyntheticRecord {
                model: "anthropic/unpriced-preview",
                tool: "claude",
                project: Some((PROJECT_SYNC, "跨端同步")),
                input: 5_000_000,
                cache_read: 0,
                cache_write: 0,
                output: 0,
                unclassified: 0,
                reasoning: None,
                cost_microusd: None,
                savings_microusd: None,
                precision: PrecisionKind::Estimated,
            },
        ],
        2 => vec![SyntheticRecord {
            model: "openai/cache-only",
            tool: "codex",
            project: Some((PROJECT_MAIN, "TokenScope 原生总览试点")),
            input: 0,
            cache_read: 8_000_000,
            cache_write: 0,
            output: 0,
            unclassified: 0,
            reasoning: Some(0),
            cost_microusd: Some(0),
            savings_microusd: Some(1_200_000),
            precision: PrecisionKind::Exact,
        }],
        3 => vec![SyntheticRecord {
            model: "openai/shared-model",
            tool: "codex",
            project: Some((PROJECT_MAIN, "TokenScope 原生总览试点")),
            input: 60_000_000,
            cache_read: 0,
            cache_write: 0,
            output: 2_000_000,
            unclassified: 0,
            reasoning: Some(400_000),
            cost_microusd: Some(5_000_000),
            savings_microusd: None,
            precision: PrecisionKind::Exact,
        }],
        4 => vec![SyntheticRecord {
            model: "anthropic/claude-sonnet-4-5",
            tool: "claude",
            project: Some((PROJECT_LONG, LONG_PROJECT_NAME)),
            input: 10_000_000,
            cache_read: 0,
            cache_write: 0,
            output: 2_345_678,
            unclassified: 0,
            reasoning: Some(345_678),
            cost_microusd: Some(2_000_000),
            savings_microusd: None,
            precision: PrecisionKind::Exact,
        }],
        5 => vec![],
        6..=39 if offset % 7 == 0 => vec![],
        6..=39 => {
            let claude_day = offset % 2 == 0;
            let precision = match offset {
                8 => PrecisionKind::Aggregate,
                9 => PrecisionKind::Estimated,
                10 => PrecisionKind::Unknown,
                _ => PrecisionKind::Exact,
            };
            let unclassified = if precision == PrecisionKind::Aggregate {
                10_000
            } else {
                0
            };
            vec![SyntheticRecord {
                model: if claude_day {
                    "anthropic/claude-sonnet-4-5"
                } else {
                    "openai/gpt-5-mini"
                },
                tool: if claude_day { "claude" } else { "codex" },
                project: if offset % 3 == 0 {
                    Some((PROJECT_SYNC, "跨端同步"))
                } else {
                    Some((PROJECT_MAIN, "TokenScope 原生总览试点"))
                },
                input: 500_000 + offset as u64 * 1_000,
                cache_read: 50_000,
                cache_write: 2_000,
                output: 20_000,
                unclassified,
                reasoning: Some(5_000),
                cost_microusd: (offset != 11).then_some(100 + offset * 3),
                savings_microusd: Some(10),
                precision,
            }]
        }
        _ => vec![],
    }
}

fn remote_records_for_offset(offset: i64) -> Vec<(&'static str, SyntheticRecord)> {
    match offset {
        0 => vec![
            (
                "device-a",
                SyntheticRecord {
                    model: "openai/gpt-6",
                    tool: "codex",
                    project: Some((PROJECT_MAIN, "TokenScope 原生总览试点")),
                    input: 200,
                    cache_read: 0,
                    cache_write: 0,
                    output: 0,
                    unclassified: 0,
                    reasoning: Some(0),
                    cost_microusd: Some(50),
                    savings_microusd: None,
                    precision: PrecisionKind::Exact,
                },
            ),
            (
                "device-b",
                SyntheticRecord {
                    model: "anthropic/shared-model",
                    tool: "claude",
                    project: Some((PROJECT_SYNC, "跨端同步")),
                    input: 150,
                    cache_read: 0,
                    cache_write: 0,
                    output: 0,
                    unclassified: 0,
                    reasoning: Some(0),
                    cost_microusd: Some(30),
                    savings_microusd: None,
                    precision: PrecisionKind::Exact,
                },
            ),
        ],
        1 => vec![(
            "device-b",
            SyntheticRecord {
                model: "anthropic/shared-model",
                tool: "claude",
                project: Some((PROJECT_SYNC, "跨端同步")),
                input: 150,
                cache_read: 0,
                cache_write: 0,
                output: 0,
                unclassified: 0,
                reasoning: Some(0),
                cost_microusd: Some(20),
                savings_microusd: None,
                precision: PrecisionKind::Exact,
            },
        )],
        _ => vec![],
    }
}

fn add_optional_cost(target: &mut Option<i64>, incoming: Option<i64>) {
    if let Some(value) = incoming {
        let next = target
            .unwrap_or(0)
            .checked_add(value)
            .expect("synthetic cost");
        *target = Some(next);
    }
}

fn apply_record(totals: &mut UsageTotals, record: &SyntheticRecord) {
    totals.total_tokens = totals
        .total_tokens
        .checked_add(record.total_tokens())
        .expect("synthetic total");
    totals.input_tokens = totals
        .input_tokens
        .checked_add(record.input)
        .expect("synthetic input");
    totals.cache_read_tokens = totals
        .cache_read_tokens
        .checked_add(record.cache_read)
        .expect("synthetic cache read");
    totals.cache_write_tokens = totals
        .cache_write_tokens
        .checked_add(record.cache_write)
        .expect("synthetic cache write");
    totals.output_tokens = totals
        .output_tokens
        .checked_add(record.output)
        .expect("synthetic output");
    totals.unclassified_tokens = totals
        .unclassified_tokens
        .checked_add(record.unclassified)
        .expect("synthetic unclassified");
    if let Some(reasoning) = record.reasoning {
        totals.reasoning_tokens = totals
            .reasoning_tokens
            .checked_add(reasoning)
            .expect("synthetic reasoning");
        totals.reasoning_known_records += 1;
    }
    totals.record_count += 1;
    if record.cost_microusd.is_some() {
        totals.priced_records += 1;
        add_optional_cost(&mut totals.estimated_cost_microusd, record.cost_microusd);
    } else {
        totals.unpriced_records += 1;
    }
    if record.savings_microusd.is_some() {
        add_optional_cost(
            &mut totals.estimated_cache_savings_microusd,
            record.savings_microusd,
        );
    }
    match record.precision {
        PrecisionKind::Exact => totals.exact_records += 1,
        PrecisionKind::Aggregate => totals.aggregate_records += 1,
        PrecisionKind::Estimated => totals.estimated_records += 1,
        PrecisionKind::Unknown => totals.unknown_precision_records += 1,
    }
}

fn apply_daily(day: &mut DailyUsage, record: &SyntheticRecord) {
    day.total_tokens = day
        .total_tokens
        .checked_add(record.total_tokens())
        .expect("synthetic daily total");
    day.input_tokens += record.input;
    day.cache_read_tokens += record.cache_read;
    day.cache_write_tokens += record.cache_write;
    day.output_tokens += record.output;
    day.unclassified_tokens += record.unclassified;
    day.record_count += 1;
    if record.cost_microusd.is_some() {
        day.priced_records += 1;
        add_optional_cost(&mut day.estimated_cost_microusd, record.cost_microusd);
    } else {
        day.unpriced_records += 1;
    }
}

fn push_unique_tool(target: &mut Vec<String>, tool_id: &str) {
    if !target.iter().any(|value| value == tool_id) {
        target.push(tool_id.to_owned());
    }
}

fn apply_breakdown_row(
    rows: &mut Vec<UsageBreakdown>,
    key: &str,
    label: &str,
    tool_id: &str,
    record: &SyntheticRecord,
) {
    let index = rows.iter().position(|row| row.key == key);
    let row = if let Some(index) = index {
        &mut rows[index]
    } else {
        rows.push(UsageBreakdown {
            key: key.to_owned(),
            label: label.to_owned(),
            ..Default::default()
        });
        rows.last_mut().expect("new breakdown row")
    };
    row.total_tokens += record.total_tokens();
    row.record_count += 1;
    if record.cost_microusd.is_some() {
        add_optional_cost(&mut row.estimated_cost_microusd, record.cost_microusd);
    }
    match record.precision {
        PrecisionKind::Exact => row.exact_records += 1,
        PrecisionKind::Aggregate => row.aggregate_records += 1,
        PrecisionKind::Estimated => row.estimated_records += 1,
        PrecisionKind::Unknown => row.unknown_precision_records += 1,
    }
    push_unique_tool(&mut row.tool_ids, tool_id);
}

fn to_remote_totals(totals: &UsageTotals) -> RemoteUsageTotals {
    RemoteUsageTotals {
        total_tokens: totals.total_tokens,
        input_tokens: totals.input_tokens,
        cache_read_tokens: totals.cache_read_tokens,
        cache_write_tokens: totals.cache_write_tokens,
        output_tokens: totals.output_tokens,
        unclassified_tokens: totals.unclassified_tokens,
        reasoning_tokens: totals.reasoning_tokens,
        reasoning_known_records: totals.reasoning_known_records,
        record_count: totals.record_count,
        priced_records: totals.priced_records,
        unpriced_records: totals.unpriced_records,
        exact_records: totals.exact_records,
        aggregate_records: totals.aggregate_records,
        estimated_records: totals.estimated_records,
        unknown_precision_records: totals.unknown_precision_records,
        estimated_cost_microusd: totals.estimated_cost_microusd,
        estimated_cache_savings_microusd: totals.estimated_cache_savings_microusd,
    }
}

fn add_remote_totals(left: &UsageTotals, right: &UsageTotals) -> UsageTotals {
    let mut result = left.clone();
    result.total_tokens += right.total_tokens;
    result.input_tokens += right.input_tokens;
    result.cache_read_tokens += right.cache_read_tokens;
    result.cache_write_tokens += right.cache_write_tokens;
    result.output_tokens += right.output_tokens;
    result.unclassified_tokens += right.unclassified_tokens;
    result.reasoning_tokens += right.reasoning_tokens;
    result.reasoning_known_records += right.reasoning_known_records;
    result.record_count += right.record_count;
    result.priced_records += right.priced_records;
    result.unpriced_records += right.unpriced_records;
    result.exact_records += right.exact_records;
    result.aggregate_records += right.aggregate_records;
    result.estimated_records += right.estimated_records;
    result.unknown_precision_records += right.unknown_precision_records;
    result.estimated_cost_microusd = match (
        result.estimated_cost_microusd,
        right.estimated_cost_microusd,
    ) {
        (None, None) => None,
        (left, right) => Some(
            left.unwrap_or(0)
                .checked_add(right.unwrap_or(0))
                .expect("synthetic cost total"),
        ),
    };
    result.estimated_cache_savings_microusd = match (
        result.estimated_cache_savings_microusd,
        right.estimated_cache_savings_microusd,
    ) {
        (None, None) => None,
        (left, right) => Some(
            left.unwrap_or(0)
                .checked_add(right.unwrap_or(0))
                .expect("synthetic savings total"),
        ),
    };
    result
}

fn date_timestamp_ms(date: NaiveDate) -> i64 {
    date.and_hms_opt(0, 0, 0)
        .expect("valid midnight")
        .and_utc()
        .timestamp_millis()
}

fn build_sessions(
    window: (NaiveDate, NaiveDate),
    today: NaiveDate,
    now_ms: i64,
) -> (SessionUsagePage, Vec<SessionActivityView>) {
    let active_date = today;
    let ended_date = today - Duration::days(4);
    let in_range = |date: NaiveDate| window.0 <= date && date <= window.1;
    let mut sessions = Vec::new();
    let mut activities = Vec::new();

    if in_range(active_date) {
        sessions.push(SessionUsage {
            session_id: "sess_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                .to_owned(),
            tool_id: "codex".to_owned(),
            total_tokens: 26_037_356_148,
            input_uncached_tokens: 26_000_000_000,
            cache_read_tokens: 1_000_000,
            cache_write_tokens: 300_000,
            usage_record_count: 1,
            exact_records: 1,
            aggregate_records: 0,
            estimated_records: 0,
            unknown_precision_records: 0,
            untimed_records: 0,
            model_count: 0,
            known_response_count: Some(3),
            unknown_response_count: None,
            last_event_at_ms: Some(now_ms - 15_000),
            activity_observed_at_ms: Some(now_ms - 10_000),
            display_name: Some("结算系统跨端同步核对".to_owned()),
            project_ids: vec![PROJECT_MAIN.to_owned()],
            models: vec![],
        });
        activities.push(SessionActivityView {
            tool_id: "codex".to_owned(),
            session_id: "sess_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                .to_owned(),
            state: ActivityState::Generating,
            observed_at_ms: now_ms - 10_000,
            display_name: Some("结算系统跨端同步核对".to_owned()),
            model_id: Some("openai/gpt-6".to_owned()),
            output_speed: Some(OutputSpeedView {
                output_tokens: 600,
                generation_ms: 12_000,
                completed_at_ms: now_ms - 10_000,
                kind: "decode".to_owned(),
                request_count: Some(1),
                ttft_ms: Some(850),
            }),
        });
    }

    if in_range(ended_date) {
        sessions.push(SessionUsage {
            session_id: "sess_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
                .to_owned(),
            tool_id: "claude".to_owned(),
            total_tokens: 12_345_678,
            input_uncached_tokens: 10_000_000,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            usage_record_count: 1,
            exact_records: 1,
            aggregate_records: 0,
            estimated_records: 0,
            unknown_precision_records: 0,
            untimed_records: 0,
            model_count: 0,
            known_response_count: Some(8),
            unknown_response_count: None,
            last_event_at_ms: Some(now_ms - Duration::days(4).num_milliseconds()),
            activity_observed_at_ms: None,
            display_name: Some(
                "跨地区多租户财务结算数据核对与历史审批记录迁移后的回归验证专题会话（含超长中文名称裁切测试）"
                    .to_owned(),
            ),
            project_ids: vec![PROJECT_LONG.to_owned()],
            models: vec![],
        });
    }

    let total = sessions.len() as u64;
    (
        SessionUsagePage {
            sessions,
            total,
            offset: 0,
            limit: 10,
        },
        activities,
    )
}

fn build_quotas(now_ms: i64) -> (Vec<CodexQuota>, Vec<AntigravityQuota>) {
    let codex = vec![
        CodexQuota {
            source_id: "codex-primary".to_owned(),
            pool_id: "default".to_owned(),
            window_duration_minutes: 300,
            remaining_basis_points: Some(0),
            reset_at_ms: Some(now_ms + 2 * 3_600_000),
            observed_at_ms: now_ms - 60_000,
        },
        CodexQuota {
            source_id: "codex-primary".to_owned(),
            pool_id: "claude_gpt".to_owned(),
            window_duration_minutes: 10_080,
            remaining_basis_points: Some(1_500),
            reset_at_ms: Some(now_ms + 2 * 86_400_000),
            observed_at_ms: now_ms - 35 * 60_000,
        },
        CodexQuota {
            source_id: "codex-secondary".to_owned(),
            pool_id: "gemini".to_owned(),
            window_duration_minutes: 1_440,
            remaining_basis_points: Some(5_000),
            reset_at_ms: Some(now_ms + 5 * 3_600_000),
            observed_at_ms: now_ms - 120_000,
        },
        CodexQuota {
            source_id: "codex-secondary".to_owned(),
            pool_id: "unknown".to_owned(),
            window_duration_minutes: 300,
            remaining_basis_points: None,
            reset_at_ms: None,
            observed_at_ms: now_ms - 5 * 60_000,
        },
    ];
    let antigravity = vec![
        AntigravityQuota {
            source_id: "ag-primary".to_owned(),
            pool_id: "gemini".to_owned(),
            window_id: "five_hour".to_owned(),
            remaining_basis_points: Some(2_500),
            reset_at_ms: Some(now_ms + 3 * 3_600_000),
            observed_at_ms: now_ms - 90_000,
        },
        AntigravityQuota {
            source_id: "ag-primary".to_owned(),
            pool_id: "gemini_4_argon".to_owned(),
            window_id: "weekly".to_owned(),
            remaining_basis_points: None,
            reset_at_ms: Some(now_ms + 4 * 86_400_000),
            observed_at_ms: now_ms - 180_000,
        },
    ];
    (codex, antigravity)
}

pub fn build_snapshot(
    selection: &RangeSelection,
    today: NaiveDate,
    now_ms: i64,
) -> Result<DashboardSnapshot, String> {
    selection.validate()?;
    let window = selection.window(today)?;
    let mut dates = Vec::new();
    let mut date = window.0;
    while date <= window.1 {
        dates.push(date);
        date += Duration::days(1);
    }
    let mut daily = dates
        .iter()
        .map(|date| empty_daily(&date.format("%Y-%m-%d").to_string()))
        .collect::<Vec<_>>();
    let daily_index = dates
        .iter()
        .enumerate()
        .map(|(index, date)| (*date, index))
        .collect::<HashMap<_, _>>();

    let mut local = UsageTotals::default();
    let mut by_model = Vec::new();
    let mut by_tool = Vec::new();
    let mut by_project = Vec::new();

    let mut remote_device_totals = HashMap::<&'static str, UsageTotals>::new();
    let mut remote_daily = HashMap::<(&'static str, String), DailyUsage>::new();
    let mut remote_by_model = Vec::<(String, UsageBreakdown)>::new();
    let mut remote_by_tool = Vec::<(String, UsageBreakdown)>::new();
    let mut remote_by_project = Vec::<(String, UsageBreakdown)>::new();

    for current_date in &dates {
        let offset = (today - *current_date).num_days();
        let day = &mut daily[daily_index[current_date]];
        for record in local_records_for_offset(offset) {
            apply_record(&mut local, &record);
            apply_daily(day, &record);
            apply_breakdown_row(
                &mut by_model,
                record.model,
                record.model,
                record.tool,
                &record,
            );
            apply_breakdown_row(&mut by_tool, record.tool, record.tool, record.tool, &record);
            if let Some((project_id, project_name)) = record.project {
                apply_breakdown_row(
                    &mut by_project,
                    project_id,
                    project_name,
                    record.tool,
                    &record,
                );
            }
        }
        for (owner, record) in remote_records_for_offset(offset) {
            let owner_totals = remote_device_totals.entry(owner).or_default();
            apply_record(owner_totals, &record);
            let date_string = current_date.format("%Y-%m-%d").to_string();
            let remote_day = remote_daily
                .entry((owner, date_string.clone()))
                .or_insert_with(|| empty_daily(&date_string));
            apply_daily(remote_day, &record);
            for (rows, key, label) in [
                (
                    &mut remote_by_model,
                    record.model.to_owned(),
                    record.model.to_owned(),
                ),
                (
                    &mut remote_by_tool,
                    record.tool.to_owned(),
                    record.tool.to_owned(),
                ),
            ] {
                apply_remote_breakdown(rows, owner, &key, &label, record.tool, &record);
            }
            if let Some((project_id, project_name)) = record.project {
                apply_remote_breakdown(
                    &mut remote_by_project,
                    owner,
                    project_id,
                    project_name,
                    record.tool,
                    &record,
                );
            }
        }
    }

    let mut remote = UsageTotals::default();
    let mut remote_by_device = Vec::new();
    for owner in ["device-a", "device-b"] {
        let usage = remote_device_totals.remove(owner).unwrap_or_default();
        remote = add_remote_totals(&remote, &usage);
        remote_by_device.push(RemoteDeviceUsage {
            owner_device_id: owner.to_owned(),
            total_tokens: usage.total_tokens,
            record_count: usage.record_count,
            estimated_cost_microusd: usage.estimated_cost_microusd,
            usage: to_remote_totals(&usage),
        });
    }
    remote_by_device.sort_by(|left, right| right.total_tokens.cmp(&left.total_tokens));

    let mut remote_daily_rows = remote_daily
        .into_iter()
        .map(|((owner, _), usage)| RemoteDailyUsage {
            owner_device_id: owner.to_owned(),
            usage,
        })
        .collect::<Vec<_>>();
    remote_daily_rows.sort_by(|left, right| {
        left.usage
            .date
            .cmp(&right.usage.date)
            .then_with(|| left.owner_device_id.cmp(&right.owner_device_id))
    });

    by_model.sort_by(|left, right| right.total_tokens.cmp(&left.total_tokens));
    by_tool.sort_by(|left, right| right.total_tokens.cmp(&left.total_tokens));
    by_project.sort_by(|left, right| right.total_tokens.cmp(&left.total_tokens));
    let remote_by_model = finalize_remote_breakdown(remote_by_model);
    let remote_by_tool = finalize_remote_breakdown(remote_by_tool);
    let remote_by_project = finalize_remote_breakdown(remote_by_project);

    let (session_usage, _session_activity) = build_sessions(window, today, now_ms);
    let (codex_quota, antigravity_quota) = build_quotas(now_ms);
    let identity = LocalIdentity {
        device_id: LOCAL_DEVICE_ID.to_owned(),
        display_name: "本机工作站".to_owned(),
        time_zone: "Asia/Shanghai".to_owned(),
    };

    Ok(DashboardSnapshot {
        data_revision: 42,
        schema_version: tokenscope_local_store::schema::VERSION,
        generated_at_ms: now_ms,
        range: selection.api_range().to_owned(),
        range_start_ms: Some(date_timestamp_ms(window.0)),
        range_end_ms: Some(date_timestamp_ms(window.1) + 86_400_000),
        time_zone: identity.time_zone.clone(),
        time_zone_valid: true,
        identity: Some(identity),
        local,
        remote: to_remote_totals(&remote),
        remote_by_device,
        remote_by_tool,
        remote_by_model,
        remote_by_project,
        unassigned: UsageTotals::default(),
        account_global: UsageTotals::default(),
        by_tool,
        by_model,
        model_activity: vec![
            ModelActivityBreakdown {
                tool_id: "codex".to_owned(),
                model_id: "openai/gpt-6".to_owned(),
                response_count: 3,
                time_scope: "selected_range".to_owned(),
            },
            ModelActivityBreakdown {
                tool_id: "claude".to_owned(),
                model_id: "anthropic/claude-sonnet-4-5".to_owned(),
                response_count: 8,
                time_scope: "selected_range".to_owned(),
            },
        ],
        by_project,
        session_usage,
        daily,
        remote_daily: remote_daily_rows,
        source_health: vec![
            SourceHealth {
                tool_id: "codex".to_owned(),
                last_scan_ms: Some(now_ms - 45_000),
                last_complete_scan_ms: Some(now_ms - 45_000),
                status: "complete".to_owned(),
                source_count: 3,
            },
            SourceHealth {
                tool_id: "claude".to_owned(),
                last_scan_ms: Some(now_ms - 8 * 60_000),
                last_complete_scan_ms: Some(now_ms - 20 * 60_000),
                status: "partial".to_owned(),
                source_count: 2,
            },
            SourceHealth {
                tool_id: "antigravity".to_owned(),
                last_scan_ms: Some(now_ms - 42 * 60_000),
                last_complete_scan_ms: None,
                status: "degraded".to_owned(),
                source_count: 1,
            },
            SourceHealth {
                tool_id: "pi".to_owned(),
                last_scan_ms: None,
                last_complete_scan_ms: None,
                status: "unknown".to_owned(),
                source_count: 0,
            },
        ],
        antigravity_quota,
        codex_quota,
        antigravity_activity: AntigravityActivitySummary {
            known_turns: 18,
            unknown_turns: 2,
            conversations: 6,
            by_model: vec![
                ("gemini-3-pro".to_owned(), 12),
                ("gemini-4-argon".to_owned(), 6),
            ],
        },
        sync_status: SyncOutboxStatus {
            pending: 3,
            deferred: 1,
            blocked: 0,
            oldest_pending_at_ms: Some(now_ms - 5 * 60_000),
            next_attempt_at_ms: Some(now_ms + 30_000),
            last_attempt_ms: Some(now_ms - 60_000),
            last_success_ms: Some(now_ms - 4 * 60_000),
            last_pull_seq: 128,
            last_pull_ms: Some(now_ms - 3 * 60_000),
            last_status: "success".to_owned(),
            last_error: None,
        },
    })
}

fn apply_remote_breakdown(
    rows: &mut Vec<(String, UsageBreakdown)>,
    owner: &str,
    key: &str,
    label: &str,
    tool_id: &str,
    record: &SyntheticRecord,
) {
    let map_key = format!("{owner}\u{1f}{key}");
    let index = rows.iter().position(|(row_key, _)| row_key == &map_key);
    let row = if let Some(index) = index {
        &mut rows[index].1
    } else {
        rows.push((
            map_key,
            UsageBreakdown {
                key: key.to_owned(),
                label: label.to_owned(),
                ..Default::default()
            },
        ));
        &mut rows.last_mut().expect("new remote row").1
    };
    row.total_tokens += record.total_tokens();
    row.record_count += 1;
    if record.cost_microusd.is_some() {
        add_optional_cost(&mut row.estimated_cost_microusd, record.cost_microusd);
    }
    match record.precision {
        PrecisionKind::Exact => row.exact_records += 1,
        PrecisionKind::Aggregate => row.aggregate_records += 1,
        PrecisionKind::Estimated => row.estimated_records += 1,
        PrecisionKind::Unknown => row.unknown_precision_records += 1,
    }
    push_unique_tool(&mut row.tool_ids, tool_id);
}

fn finalize_remote_breakdown(rows: Vec<(String, UsageBreakdown)>) -> Vec<RemoteUsageBreakdown> {
    let mut rows = rows
        .into_iter()
        .map(|(map_key, row)| {
            let owner = map_key
                .split('\u{1f}')
                .next()
                .unwrap_or_default()
                .to_owned();
            RemoteUsageBreakdown {
                owner_device_id: owner,
                key: row.key,
                label: row.label,
                total_tokens: row.total_tokens,
                record_count: row.record_count,
                estimated_cost_microusd: row.estimated_cost_microusd,
                exact_records: row.exact_records,
                aggregate_records: row.aggregate_records,
                estimated_records: row.estimated_records,
                unknown_precision_records: row.unknown_precision_records,
                untimed_records: row.untimed_records,
                tool_ids: row.tool_ids,
            }
        })
        .collect::<Vec<_>>();
    rows.sort_by(|left, right| {
        right
            .total_tokens
            .cmp(&left.total_tokens)
            .then_with(|| left.owner_device_id.cmp(&right.owner_device_id))
            .then_with(|| left.key.cmp(&right.key))
    });
    rows
}

pub fn build_supplemental(
    selection: &RangeSelection,
    today: NaiveDate,
    now_ms: i64,
) -> Result<SupplementalData, String> {
    let window = selection.window(today)?;
    let (_, session_activity) = build_sessions(window, today, now_ms);
    let budget_status = BudgetStatusSnapshot {
        generated_at_ms: now_ms,
        time_zone: "Asia/Shanghai".to_owned(),
        rules: vec![
            BudgetRuleStatus {
                rule_id: "budget-daily".to_owned(),
                label: "Codex 日预算".to_owned(),
                tool_id: Some("codex".to_owned()),
                period: "daily".to_owned(),
                period_key: today.format("%Y-%m-%d").to_string(),
                period_start_date: Some(today.format("%Y-%m-%d").to_string()),
                period_end_date: Some(today.format("%Y-%m-%d").to_string()),
                limit_microusd: 10_000_000,
                spent_microusd: 4_500_000,
                priced_records: 4,
                unpriced_records: 1,
                percent_used: 45.0,
                alert_level: "ok".to_owned(),
                enabled: true,
            },
            BudgetRuleStatus {
                rule_id: "budget-weekly".to_owned(),
                label: "全部工具周预算".to_owned(),
                tool_id: None,
                period: "weekly".to_owned(),
                period_key: "2026-W27".to_owned(),
                period_start_date: Some((today - Duration::days(3)).format("%Y-%m-%d").to_string()),
                period_end_date: Some((today + Duration::days(3)).format("%Y-%m-%d").to_string()),
                limit_microusd: 50_000_000,
                spent_microusd: 47_500_000,
                priced_records: 18,
                unpriced_records: 2,
                percent_used: 95.0,
                alert_level: "warning".to_owned(),
                enabled: true,
            },
            BudgetRuleStatus {
                rule_id: "budget-monthly".to_owned(),
                label: "Claude 月预算".to_owned(),
                tool_id: Some("claude".to_owned()),
                period: "monthly".to_owned(),
                period_key: today.format("%Y-%m").to_string(),
                period_start_date: None,
                period_end_date: None,
                limit_microusd: 100_000_000,
                spent_microusd: 120_000_000,
                priced_records: 22,
                unpriced_records: 3,
                percent_used: 120.0,
                alert_level: "exceeded".to_owned(),
                enabled: true,
            },
        ],
    };
    Ok(SupplementalData {
        availability: SupplementalAvailability {
            session_activity: true,
            budgets: true,
            subscriptions: true,
        },
        session_activity,
        budget_status: Some(budget_status),
        subscription_plans: vec![
            SubscriptionPlan {
                id: "sub-openai".to_owned(),
                tool_id: Some("codex".to_owned()),
                plan_name: "ChatGPT Plus".to_owned(),
                monthly_price_microusd: 20_000_000,
                billing_day: Some(1),
                enabled: true,
            },
            SubscriptionPlan {
                id: "sub-anthropic".to_owned(),
                tool_id: Some("claude".to_owned()),
                plan_name: "Claude Pro".to_owned(),
                monthly_price_microusd: 20_000_000,
                billing_day: Some(5),
                enabled: true,
            },
            SubscriptionPlan {
                id: "sub-free".to_owned(),
                tool_id: Some("antigravity".to_owned()),
                plan_name: "Free Tier".to_owned(),
                monthly_price_microusd: 0,
                billing_day: None,
                enabled: true,
            },
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::OverviewSource;
    use crate::data::{parse_strict_iso_date, RangePreset};
    use crate::data::{DemoSource, ReadOnlySource};
    use crate::projection::{resolve_scoped_totals, token_shares, DeviceScope};

    fn fixed_source() -> DemoSource {
        let today = parse_strict_iso_date("2026-06-18").unwrap();
        let now_ms = today
            .and_hms_opt(12, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis();
        DemoSource::with_clock(today, now_ms)
    }

    #[test]
    fn fixture_has_required_synthetic_coverage() {
        let source = fixed_source();
        let bundle = source
            .load(&RangeSelection::preset(RangePreset::All))
            .unwrap();
        let snapshot = bundle.snapshot;
        assert!(snapshot.local.total_tokens > u32::MAX as u64);
        assert_eq!(snapshot.remote_by_device.len(), 2);
        assert!(snapshot
            .by_model
            .iter()
            .any(|row| row.label == "openai/shared-model"));
        assert!(snapshot
            .by_model
            .iter()
            .any(|row| row.label == "anthropic/shared-model"));
        assert!(snapshot
            .daily
            .iter()
            .any(|day| day.total_tokens > 0 && day.input_tokens == 0 && day.cache_read_tokens > 0));
        assert!(snapshot
            .by_model
            .iter()
            .any(|row| row.estimated_cost_microusd.is_none()));
        assert!(snapshot.local.priced_records > 0 && snapshot.local.unpriced_records > 0);
        assert!(snapshot.daily.iter().any(|day| day.total_tokens == 0));
        assert!(!snapshot.session_usage.sessions.is_empty());
        assert!(snapshot.session_usage.sessions.iter().any(|session| session
            .display_name
            .as_deref()
            .is_some_and(|name| name.chars().count() > 30)));
        assert_eq!(bundle.supplemental.session_activity.len(), 1);
        assert_eq!(snapshot.codex_quota[0].remaining_basis_points, Some(0));
        assert_eq!(snapshot.codex_quota[3].remaining_basis_points, None);
    }

    #[test]
    fn fixture_numeric_metrics_follow_original_semantics() {
        let source = fixed_source();
        let bundle = source
            .load(&RangeSelection::preset(RangePreset::All))
            .unwrap();
        let snapshot = bundle.snapshot;
        let all = resolve_scoped_totals(&snapshot, &DeviceScope::All).unwrap();
        let local = resolve_scoped_totals(&snapshot, &DeviceScope::Local).unwrap();
        let remote_a =
            resolve_scoped_totals(&snapshot, &DeviceScope::Remote("device-a".to_owned())).unwrap();
        let remote_b =
            resolve_scoped_totals(&snapshot, &DeviceScope::Remote("device-b".to_owned())).unwrap();
        assert_eq!(remote_a.total_tokens, 200);
        assert_eq!(remote_b.total_tokens, 300);
        assert_eq!(snapshot.remote.total_tokens, 500);
        assert_eq!(all.total_tokens, local.total_tokens + 500);

        let shares = token_shares(&UsageTotals {
            total_tokens: 1_250,
            input_tokens: 100,
            cache_read_tokens: 800,
            cache_write_tokens: 100,
            output_tokens: 200,
            unclassified_tokens: 50,
            reasoning_tokens: 40,
            ..Default::default()
        })
        .unwrap();
        assert!((shares.cache_read_fraction.unwrap() - 0.8).abs() < f64::EPSILON);
    }

    #[test]
    fn check_data_does_not_open_a_window_or_return_private_content() {
        let summary = fixed_source().check().unwrap();
        assert_eq!(summary.mode, "demo");
        assert!(summary.rows > 0);
        assert_eq!(summary.checksum, "ok");
    }

    #[test]
    fn read_only_source_rejects_missing_file_without_creating_it() {
        let path = std::env::temp_dir().join(format!(
            "tokenscope-native-missing-{}.sqlite",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let source = ReadOnlySource::new(&path);
        assert!(source
            .load(&RangeSelection::preset(RangePreset::All))
            .is_err());
        assert!(!path.exists());
    }
}
