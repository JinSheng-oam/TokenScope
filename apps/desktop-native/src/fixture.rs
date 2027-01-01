use std::collections::HashMap;

use chrono::{Duration, NaiveDate};
use tokenscope_local_store::{
    AntigravityActivitySummary, AntigravityQuota, CodexQuota, DailyUsage, DashboardSnapshot,
    LocalIdentity, ModelActivityBreakdown, RemoteDailyUsage, RemoteDeviceUsage,
    RemoteUsageBreakdown, RemoteUsageTotals, SessionUsage, SessionUsagePage, SourceHealth,
    SyncOutboxStatus, UsageBreakdown, UsageTotals,
};

use crate::data::{
    ActivityState, BudgetRuleStatus, BudgetStatusSnapshot, OutputSpeedView, RangePreset,
    RangeSelection, SessionActivityView, SubscriptionPlan, SupplementalAvailability,
    SupplementalData,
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

const DEMO_DAYS: usize = 287;
const DEMO_TOTAL_TOKENS: u64 = 29_252_000_000;
const DEMO_PROJECT_TOKENS: u64 = 28_400_000_000;
const DEMO_INPUT_TOKENS: u64 = 1_311_000_000;
const DEMO_CACHE_READ_TOKENS: u64 = 27_740_000_000;
const DEMO_OUTPUT_TOKENS: u64 = 123_262_036;
const DEMO_REASONING_TOKENS: u64 = 55_243_337;
const DEMO_COST_MICROUSD: i64 = 4_869_103_448;
const DEMO_SAVINGS_MICROUSD: i64 = 36_642_206_897;

#[derive(Clone, Copy)]
struct DemoModelBucket {
    name: &'static str,
    remaining: u64,
    tool: &'static str,
}

#[derive(Clone, Copy)]
struct DemoProjectBucket {
    key: &'static str,
    label: &'static str,
    remaining: u64,
}

fn distribute_even(total: u64, count: usize) -> Vec<u64> {
    let base = total / count as u64;
    let remainder = total % count as u64;
    (0..count)
        .map(|index| base + u64::from(index < remainder as usize))
        .collect()
}

fn build_demo_model_buckets() -> Vec<DemoModelBucket> {
    let top = [
        ("openai/gpt-5.6-luna", 4_919_810_064_u64),
        ("google/gemini-3.8-flash", 3_313_928_692),
        ("openai/gpt-6-luna", 2_993_632_854),
        ("openai/gpt-5.6-sol", 2_133_085_978),
        ("openai/gpt-6.1-sol", 1_546_252_177),
    ];
    let fixed = [
        ("openai/shared-model", "codex", 900_000_000_u64),
        ("anthropic/shared-model", "claude", 850_000_000),
        ("openai/gpt-6", "codex", 1_200_000_000),
        ("anthropic/unpriced-preview", "claude", 1_150_000_000),
        ("openai/cache-only", "codex", 700_000_000),
    ];
    let extra_models = [
        ("openai/gpt-5-mini", "codex"),
        ("anthropic/claude-sonnet-4-5", "claude"),
        ("google/gemini-3.8-pro", "antigravity"),
        ("deepseek/deepseek-v4", "deepseek-harness"),
        ("openai/gpt-6-codex", "codex"),
        ("anthropic/claude-opus-4", "claude"),
        ("google/gemini-3.8-flash-lite", "antigravity"),
        ("moonshot/kimi-k2", "claude"),
    ];
    let top_sum: u64 = top.iter().map(|(_, tokens)| *tokens).sum();
    let fixed_sum: u64 = fixed.iter().map(|(_, _, tokens)| *tokens).sum();
    let extra = distribute_even(DEMO_TOTAL_TOKENS - top_sum - fixed_sum, extra_models.len());
    let mut buckets = top
        .iter()
        .map(|(name, tokens)| DemoModelBucket {
            name,
            remaining: *tokens,
            tool: "codex",
        })
        .collect::<Vec<_>>();
    buckets.extend(
        extra_models
            .iter()
            .zip(extra)
            .map(|((name, tool), tokens)| DemoModelBucket {
                name,
                remaining: tokens,
                tool,
            }),
    );
    buckets.extend(fixed.iter().map(|(name, tool, tokens)| DemoModelBucket {
        name,
        remaining: *tokens,
        tool,
    }));
    buckets
}

fn build_demo_project_buckets() -> Vec<DemoProjectBucket> {
    let top = [
        ("prj-tokenscope", "TokenScope", 3_161_363_008_u64),
        ("prj-app-proxy", "指定应用代理", 2_998_304_900),
        ("prj-password-manager", "密码管理-utools", 2_213_200_000),
        ("prj-xingcai2", "xingcai2", 1_492_582_765),
        ("prj-codex", "Codex", 1_446_016_374),
    ];
    let others = [
        (PROJECT_SYNC, "跨端同步"),
        (PROJECT_LONG, LONG_PROJECT_NAME),
        ("prj-workbuddy", "WorkBuddy"),
        ("prj-jindeploy", "JinDeploy"),
        ("prj-support", "客服工单"),
        ("prj-analytics", "数据分析"),
        ("prj-ops", "运维脚本"),
        ("prj-web", "网页重构"),
        ("prj-mobile", "移动端"),
        ("prj-tests", "自动化测试"),
        ("prj-docs", "文档助手"),
        ("prj-platform", "内部平台"),
        ("prj-toolbox", "工具箱"),
        ("prj-lab", "临时试验"),
    ];
    let top_sum: u64 = top.iter().map(|(_, _, tokens)| *tokens).sum();
    let extra = distribute_even(DEMO_PROJECT_TOKENS - top_sum, others.len());
    let mut buckets = top
        .iter()
        .map(|(key, label, tokens)| DemoProjectBucket {
            key,
            label,
            remaining: *tokens,
        })
        .collect::<Vec<_>>();
    buckets.extend(
        others
            .iter()
            .zip(extra)
            .map(|((key, label), tokens)| DemoProjectBucket {
                key,
                label,
                remaining: tokens,
            }),
    );
    buckets
}

fn demo_daily_totals() -> Vec<u64> {
    let mut weights = vec![0.0_f64; DEMO_DAYS];
    for (index, weight) in weights.iter_mut().enumerate() {
        if index == 7 || index == 31 {
            continue;
        }
        let progress = index as f64 / (DEMO_DAYS - 1) as f64;
        let baseline = 10.0 + 150.0 * progress.powf(2.0);
        let wiggle = 1.0 + 0.16 * (index as f64 * 0.61).sin() + 0.08 * (index as f64 * 1.37).sin();
        let jag = ((index * 37 % 19) as f64 / 18.0 - 0.5) * (0.35 + 0.4 * progress);
        *weight = (baseline * (wiggle + jag)).max(0.0);
    }
    for (index, spike) in [
        (165_usize, 900.0_f64),
        (228, 470.0),
        (262, 350.0),
        (214, 150.0),
        (135, 90.0),
        (150, 70.0),
        (176, 90.0),
        (190, 80.0),
        (200, 90.0),
        (240, 90.0),
        (248, 110.0),
        (272, 100.0),
        (284, 120.0),
        (96, 45.0),
        (118, 55.0),
    ] {
        weights[index] += spike;
    }
    let weight_sum = weights.iter().sum::<f64>();
    let mut totals = weights
        .iter()
        .map(|weight| (weight / weight_sum * DEMO_TOTAL_TOKENS as f64).floor() as u64)
        .collect::<Vec<_>>();
    let assigned = totals.iter().sum::<u64>();
    if let Some(last) = totals.iter_mut().rev().find(|value| **value > 0) {
        *last += DEMO_TOTAL_TOKENS - assigned;
    }
    totals
}

fn proportional_u64(total: u64, part: u64, whole: u64) -> u64 {
    if whole == 0 {
        0
    } else {
        ((u128::from(total) * u128::from(part)) / u128::from(whole)) as u64
    }
}

fn proportional_i64(total: i64, part: u64, whole: u64) -> i64 {
    if whole == 0 {
        0
    } else {
        ((i128::from(total) * i128::from(part)) / i128::from(whole)) as i64
    }
}

fn build_demo_local_records() -> Vec<Vec<SyntheticRecord>> {
    let mut models = build_demo_model_buckets();
    let mut projects = build_demo_project_buckets();
    let daily = demo_daily_totals();
    let mut by_offset = vec![Vec::<SyntheticRecord>::new(); DEMO_DAYS];
    let mut model_index = 0_usize;
    let mut project_index = 0_usize;

    for day_index in 0..DEMO_DAYS {
        let mut day_remaining = daily[day_index];
        while day_remaining > 0 {
            while model_index < models.len() && models[model_index].remaining == 0 {
                model_index += 1;
            }
            while project_index < projects.len() && projects[project_index].remaining == 0 {
                project_index += 1;
            }
            assert!(model_index < models.len(), "demo model buckets exhausted");
            let model = models[model_index];
            let project = projects.get(project_index).copied();
            let mut amount = day_remaining.min(model.remaining);
            if let Some(project_bucket) = project {
                amount = amount.min(project_bucket.remaining);
            }
            assert!(amount > 0, "demo record amount must advance");
            by_offset[DEMO_DAYS - 1 - day_index].push(SyntheticRecord {
                model: model.name,
                tool: model.tool,
                project: project.map(|bucket| (bucket.key, bucket.label)),
                input: 0,
                cache_read: 0,
                cache_write: 0,
                output: 0,
                unclassified: amount,
                reasoning: None,
                cost_microusd: None,
                savings_microusd: None,
                precision: PrecisionKind::Exact,
            });
            day_remaining -= amount;
            models[model_index].remaining -= amount;
            if project.is_some() {
                projects[project_index].remaining -= amount;
            }
        }
    }

    let mut flat = Vec::new();
    for day in &mut by_offset {
        for record in day {
            flat.push(record);
        }
    }

    let cache_only_indices = flat
        .iter()
        .enumerate()
        .filter_map(|(index, record)| (record.model == "openai/cache-only").then_some(index))
        .collect::<Vec<_>>();
    let cache_only_total = cache_only_indices
        .iter()
        .map(|index| flat[*index].unclassified)
        .sum::<u64>();
    for index in &cache_only_indices {
        let amount = flat[*index].unclassified;
        let record = &mut *flat[*index];
        record.cache_read = amount;
        record.unclassified = 0;
        record.reasoning = Some(0);
        record.cost_microusd = Some(0);
    }

    let normal_indices = flat
        .iter()
        .enumerate()
        .filter_map(|(index, record)| (record.model != "openai/cache-only").then_some(index))
        .collect::<Vec<_>>();
    let normal_total = normal_indices
        .iter()
        .map(|index| flat[*index].unclassified)
        .sum::<u64>();
    let mut remaining_total = normal_total;
    let mut remaining_input = DEMO_INPUT_TOKENS;
    let mut remaining_cache = DEMO_CACHE_READ_TOKENS - cache_only_total;
    let mut remaining_output = DEMO_OUTPUT_TOKENS;
    for (position, index) in normal_indices.iter().enumerate() {
        let amount = flat[*index].unclassified;
        let last = position + 1 == normal_indices.len();
        let (input, cache_read, output) = if last {
            (remaining_input, remaining_cache, remaining_output)
        } else {
            (
                proportional_u64(remaining_input, amount, remaining_total),
                proportional_u64(remaining_cache, amount, remaining_total),
                proportional_u64(remaining_output, amount, remaining_total),
            )
        };
        let unclassified = amount
            .checked_sub(input + cache_read + output)
            .expect("demo token breakdown remains non-negative");
        let record = &mut *flat[*index];
        record.input = input;
        record.cache_read = cache_read;
        record.output = output;
        record.unclassified = unclassified;
        remaining_total -= amount;
        remaining_input -= input;
        remaining_cache -= cache_read;
        remaining_output -= output;
    }
    assert_eq!(
        remaining_total + remaining_input + remaining_cache + remaining_output,
        0
    );

    let priced_indices = normal_indices
        .iter()
        .copied()
        .filter(|index| flat[*index].model != "anthropic/unpriced-preview")
        .collect::<Vec<_>>();
    let priced_total = priced_indices
        .iter()
        .map(|index| flat[*index].total_tokens())
        .sum::<u64>();
    let mut remaining_cost = DEMO_COST_MICROUSD;
    let mut remaining_priced = priced_total;
    for (position, index) in priced_indices.iter().enumerate() {
        let amount = flat[*index].total_tokens();
        let last = position + 1 == priced_indices.len();
        let cost = if last {
            remaining_cost
        } else {
            proportional_i64(remaining_cost, amount, remaining_priced)
        };
        flat[*index].cost_microusd = Some(cost);
        remaining_cost -= cost;
        remaining_priced -= amount;
    }
    assert_eq!(remaining_cost, 0);

    let mut remaining_reasoning = DEMO_REASONING_TOKENS;
    let mut remaining_reasoning_output = DEMO_OUTPUT_TOKENS;
    let output_indices = normal_indices
        .iter()
        .copied()
        .filter(|index| flat[*index].output > 0)
        .collect::<Vec<_>>();
    for (position, index) in output_indices.iter().enumerate() {
        let output = flat[*index].output;
        let last = position + 1 == output_indices.len();
        let reasoning = if last {
            remaining_reasoning
        } else {
            proportional_u64(remaining_reasoning, output, remaining_reasoning_output).min(output)
        };
        flat[*index].reasoning = Some(reasoning);
        remaining_reasoning -= reasoning;
        remaining_reasoning_output -= output;
    }
    assert_eq!(remaining_reasoning, 0);

    let savings_indices = flat
        .iter()
        .enumerate()
        .filter_map(|(index, record)| (record.cache_read > 0).then_some(index))
        .collect::<Vec<_>>();
    let savings_cache_total = savings_indices
        .iter()
        .map(|index| flat[*index].cache_read)
        .sum::<u64>();
    let mut remaining_savings = DEMO_SAVINGS_MICROUSD;
    let mut remaining_savings_cache = savings_cache_total;
    for (position, index) in savings_indices.iter().enumerate() {
        let cache_read = flat[*index].cache_read;
        let last = position + 1 == savings_indices.len();
        let savings = if last {
            remaining_savings
        } else {
            proportional_i64(remaining_savings, cache_read, remaining_savings_cache)
        };
        flat[*index].savings_microusd = Some(savings);
        remaining_savings -= savings;
        remaining_savings_cache -= cache_read;
    }
    assert_eq!(remaining_savings, 0);

    let remote_exact_records = 3_usize;
    let all_records = flat.len() + remote_exact_records;
    let target_all_exact = (all_records as f64 * 0.644).round() as usize;
    let target_local_exact = target_all_exact
        .saturating_sub(remote_exact_records)
        .clamp(3, flat.len().saturating_sub(3));
    let needed_non_exact = flat.len() - target_local_exact;
    let unpriced_position = flat
        .iter()
        .position(|record| record.model == "anthropic/unpriced-preview")
        .expect("demo unpriced model");
    let cache_position = flat
        .iter()
        .position(|record| record.model == "openai/cache-only")
        .expect("demo cache-only model");
    let unknown_position = flat
        .iter()
        .position(|record| record.model == "openai/gpt-5.6-luna")
        .expect("demo exact model");
    flat[unpriced_position].precision = PrecisionKind::Estimated;
    flat[cache_position].precision = PrecisionKind::Aggregate;
    flat[unknown_position].precision = PrecisionKind::Unknown;
    let mut assigned_non_exact = 3_usize;
    for record in &mut flat {
        if assigned_non_exact >= needed_non_exact {
            break;
        }
        if record.precision == PrecisionKind::Exact {
            record.precision = match assigned_non_exact % 3 {
                0 => PrecisionKind::Aggregate,
                1 => PrecisionKind::Estimated,
                _ => PrecisionKind::Unknown,
            };
            assigned_non_exact += 1;
        }
    }
    by_offset
}

pub(crate) fn budget_usage(days: usize) -> Vec<tokenscope_local_store::BudgetUsageTotals> {
    let mut totals = std::collections::BTreeMap::new();
    for record in build_demo_local_records().into_iter().take(days).flatten() {
        let usage = totals.entry(record.tool).or_insert_with(|| {
            tokenscope_local_store::BudgetUsageTotals {
                tool_id: record.tool.into(),
                ..Default::default()
            }
        });
        if let Some(cost) = record.cost_microusd {
            usage.spent_microusd += cost;
            usage.priced_records += 1;
        } else {
            usage.unpriced_records += 1;
        }
    }
    totals.into_values().collect()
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

fn demo_window(
    selection: &RangeSelection,
    today: NaiveDate,
) -> Result<(NaiveDate, NaiveDate), String> {
    if selection.preset == RangePreset::All {
        Ok((today - Duration::days((DEMO_DAYS - 1) as i64), today))
    } else {
        selection.window(today)
    }
}

struct DemoSessionSpec<'a> {
    session_id: &'a str,
    tool_id: &'a str,
    display_name: &'a str,
    total_tokens: u64,
    model_id: &'a str,
    project_id: &'a str,
    last_event_at_ms: i64,
    observed_at_ms: i64,
    response_count: u64,
    state: ActivityState,
    speed_kind: &'a str,
    output_tokens: u64,
    generation_ms: u64,
}

fn demo_session(spec: DemoSessionSpec<'_>) -> (SessionUsage, SessionActivityView) {
    let DemoSessionSpec {
        session_id,
        tool_id,
        display_name,
        total_tokens,
        model_id,
        project_id,
        last_event_at_ms,
        observed_at_ms,
        response_count,
        state,
        speed_kind,
        output_tokens,
        generation_ms,
    } = spec;
    let output_tokens_in_session = total_tokens / 10;
    let cache_read_tokens = total_tokens * 55 / 100;
    let input_uncached_tokens = total_tokens - output_tokens_in_session - cache_read_tokens;
    let session = SessionUsage {
        session_id: session_id.to_owned(),
        tool_id: tool_id.to_owned(),
        total_tokens,
        input_uncached_tokens,
        cache_read_tokens,
        cache_write_tokens: 0,
        usage_record_count: 1,
        exact_records: 1,
        aggregate_records: 0,
        estimated_records: 0,
        unknown_precision_records: 0,
        untimed_records: 0,
        model_count: 1,
        known_response_count: Some(response_count),
        unknown_response_count: None,
        last_event_at_ms: Some(last_event_at_ms),
        activity_observed_at_ms: Some(observed_at_ms),
        display_name: Some(display_name.to_owned()),
        project_ids: vec![project_id.to_owned()],
        models: serde_json::from_value(serde_json::json!([{
            "model_id": model_id, "total_tokens": total_tokens, "record_count": 1
        }]))
        .expect("demo model usage must follow the local store schema"),
    };
    let activity = SessionActivityView {
        tool_id: tool_id.to_owned(),
        session_id: session_id.to_owned(),
        state,
        observed_at_ms,
        display_name: Some(display_name.to_owned()),
        model_id: Some(model_id.to_owned()),
        output_speed: Some(OutputSpeedView {
            output_tokens,
            generation_ms,
            completed_at_ms: observed_at_ms,
            kind: speed_kind.to_owned(),
            request_count: Some(1),
            ttft_ms: Some(850),
        }),
    };
    (session, activity)
}

fn build_sessions(
    window: (NaiveDate, NaiveDate),
    today: NaiveDate,
    now_ms: i64,
) -> (SessionUsagePage, Vec<SessionActivityView>) {
    if today < window.0 || today > window.1 {
        return (
            SessionUsagePage {
                sessions: Vec::new(),
                total: 0,
                offset: 0,
                limit: 10,
            },
            Vec::new(),
        );
    }
    let specs = [
        DemoSessionSpec {
            session_id: "sess_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            project_id: "prj-tokenscope",
            tool_id: "codex",
            display_name: "重构",
            total_tokens: 128_633_261,
            model_id: "vercel/deepseek/deepseek-v4.1-flash",
            last_event_at_ms: now_ms - 10_000,
            observed_at_ms: now_ms - 10_000,
            response_count: 12,
            state: ActivityState::Generating,
            speed_kind: "turn_est",
            output_tokens: 992,
            generation_ms: 10_000,
        },
        DemoSessionSpec {
            session_id: "sess_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            project_id: "prj-codex",
            tool_id: "codex",
            display_name: "推送今日世界热门新闻和GitHub每日热榜",
            total_tokens: 38_000_583,
            model_id: "gpt-6 luna",
            last_event_at_ms: now_ms - 4 * 3_600_000,
            observed_at_ms: now_ms - 4 * 3_600_000,
            response_count: 7,
            state: ActivityState::Recent,
            speed_kind: "turn_est",
            output_tokens: 501,
            generation_ms: 10_000,
        },
        DemoSessionSpec {
            session_id: "sess_cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc",
            project_id: "prj-app-proxy",
            tool_id: "antigravity",
            display_name: "System Crash And Auto Reboot",
            total_tokens: 640_911,
            model_id: "gemini-4-helium",
            last_event_at_ms: now_ms - 12 * 3_600_000,
            observed_at_ms: now_ms - 12 * 3_600_000,
            response_count: 3,
            state: ActivityState::Recent,
            speed_kind: "ag_decode",
            output_tokens: 384,
            generation_ms: 1_000,
        },
        DemoSessionSpec {
            session_id: "sess_ddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd",
            project_id: "prj-password-manager",
            tool_id: "codex",
            display_name: "开发",
            total_tokens: 977_193_535,
            model_id: "command/deepseek/deepseek-v4.1-flash",
            last_event_at_ms: now_ms - 13 * 3_600_000,
            observed_at_ms: now_ms - 13 * 3_600_000,
            response_count: 21,
            state: ActivityState::Recent,
            speed_kind: "turn_est",
            output_tokens: 417,
            generation_ms: 10_000,
        },
        DemoSessionSpec {
            session_id: "sess_eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
            project_id: "prj-tokenscope",
            tool_id: "antigravity",
            display_name: "Git Commit And Push",
            total_tokens: 16_836_763,
            model_id: "gemini-4-helium",
            last_event_at_ms: now_ms - 14 * 3_600_000,
            observed_at_ms: now_ms - 14 * 3_600_000,
            response_count: 6,
            state: ActivityState::Recent,
            speed_kind: "ag_decode",
            output_tokens: 317,
            generation_ms: 1_000,
        },
        DemoSessionSpec {
            session_id: "sess_ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
            project_id: "prj-xingcai2",
            tool_id: "claude",
            display_name: "跨地区多租户财务结算数据核对与历史审批记录迁移后的回归验证专题会话（含超长中文名称裁切测试）",
            total_tokens: 12_345_678,
            model_id: "claude-sonnet-4-5",
            last_event_at_ms: now_ms - 5 * 86_400_000,
            observed_at_ms: now_ms - 5 * 86_400_000,
            response_count: 8,
            state: ActivityState::Recent,
            speed_kind: "claude_decode",
            output_tokens: 220,
            generation_ms: 1_000,
        },
    ];
    let mut sessions = Vec::with_capacity(specs.len());
    let mut activities = Vec::with_capacity(specs.len());
    for spec in specs {
        let (session, activity) = demo_session(spec);
        sessions.push(session);
        activities.push(activity);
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
    let window = demo_window(selection, today)?;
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
    let demo_records = build_demo_local_records();

    for current_date in &dates {
        let offset = (today - *current_date).num_days();
        let day = &mut daily[daily_index[current_date]];
        let records = demo_records
            .get(offset.max(0) as usize)
            .cloned()
            .unwrap_or_default();
        for record in records {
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
    let window = demo_window(selection, today)?;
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
        local_accounts: None,
        availability: SupplementalAvailability {
            session_activity: true,
            budgets: true,
            subscriptions: true,
        },
        session_activity,
        budget_status: Some(budget_status),
        budget_error: None,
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
        assert_eq!(bundle.supplemental.session_activity.len(), 6);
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
