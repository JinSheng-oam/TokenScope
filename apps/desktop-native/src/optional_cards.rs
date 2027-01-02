use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::NaiveDate;
use tokenscope_local_store::{
    AntigravityQuota, CodexQuota, DashboardSnapshot, UsageBreakdown, UsageTotals,
};

use crate::data::{
    BudgetRuleStatus, RangePreset, RangeSelection, SubscriptionPlan, SupplementalData,
};
use crate::format::{
    format_adaptive_tokens, format_basis_points, format_compact_tokens, format_cost,
    format_cost_i128, format_millions_tokens, format_number, format_ratio, format_relative_time,
    format_tool_label, DisplayCurrency,
};
use crate::projection::{
    resolve_scoped_breakdown, resolve_scoped_daily, token_shares, DeviceScope,
};

const QUOTA_STALE_MS: i64 = 15 * 60_000;
const ANTIGRAVITY_OBSOLETE_MS: i64 = 30 * 60_000;
const DAY_MS: i64 = 86_400_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CardFactView {
    pub label: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CardRowView {
    pub key: String,
    pub label: String,
    pub detail: String,
    pub value: String,
    pub share: String,
    pub bar: f32,
    pub status: String,
    pub status_kind: i32,
    pub tokens_full: String,
    pub tokens_compact: String,
    pub tokens_m_compact: String,
    pub share_fraction: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SupportCardView {
    pub title: String,
    pub subtitle: String,
    pub badge: String,
    pub hero_label: String,
    pub hero: String,
    pub hero_note: String,
    pub empty_text: String,
    pub facts: Vec<CardFactView>,
    pub rows: Vec<CardRowView>,
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OptionalCardsView {
    pub integrity: SupportCardView,
    pub tools: SupportCardView,
    pub projects: SupportCardView,
    pub quotas: SupportCardView,
    pub cost: SupportCardView,
    pub efficiency: SupportCardView,
    pub devices: SupportCardView,
    pub activity: SupportCardView,
    pub resets: SupportCardView,
    pub budget: SupportCardView,
    pub subscription_roi: SupportCardView,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct UnifiedQuota {
    pub(crate) provider: &'static str,
    pub(crate) provider_label: &'static str,
    pub(crate) name: String,
    pub(crate) period: String,
    pub(crate) remaining_basis_points: Option<u16>,
    pub(crate) reset_at_ms: Option<i64>,
    pub(crate) observed_at_ms: i64,
    pub(crate) stale: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BudgetTier {
    Exceeded,
    Warning,
    Ok,
}

impl BudgetTier {
    fn priority(self) -> u8 {
        match self {
            Self::Exceeded => 0,
            Self::Warning => 1,
            Self::Ok => 2,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Exceeded => "超额",
            Self::Warning => "预警",
            Self::Ok => "正常",
        }
    }

    fn status_kind(self) -> i32 {
        match self {
            Self::Exceeded => 3,
            Self::Warning => 2,
            Self::Ok => 1,
        }
    }
}

#[derive(Clone, Debug)]
struct RoiSummary {
    period_days: i64,
    monthly_subscription_microusd: i128,
    prorated_subscription_microusd: i128,
    api_cost_microusd: Option<i64>,
    roi_multiple: Option<f64>,
    net_difference_microusd: Option<i128>,
    paid_back: bool,
    active_plans: Vec<SubscriptionPlan>,
}

pub fn build_optional_cards(
    snapshot: &DashboardSnapshot,
    supplemental: &SupplementalData,
    selection: &RangeSelection,
    scope: &DeviceScope,
    totals: &UsageTotals,
    currency: DisplayCurrency,
    now_ms: i64,
) -> Result<OptionalCardsView, String> {
    let mut tool_rows =
        resolve_scoped_breakdown(&snapshot.by_tool, &snapshot.remote_by_tool, scope)
            .map_err(|error| error.to_string())?;
    let project_rows =
        resolve_scoped_breakdown(&snapshot.by_project, &snapshot.remote_by_project, scope)
            .map_err(|error| error.to_string())?;
    let mut model_rows =
        resolve_scoped_breakdown(&snapshot.by_model, &snapshot.remote_by_model, scope)
            .map_err(|error| error.to_string())?;
    sort_breakdown_by_tokens(&mut tool_rows);
    let project_rows = crate::projection::group_projects(project_rows, true)?.rows;
    sort_breakdown_by_tokens(&mut model_rows);

    let quotas = unified_quotas(&snapshot.codex_quota, &snapshot.antigravity_quota, now_ms);
    let roi = calculate_roi(snapshot, supplemental, selection, totals);

    Ok(OptionalCardsView {
        integrity: build_integrity(snapshot, &tool_rows, totals),
        tools: build_tool_ranking(&tool_rows, totals),
        projects: build_project_ranking(&project_rows),
        quotas: build_quota_card(snapshot, supplemental, scope, &quotas, now_ms),
        cost: build_cost_card(snapshot, supplemental, totals, &model_rows, &roi, currency),
        efficiency: build_efficiency_card(totals, currency),
        devices: build_devices_card(snapshot, currency, now_ms),
        activity: build_activity_card(snapshot, scope, now_ms),
        resets: build_resets_card(snapshot, supplemental, scope, &quotas, now_ms),
        budget: build_budget_card(supplemental, currency, now_ms),
        subscription_roi: build_subscription_roi_card(supplemental, &roi, &tool_rows, currency),
    })
}

fn base_card(title: &str) -> SupportCardView {
    SupportCardView {
        title: title.to_owned(),
        ..Default::default()
    }
}

fn fact(label: impl Into<String>, value: impl Into<String>) -> CardFactView {
    CardFactView {
        label: label.into(),
        value: value.into(),
    }
}

fn sorted_tier(rule: &BudgetRuleStatus) -> BudgetTier {
    let percent = if rule.percent_used.is_finite() {
        rule.percent_used
    } else {
        0.0
    };
    if rule.alert_level.eq_ignore_ascii_case("exceeded") || percent >= 100.0 {
        BudgetTier::Exceeded
    } else if rule.alert_level.eq_ignore_ascii_case("warning") || percent >= 80.0 {
        BudgetTier::Warning
    } else {
        BudgetTier::Ok
    }
}

fn enabled_budget_rules(supplemental: &SupplementalData) -> Vec<&BudgetRuleStatus> {
    let mut rules = supplemental
        .budget_status
        .as_ref()
        .map(|status| {
            status
                .rules
                .iter()
                .filter(|rule| rule.enabled)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    rules.sort_by(|left, right| {
        sorted_tier(left)
            .priority()
            .cmp(&sorted_tier(right).priority())
            .then_with(|| {
                right
                    .percent_used
                    .partial_cmp(&left.percent_used)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| left.rule_id.cmp(&right.rule_id))
    });
    rules
}

fn build_integrity(
    snapshot: &DashboardSnapshot,
    tool_rows: &[UsageBreakdown],
    totals: &UsageTotals,
) -> SupportCardView {
    let mut card = base_card("数据精度与时间校验");
    card.subtitle = format!("共 {} 笔记录", format_number(totals.record_count));
    card.badge = if snapshot.time_zone_valid {
        "时间校验通过".to_owned()
    } else {
        "时间校验异常".to_owned()
    };
    card.facts = vec![
        fact(
            "精确记录",
            format!("{} 笔", format_number(totals.exact_records)),
        ),
        fact(
            "聚合粗粒度",
            format!("{} 笔", format_number(totals.aggregate_records)),
        ),
        fact(
            "显式估算",
            format!("{} 笔", format_number(totals.estimated_records)),
        ),
        fact(
            "精度未知",
            format!("{} 笔", format_number(totals.unknown_precision_records)),
        ),
    ];
    let untimed = tool_rows
        .iter()
        .fold(0_u64, |sum, row| sum.saturating_add(row.untimed_records));
    let zone = if snapshot.time_zone.trim().is_empty() {
        "未提供"
    } else {
        snapshot.time_zone.trim()
    };
    card.note = if !snapshot.time_zone_valid {
        format!("时区 {zone} 无效或回退，自然日边界需要谨慎解读。")
    } else if untimed > 0 {
        format!("时间未知 {} 条，不进入日趋势。", format_number(untimed))
    } else {
        format!(
            "时间戳与归属校验完整 · 共 {} 笔有效记录",
            format_number(totals.record_count)
        )
    };
    card.empty_text = "当前范围没有精度记录".to_owned();
    card
}

fn sort_breakdown_by_tokens(rows: &mut [UsageBreakdown]) {
    rows.sort_by(|left, right| {
        right
            .total_tokens
            .cmp(&left.total_tokens)
            .then_with(|| left.key.cmp(&right.key))
            .then_with(|| left.label.cmp(&right.label))
    });
}

fn ranking_row(
    label: String,
    detail: String,
    value: String,
    share: String,
    bar: f32,
) -> CardRowView {
    CardRowView {
        label,
        detail,
        value,
        share,
        bar,
        ..Default::default()
    }
}

fn build_tool_ranking(rows: &[UsageBreakdown], totals: &UsageTotals) -> SupportCardView {
    let mut card = base_card("工具用量分布");
    card.subtitle = format!("{} 个工具", rows.len());
    card.empty_text = "当前范围内暂无工具用量".to_owned();
    let top = rows.first().map_or(0, |row| row.total_tokens);
    card.rows = rows
        .iter()
        .map(|row| {
            let share = (totals.total_tokens > 0)
                .then(|| row.total_tokens as f64 / totals.total_tokens as f64);
            ranking_row(
                format_tool_label(&row.label).to_owned(),
                format!(
                    "{} 笔记录{}",
                    format_number(row.record_count),
                    untimed_suffix(row.untimed_records)
                ),
                format_compact_tokens(row.total_tokens),
                format_ratio(share),
                relative_bar(row.total_tokens, top),
            )
        })
        .collect();
    card
}

fn untimed_suffix(untimed: u64) -> String {
    if untimed > 0 {
        format!(" · 时间未知 {}", format_number(untimed))
    } else {
        String::new()
    }
}

fn build_project_ranking(rows: &[UsageBreakdown]) -> SupportCardView {
    let mut card = base_card("项目用量分布");
    card.subtitle = format!("{} 个项目", rows.len());
    card.empty_text = "当前范围内暂无项目用量".to_owned();
    let top = rows.first().map_or(0, |row| row.total_tokens);
    let project_total = rows
        .iter()
        .map(|row| u128::from(row.total_tokens))
        .sum::<u128>();
    card.rows = rows
        .iter()
        .map(|row| {
            let share = (project_total > 0).then(|| row.total_tokens as f64 / project_total as f64);
            let label = if row.label.trim().is_empty() {
                format!("未知项目（{}）", short_key(&row.key))
            } else {
                row.label.clone()
            };
            let mut result = ranking_row(
                label,
                format!(
                    "{} 笔记录{}",
                    format_number(row.record_count),
                    untimed_suffix(row.untimed_records)
                ),
                format_compact_tokens(row.total_tokens),
                format_ratio(share),
                relative_bar(row.total_tokens, top),
            );
            result.key.clone_from(&row.key);
            result.tokens_full = format_number(row.total_tokens);
            result.tokens_compact = format_adaptive_tokens(row.total_tokens);
            result.tokens_m_compact = format_millions_tokens(row.total_tokens);
            result.share_fraction = share.unwrap_or(0.0).clamp(0.0, 1.0) as f32;
            result
        })
        .collect();
    card
}

fn relative_bar(value: u64, top: u64) -> f32 {
    if top > 0 {
        (value as f64 / top as f64).clamp(0.0, 1.0) as f32
    } else {
        0.0
    }
}

fn short_key(key: &str) -> String {
    if key.chars().count() <= 8 {
        return key.to_owned();
    }
    let suffix = key.chars().rev().take(8).collect::<String>();
    format!("…{}", suffix.chars().rev().collect::<String>())
}

fn quota_stale(observed_at_ms: i64, now_ms: i64) -> bool {
    now_ms.saturating_sub(observed_at_ms) > QUOTA_STALE_MS
}

pub(crate) fn quota_status(remaining: Option<u16>) -> (&'static str, i32) {
    match remaining {
        None => ("未知", 0),
        Some(0) => ("已耗尽", 3),
        Some(value) if value < 2_000 => ("即将用尽", 2),
        Some(_) => ("正常", 1),
    }
}

fn quota_status_priority(remaining: Option<u16>) -> u8 {
    match remaining {
        Some(0) => 0,
        Some(value) if value < 2_000 => 1,
        Some(_) => 2,
        None => 3,
    }
}

fn quota_name(pool_id: &str) -> String {
    let normalized = pool_id.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "claude_gpt" => "Claude / GPT".to_owned(),
        "gemini_4_argon" => "Gemini 4 Argon".to_owned(),
        "gemini" => "Gemini".to_owned(),
        "codex" => "Codex".to_owned(),
        _ => pool_id
            .split(['_', '-'])
            .filter(|part| !part.is_empty())
            .map(|part| {
                let mut chars = part.chars();
                match chars.next() {
                    Some(first) => {
                        format!("{}{}", first.to_ascii_uppercase(), chars.as_str())
                    }
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

fn codex_period(duration_minutes: u32) -> String {
    match duration_minutes {
        300 => "5 小时".to_owned(),
        10_080 => "每周".to_owned(),
        1_440 => "每日".to_owned(),
        value if value % 1_440 == 0 => format!("{} 天", value / 1_440),
        value => format!("{} 分钟", format_number(u64::from(value))),
    }
}

fn antigravity_period(window_id: &str) -> String {
    match window_id {
        "five_hour" => "5 小时",
        "weekly" => "每周",
        "daily" => "每日",
        _ => "其他周期",
    }
    .to_owned()
}

pub(crate) fn latest_codex_quotas(rows: &[CodexQuota]) -> Vec<&CodexQuota> {
    let mut latest = HashMap::<(&str, &str), i64>::new();
    for row in rows {
        let entry = latest
            .entry((row.source_id.as_str(), row.pool_id.as_str()))
            .or_insert(i64::MIN);
        *entry = (*entry).max(row.observed_at_ms);
    }
    rows.iter()
        .filter(|row| {
            latest.get(&(row.source_id.as_str(), row.pool_id.as_str())) == Some(&row.observed_at_ms)
        })
        .collect()
}

pub(crate) fn active_antigravity_quotas(rows: &[AntigravityQuota]) -> Vec<&AntigravityQuota> {
    let structured = rows
        .iter()
        .filter(|row| matches!(row.window_id.as_str(), "five_hour" | "weekly" | "daily"))
        .map(|row| (row.source_id.as_str(), row.pool_id.as_str()))
        .collect::<HashSet<_>>();
    let max_observed = rows.iter().map(|row| row.observed_at_ms).max().unwrap_or(0);
    let mut active = rows
        .iter()
        .filter(|row| {
            let pool = (row.source_id.as_str(), row.pool_id.as_str());
            if row.window_id == "other" && structured.contains(&pool) {
                return false;
            }
            if max_observed > 0
                && max_observed.saturating_sub(row.observed_at_ms) > ANTIGRAVITY_OBSOLETE_MS
            {
                return false;
            }
            true
        })
        .collect::<Vec<_>>();
    active.sort_by(|left, right| {
        pool_priority(&left.pool_id)
            .cmp(&pool_priority(&right.pool_id))
            .then_with(|| left.pool_id.cmp(&right.pool_id))
            .then_with(|| window_priority(&left.window_id).cmp(&window_priority(&right.window_id)))
    });
    active
}

fn pool_priority(pool_id: &str) -> u8 {
    match pool_id.to_ascii_lowercase().as_str() {
        "claude_gpt" => 1,
        "gemini" => 2,
        "gemini_4_argon" => 3,
        _ => 99,
    }
}

fn window_priority(window_id: &str) -> u8 {
    match window_id {
        "five_hour" => 1,
        "daily" => 2,
        "weekly" => 3,
        "other" => 4,
        _ => 99,
    }
}

pub(crate) fn unified_quotas(
    codex: &[CodexQuota],
    antigravity: &[AntigravityQuota],
    now_ms: i64,
) -> Vec<UnifiedQuota> {
    let mut items = Vec::new();
    for row in latest_codex_quotas(codex) {
        items.push(UnifiedQuota {
            provider: "codex",
            provider_label: "Codex",
            name: if row.pool_id == "default" || row.pool_id.trim().is_empty() {
                "Codex".to_owned()
            } else {
                quota_name(&row.pool_id)
            },
            period: codex_period(row.window_duration_minutes),
            remaining_basis_points: row.remaining_basis_points,
            reset_at_ms: row.reset_at_ms,
            observed_at_ms: row.observed_at_ms,
            stale: quota_stale(row.observed_at_ms, now_ms),
        });
    }
    for row in active_antigravity_quotas(antigravity) {
        items.push(UnifiedQuota {
            provider: "antigravity",
            provider_label: "Antigravity",
            name: quota_name(&row.pool_id),
            period: antigravity_period(&row.window_id),
            remaining_basis_points: row.remaining_basis_points,
            reset_at_ms: row.reset_at_ms,
            observed_at_ms: row.observed_at_ms,
            stale: quota_stale(row.observed_at_ms, now_ms),
        });
    }
    items.sort_by(|left, right| {
        quota_status_priority(left.remaining_basis_points)
            .cmp(&quota_status_priority(right.remaining_basis_points))
            .then_with(|| {
                left.remaining_basis_points
                    .unwrap_or(u16::MAX)
                    .cmp(&right.remaining_basis_points.unwrap_or(u16::MAX))
            })
            .then_with(|| {
                left.reset_at_ms
                    .unwrap_or(i64::MAX)
                    .cmp(&right.reset_at_ms.unwrap_or(i64::MAX))
            })
            .then_with(|| left.name.cmp(&right.name))
            .then_with(|| left.provider.cmp(right.provider))
            .then_with(|| left.period.cmp(&right.period))
    });
    items
}

fn build_quota_card(
    snapshot: &DashboardSnapshot,
    supplemental: &SupplementalData,
    scope: &DeviceScope,
    quotas: &[UnifiedQuota],
    now_ms: i64,
) -> SupportCardView {
    let mut card = base_card("额度与限额监控");
    card.subtitle = "本机 Codex / Antigravity 持久化观察".to_owned();
    card.empty_text = "暂无 Codex 或 Antigravity 在线额度数据".to_owned();
    card.note = "零值表示已耗尽，未知与零分开显示；超过 15 分钟的观察会标记为可能过期。".to_owned();
    if matches!(scope, DeviceScope::Remote(_)) {
        card.empty_text = "额度观察属于本机数据，当前远端范围不展示".to_owned();
        card.rows.clear();
        return card;
    }
    if !snapshot.time_zone_valid {
        card.badge = "时区异常".to_owned();
    }
    let exhausted = quotas
        .iter()
        .filter(|item| item.remaining_basis_points == Some(0))
        .count();
    let warning = quotas
        .iter()
        .filter(|item| {
            item.remaining_basis_points
                .is_some_and(|value| value > 0 && value < 2_000)
        })
        .count();
    card.badge = if exhausted > 0 {
        format!("{exhausted} 已耗尽")
    } else if warning > 0 {
        format!("{warning} 即将用尽")
    } else if !quotas.is_empty() {
        format!("{} 项额度", quotas.len())
    } else {
        String::new()
    };
    card.rows = quotas
        .iter()
        .map(|item| {
            let (mut status, mut status_kind) = quota_status(item.remaining_basis_points);
            if item.stale && item.remaining_basis_points != Some(0) {
                status = "可能过期";
                status_kind = 2;
            } else if item.stale {
                status = "耗尽 · 可能过期";
                status_kind = 3;
            }
            CardRowView {
                label: format!("{} · {}", item.provider_label, item.name),
                detail: format!(
                    "{} · 观测 {}",
                    item.period,
                    format_relative_time(Some(item.observed_at_ms), now_ms)
                ),
                value: format_basis_points(item.remaining_basis_points),
                share: String::new(),
                bar: item
                    .remaining_basis_points
                    .map_or(0.0, |value| f32::from(value) / 10_000.0),
                status: status.to_owned(),
                status_kind,
                ..Default::default()
            }
        })
        .collect();
    if quotas.is_empty() && !supplemental.availability.budgets {
        card.note = "额度快照来自总览读取；当前读取路径不会触发在线额度探测。".to_owned();
    }
    card
}

fn resolve_period_days(snapshot: &DashboardSnapshot, selection: &RangeSelection) -> i64 {
    match selection.preset {
        RangePreset::Today => 1,
        RangePreset::SevenDays => 7,
        RangePreset::ThirtyDays => 30,
        RangePreset::Custom => match (selection.start_date, selection.end_date) {
            (Some(start), Some(end)) if end >= start => (end - start).num_days() + 1,
            _ => 1,
        },
        RangePreset::All => {
            if let (Some(start), Some(end)) = (snapshot.range_start_ms, snapshot.range_end_ms) {
                if end > start {
                    return ((end - start) / DAY_MS).max(1);
                }
            }
            i64::try_from(snapshot.daily.len())
                .unwrap_or(i64::MAX)
                .max(1)
        }
    }
}

fn calculate_roi(
    snapshot: &DashboardSnapshot,
    supplemental: &SupplementalData,
    selection: &RangeSelection,
    totals: &UsageTotals,
) -> RoiSummary {
    let period_days = resolve_period_days(snapshot, selection);
    let active_plans = supplemental
        .subscription_plans
        .iter()
        .filter(|plan| plan.enabled && plan.monthly_price_microusd > 0)
        .cloned()
        .collect::<Vec<_>>();
    let monthly = active_plans.iter().fold(0_i128, |sum, plan| {
        sum.saturating_add(i128::from(plan.monthly_price_microusd.max(0)))
    });
    let prorated = if period_days == 30 {
        monthly
    } else {
        (monthly
            .saturating_mul(i128::from(period_days))
            .saturating_add(15))
            / 30
    };
    let api_cost_microusd = totals.estimated_cost_microusd;
    let roi_multiple = api_cost_microusd
        .filter(|_| prorated > 0)
        .map(|cost| i128::from(cost) as f64 / prorated as f64);
    let net_difference_microusd = api_cost_microusd
        .filter(|_| prorated > 0)
        .map(|cost| i128::from(cost).saturating_sub(prorated));
    let paid_back = roi_multiple.is_some_and(|value| value >= 1.0);
    RoiSummary {
        period_days,
        monthly_subscription_microusd: monthly,
        prorated_subscription_microusd: prorated,
        api_cost_microusd,
        roi_multiple,
        net_difference_microusd,
        paid_back,
        active_plans,
    }
}

fn build_cost_card(
    _snapshot: &DashboardSnapshot,
    supplemental: &SupplementalData,
    totals: &UsageTotals,
    model_rows: &[UsageBreakdown],
    roi: &RoiSummary,
    currency: DisplayCurrency,
) -> SupportCardView {
    let mut card = base_card("费用估算分析");
    card.hero_label = "当前范围预估".to_owned();
    card.hero = totals.estimated_cost_microusd.map_or_else(
        || "暂无报价".to_owned(),
        |cost| format_cost(Some(cost), currency),
    );
    card.subtitle = format!("{} 笔记录", format_number(totals.record_count));
    let priced_total = totals
        .priced_records
        .saturating_add(totals.unpriced_records);
    if priced_total > 0 {
        let coverage = (totals.priced_records as f64 / priced_total as f64 * 100.0).round() as u32;
        card.badge = format!("计价覆盖 {coverage}%");
        card.facts.push(fact(
            "已计价 / 全部",
            format!(
                "{} / {} 笔",
                format_number(totals.priced_records),
                format_number(priced_total)
            ),
        ));
    }
    card.facts.push(fact(
        "缓存读取节省",
        match totals.estimated_cache_savings_microusd {
            Some(value) => format_cost(Some(value), currency),
            None if totals.cache_read_tokens > 0 => "暂无费率".to_owned(),
            None => "—".to_owned(),
        },
    ));
    let rules = enabled_budget_rules(supplemental);
    if let Some(primary) = rules.first() {
        card.facts.push(fact(
            "预算焦点",
            format!(
                "{} · {}% · {} / {}",
                primary.label,
                primary.percent_used.round() as i64,
                format_cost(Some(primary.spent_microusd), currency),
                format_cost(Some(primary.limit_microusd), currency)
            ),
        ));
    }
    if !roi.active_plans.is_empty() {
        card.facts.push(fact(
            "订阅对比",
            match roi.roi_multiple {
                Some(multiple) => format!(
                    "{multiple:.1}x · {}",
                    if roi.paid_back {
                        "已回本"
                    } else {
                        "未回本"
                    }
                ),
                None => "暂无费率".to_owned(),
            },
        ));
    }

    let mut cost_rows = model_rows
        .iter()
        .filter(|row| row.estimated_cost_microusd.is_some_and(|cost| cost > 0))
        .collect::<Vec<_>>();
    cost_rows.sort_by(|left, right| {
        right
            .estimated_cost_microusd
            .unwrap_or(0)
            .cmp(&left.estimated_cost_microusd.unwrap_or(0))
            .then_with(|| left.key.cmp(&right.key))
    });
    let total_cost = totals.estimated_cost_microusd.unwrap_or(0).max(0) as f64;
    let top_cost = cost_rows
        .first()
        .and_then(|row| row.estimated_cost_microusd)
        .unwrap_or(1)
        .max(1);
    card.rows = cost_rows
        .iter()
        .map(|row| {
            let cost = row.estimated_cost_microusd.unwrap_or(0);
            let share = (total_cost > 0.0).then(|| cost as f64 / total_cost);
            ranking_row(
                row.label.clone(),
                format!("{} 笔记录", format_number(row.record_count)),
                format_cost(Some(cost), currency),
                format_ratio(share),
                (cost as f64 / top_cost as f64).clamp(0.0, 1.0) as f32,
            )
        })
        .collect();
    card.empty_text = "暂无可计价的模型消耗记录".to_owned();
    card.note = "零费用来自已计价记录；无报价与真实零费用分开显示。".to_owned();
    card
}

fn build_efficiency_card(totals: &UsageTotals, currency: DisplayCurrency) -> SupportCardView {
    let mut card = base_card("Token 构成与效率");
    let shares = token_shares(totals).unwrap_or(crate::projection::TokenShares {
        cache_read_fraction: None,
        input_fraction: None,
        output_fraction: None,
        cache_fraction: None,
        reasoning_fraction: None,
    });
    card.badge = format!("缓存率 {}", format_ratio(shares.cache_read_fraction));
    card.subtitle = format!("总 Token {}", format_compact_tokens(totals.total_tokens));
    let cache_total = totals
        .cache_read_tokens
        .saturating_add(totals.cache_write_tokens);
    let share_of_total =
        |value: u64| (totals.total_tokens > 0).then(|| value as f64 / totals.total_tokens as f64);
    card.rows = [
        ("输入（未缓存）", totals.input_tokens, shares.input_fraction),
        ("输出", totals.output_tokens, shares.output_fraction),
        (
            "缓存读取",
            totals.cache_read_tokens,
            share_of_total(totals.cache_read_tokens),
        ),
        (
            "缓存写入",
            totals.cache_write_tokens,
            share_of_total(totals.cache_write_tokens),
        ),
        (
            "未分类",
            totals.unclassified_tokens,
            share_of_total(totals.unclassified_tokens),
        ),
    ]
    .into_iter()
    .map(|(label, value, share)| {
        ranking_row(
            label.to_owned(),
            format!("{} Token", format_number(value)),
            format_compact_tokens(value),
            format_ratio(share),
            share.map_or(0.0, |ratio| ratio.clamp(0.0, 1.0) as f32),
        )
    })
    .collect();
    let output_to_input = if totals.input_tokens > 0 {
        format!(
            "{:.2}x",
            totals.output_tokens as f64 / totals.input_tokens as f64
        )
    } else {
        "—".to_owned()
    };
    let average_record = if totals.record_count > 0 {
        format_compact_tokens(totals.total_tokens / totals.record_count)
    } else {
        "—".to_owned()
    };
    card.facts = vec![
        fact(
            "缓存读 / 写",
            format!(
                "{} / {}",
                format_compact_tokens(totals.cache_read_tokens),
                format_compact_tokens(totals.cache_write_tokens)
            ),
        ),
        fact("缓存合计", format_compact_tokens(cache_total)),
        fact("输出 / 输入比", output_to_input),
        fact("推理占输出", format_ratio(shares.reasoning_fraction)),
        fact(
            "推理量（已含于输出）",
            format!(
                "{} · 已知 {} 笔",
                format_compact_tokens(totals.reasoning_tokens),
                format_number(totals.reasoning_known_records)
            ),
        ),
        fact("单笔均耗", average_record),
        fact(
            "缓存节省估算",
            match totals.estimated_cache_savings_microusd {
                Some(value) => format_cost(Some(value), currency),
                None if totals.cache_read_tokens > 0 => "暂无费率".to_owned(),
                None => "—".to_owned(),
            },
        ),
    ];
    card.note =
        "推理量是输出子集，不重复加入总 Token；缓存率分母为未缓存输入、缓存读取与缓存写入之和。"
            .to_owned();
    card.empty_text = "当前范围没有 Token 构成数据".to_owned();
    card
}

fn sync_status(status: &str) -> (&'static str, i32) {
    match status {
        "success" => ("同步正常", 1),
        "idle" => ("已就绪", 1),
        "deferred" => ("延迟重试", 2),
        "blocked" | "auth_required" => ("需要认证", 2),
        "error" => ("同步异常", 3),
        "never" | "" => ("未同步", 0),
        _ => ("状态未知", 0),
    }
}

fn build_devices_card(
    snapshot: &DashboardSnapshot,
    currency: DisplayCurrency,
    now_ms: i64,
) -> SupportCardView {
    let mut card = base_card("多设备与同步");
    let (sync_label, sync_kind) = sync_status(&snapshot.sync_status.last_status);
    card.badge = sync_label.to_owned();
    card.facts = vec![
        fact("同步状态", sync_label),
        fact(
            "待上传",
            format!("{} 笔", format_number(snapshot.sync_status.pending)),
        ),
        fact(
            "延迟 / 阻塞",
            format!(
                "{} / {} 笔",
                format_number(snapshot.sync_status.deferred),
                format_number(snapshot.sync_status.blocked)
            ),
        ),
        fact(
            "最近成功",
            format_relative_time(snapshot.sync_status.last_success_ms, now_ms),
        ),
    ];
    let local_id = snapshot
        .identity
        .as_ref()
        .map(|identity| identity.device_id.as_str());
    let local_name = snapshot
        .identity
        .as_ref()
        .map(|identity| identity.display_name.trim())
        .filter(|name| !name.is_empty())
        .unwrap_or("本机设备");
    let mut rows = vec![(
        local_id.unwrap_or("local").to_owned(),
        local_name.to_owned(),
        true,
        snapshot.local.total_tokens,
        snapshot.local.record_count,
        snapshot.local.estimated_cost_microusd,
    )];
    for device in &snapshot.remote_by_device {
        if local_id == Some(device.owner_device_id.as_str()) {
            continue;
        }
        rows.push((
            device.owner_device_id.clone(),
            format!("远端设备 {}", short_key(&device.owner_device_id)),
            false,
            device.total_tokens,
            device.record_count,
            device.estimated_cost_microusd,
        ));
    }
    let grand_total = rows
        .iter()
        .fold(0_u64, |sum, row| sum.saturating_add(row.3));
    let top = rows.iter().map(|row| row.3).max().unwrap_or(0);
    rows.sort_by(|left, right| right.3.cmp(&left.3).then_with(|| left.0.cmp(&right.0)));
    card.rows = rows
        .into_iter()
        .map(|(id, name, is_local, tokens, records, cost)| {
            let share = (grand_total > 0).then(|| tokens as f64 / grand_total as f64);
            let mut row = ranking_row(
                name,
                format!(
                    "{} · {} 笔记录 · {}",
                    if is_local { "本机" } else { "远端" },
                    format_number(records),
                    format_cost(cost, currency)
                ),
                format_compact_tokens(tokens),
                format_ratio(share),
                relative_bar(tokens, top),
            );
            row.key = if is_local { "local".to_owned() } else { id };
            row
        })
        .collect();
    card.subtitle = format!("{} 台设备 · 全量设备归属", card.rows.len());
    card.empty_text = "暂无设备用量数据".to_owned();
    if sync_kind == 0 {
        card.hero_note = "同步状态尚未建立，未显示为正常".to_owned();
    }
    card.note = "未同步、延迟、阻塞与异常分别显示；设备用量不重复累加未归属或账号汇总。".to_owned();
    card
}

fn consecutive_streak(days: &[tokenscope_local_store::DailyUsage]) -> i32 {
    if days.is_empty() {
        return 0;
    }
    let mut index = days.len() - 1;
    if days[index].total_tokens == 0 {
        if index == 0 {
            return 0;
        }
        index -= 1;
    }
    let mut streak = 0_i32;
    let mut expected = NaiveDate::parse_from_str(&days[index].date, "%Y-%m-%d").ok();
    while days[index].total_tokens > 0 {
        let Some(date) = NaiveDate::parse_from_str(&days[index].date, "%Y-%m-%d").ok() else {
            break;
        };
        if expected.is_some_and(|value| value != date) {
            break;
        }
        streak = streak.saturating_add(1);
        if index == 0 {
            break;
        }
        expected = date.pred_opt();
        index -= 1;
    }
    streak
}

fn round_average(total: u64, count: u64) -> u64 {
    if count == 0 {
        return 0;
    }
    (((u128::from(total) + u128::from(count) / 2) / u128::from(count)).min(u128::from(u64::MAX)))
        as u64
}

fn build_activity_card(
    snapshot: &DashboardSnapshot,
    scope: &DeviceScope,
    now_ms: i64,
) -> SupportCardView {
    let mut card = base_card("日均与峰值统计");
    let mut daily = resolve_scoped_daily(snapshot, scope).unwrap_or_default();
    daily.sort_by(|left, right| left.date.cmp(&right.date));
    let active = daily
        .iter()
        .filter(|day| day.total_tokens > 0)
        .collect::<Vec<_>>();
    let active_days = active.len() as u64;
    let sum_tokens = active
        .iter()
        .fold(0_u64, |sum, day| sum.saturating_add(day.total_tokens));
    let average = round_average(sum_tokens, active_days);
    let mut peak_date = None;
    let mut peak_tokens = 0;
    for day in &active {
        if day.total_tokens > peak_tokens {
            peak_tokens = day.total_tokens;
            peak_date = Some(day.date.as_str());
        }
    }
    let streak = consecutive_streak(&daily);
    card.badge = if streak > 0 {
        format!("连续 {streak} 天")
    } else {
        format!("活跃 {active_days} 天")
    };
    card.subtitle = format!("{} 天范围", daily.len());
    let local_sessions_available = !matches!(scope, DeviceScope::Remote(_));
    let session_count = snapshot.session_usage.total;
    let average_per_session = if local_sessions_available {
        format_compact_tokens(round_average(snapshot.local.total_tokens, session_count))
    } else {
        "—".to_owned()
    };
    card.facts = vec![
        fact("活跃日均", format_compact_tokens(average)),
        fact(
            "单日峰值",
            match peak_date {
                Some(date) if peak_tokens > 0 => format!(
                    "{} ({})",
                    format_compact_tokens(peak_tokens),
                    date.get(5..).unwrap_or(date)
                ),
                _ => "—".to_owned(),
            },
        ),
        fact(
            "本机会话数",
            if local_sessions_available {
                format_number(session_count)
            } else {
                "—".to_owned()
            },
        ),
        fact("本机单会话均耗", average_per_session),
        fact("连续活跃", format!("{streak} 天")),
    ];
    let recent = daily
        .iter()
        .rev()
        .take(14)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>();
    let recent_top = recent.iter().map(|day| day.total_tokens).max().unwrap_or(0);
    card.rows = recent
        .iter()
        .map(|day| {
            let bar = if day.total_tokens == 0 {
                0.04
            } else {
                (day.total_tokens as f64 / recent_top.max(1) as f64).clamp(0.08, 1.0) as f32
            };
            ranking_row(
                day.date.get(5..).unwrap_or(&day.date).to_owned(),
                format!("{} Token", format_number(day.total_tokens)),
                format_compact_tokens(day.total_tokens),
                if day.total_tokens == 0 {
                    "无记录"
                } else {
                    ""
                }
                .to_owned(),
                bar,
            )
        })
        .collect();
    card.note = format!(
        "近 14 日趋势截至 {}；本机统计基准时间 {}",
        recent.last().map_or("—", |day| day.date.as_str()),
        format_relative_time(Some(now_ms), now_ms)
    );
    card.empty_text = "当前范围没有日趋势数据".to_owned();
    card
}

pub(crate) fn format_countdown(reset_at_ms: Option<i64>, now_ms: i64) -> String {
    let Some(reset_at_ms) = reset_at_ms else {
        return "未提供重置时间".to_owned();
    };
    let difference = reset_at_ms.saturating_sub(now_ms);
    if difference <= 0 {
        return "重置时间已过".to_owned();
    }
    if difference >= DAY_MS {
        let days = difference / DAY_MS;
        let hours = (difference % DAY_MS) / 3_600_000;
        return if hours > 0 {
            format!("{days}天 {hours}小时 后重置")
        } else {
            format!("{days}天 后重置")
        };
    }
    let hours = difference / 3_600_000;
    let minutes = (difference % 3_600_000) / 60_000;
    let seconds = (difference % 60_000) / 1_000;
    format!("{hours:02}:{minutes:02}:{seconds:02} 后重置")
}

fn build_resets_card(
    _snapshot: &DashboardSnapshot,
    _supplemental: &SupplementalData,
    scope: &DeviceScope,
    quotas: &[UnifiedQuota],
    now_ms: i64,
) -> SupportCardView {
    let mut card = base_card("额度重置倒计时");
    card.subtitle = "本机额度池 · 按重置时间排序".to_owned();
    card.empty_text = "暂无带重置时间的活跃额度池".to_owned();
    if matches!(scope, DeviceScope::Remote(_)) {
        card.empty_text = "额度观察属于本机数据，当前远端范围不展示".to_owned();
        return card;
    }
    let mut rows = quotas
        .iter()
        .filter(|quota| quota.reset_at_ms.is_some())
        .collect::<Vec<_>>();
    rows.sort_by(|left, right| {
        let left_upcoming = left
            .reset_at_ms
            .is_some_and(|reset| reset > now_ms && !left.stale);
        let right_upcoming = right
            .reset_at_ms
            .is_some_and(|reset| reset > now_ms && !right.stale);
        right_upcoming
            .cmp(&left_upcoming)
            .then_with(|| left.reset_at_ms.cmp(&right.reset_at_ms))
            .then_with(|| left.name.cmp(&right.name))
    });
    card.rows = rows
        .into_iter()
        .map(|item| {
            let reset = item.reset_at_ms.unwrap_or(i64::MAX);
            let expired = reset <= now_ms;
            let (status, status_kind, state_note) = if expired {
                ("已过期", 3, "重置时间已过")
            } else if item.stale {
                ("快照过期", 2, "快照可能过期")
            } else {
                ("", 0, "")
            };
            CardRowView {
                label: format!("{} · {}", item.provider_label, item.name),
                detail: format!(
                    "{} · {}{}",
                    item.period,
                    format_countdown(item.reset_at_ms, now_ms),
                    if state_note.is_empty() {
                        String::new()
                    } else {
                        format!(" · {state_note}")
                    }
                ),
                value: format_basis_points(item.remaining_basis_points),
                share: String::new(),
                bar: 0.0,
                status: status.to_owned(),
                status_kind,
                ..Default::default()
            }
        })
        .collect();
    card.note = "倒计时在视图更新时计算，不为每个额度池创建定时器或触发探测。".to_owned();
    card
}

fn build_budget_card(
    supplemental: &SupplementalData,
    currency: DisplayCurrency,
    now_ms: i64,
) -> SupportCardView {
    let mut card = base_card("预算监控");
    card.subtitle = "日 / 周 / 月预算".to_owned();
    if !supplemental.availability.budgets {
        card.empty_text = "预算数据未接入当前只读源".to_owned();
        return card;
    }
    let Some(status) = supplemental.budget_status.as_ref() else {
        card.empty_text = "暂无预算状态".to_owned();
        return card;
    };
    let rules = enabled_budget_rules(supplemental);
    if rules.is_empty() {
        card.empty_text = "暂未启用预算规则".to_owned();
        return card;
    }
    let exceeded = rules
        .iter()
        .filter(|rule| sorted_tier(rule) == BudgetTier::Exceeded)
        .count();
    let warning = rules
        .iter()
        .filter(|rule| sorted_tier(rule) == BudgetTier::Warning)
        .count();
    card.badge = if exceeded > 0 {
        format!("{exceeded} 项超额")
    } else if warning > 0 {
        format!("{warning} 项预警")
    } else {
        format!("{} 项正常", rules.len())
    };
    card.facts = vec![
        fact("启用规则", format!("{} 项", rules.len())),
        fact("预警", format!("{warning} 项")),
        fact("超额", format!("{exceeded} 项")),
    ];
    card.rows = rules
        .iter()
        .map(|rule| {
            let tier = sorted_tier(rule);
            let percent = if rule.percent_used.is_finite() {
                rule.percent_used.max(0.0)
            } else {
                0.0
            };
            let scope_label = rule
                .tool_id
                .as_deref()
                .map(format_tool_label)
                .unwrap_or("全局");
            let period_label = match rule.period.as_str() {
                "daily" => "每日",
                "weekly" => "每周",
                "monthly" => "每月",
                other => other,
            };
            CardRowView {
                label: rule.label.clone(),
                detail: format!(
                    "{scope_label} · {period_label} · 已用 {} / 上限 {}{}",
                    format_cost(Some(rule.spent_microusd), currency),
                    format_cost(Some(rule.limit_microusd), currency),
                    if rule.unpriced_records > 0 {
                        format!(" · 含 {} 笔未计价", rule.unpriced_records)
                    } else {
                        String::new()
                    }
                ),
                value: format!("{percent:.1}%"),
                share: rule.period_key.clone(),
                bar: (percent / 100.0).clamp(0.0, 1.0) as f32,
                status: tier.label().to_owned(),
                status_kind: tier.status_kind(),
                ..Default::default()
            }
        })
        .collect();
    card.note = format!(
        "预算状态生成于 {}，时区 {}。",
        format_relative_time(Some(status.generated_at_ms), now_ms),
        if status.time_zone.trim().is_empty() {
            "未提供"
        } else {
            status.time_zone.trim()
        }
    );
    card
}

fn roi_status_label(roi: &RoiSummary) -> (&'static str, i32) {
    match roi.roi_multiple {
        Some(_) if roi.paid_back => ("已回本", 1),
        Some(_) => ("未回本", 2),
        None => ("待模型计价", 0),
    }
}

fn build_subscription_roi_card(
    supplemental: &SupplementalData,
    roi: &RoiSummary,
    tool_rows: &[UsageBreakdown],
    currency: DisplayCurrency,
) -> SupportCardView {
    let mut card = base_card("订阅月费 ROI");
    card.subtitle = format!("按 {} 天口径折算", roi.period_days);
    if !supplemental.availability.subscriptions {
        card.empty_text = "订阅数据未接入当前只读源".to_owned();
        return card;
    }
    if supplemental.subscription_plans.is_empty() {
        card.empty_text = "暂未配置订阅计划".to_owned();
        return card;
    }
    if roi.active_plans.is_empty() {
        let has_enabled = supplemental
            .subscription_plans
            .iter()
            .any(|plan| plan.enabled);
        card.empty_text = if has_enabled {
            "启用计划的月费为 0，暂无可计算 ROI 的订阅".to_owned()
        } else {
            "暂未配置启用的订阅计划".to_owned()
        };
        return card;
    }

    let (badge, _) = roi_status_label(roi);
    card.badge = badge.to_owned();
    card.hero_label = if roi.period_days == 30 {
        "30 天回本倍率".to_owned()
    } else {
        format!("{} 天折算倍率", roi.period_days)
    };
    card.hero = roi
        .roi_multiple
        .map_or_else(|| "暂无费率".to_owned(), |value| format!("{value:.2}x"));
    card.hero_note = match (roi.api_cost_microusd, roi.net_difference_microusd) {
        (_, Some(difference)) if roi.paid_back => {
            format!("已超值 +{}", format_cost_i128(difference, currency))
        }
        (_, Some(difference)) if !roi.paid_back => {
            format!("距回本差 {}", format_cost_i128(-difference, currency))
        }
        _ => "待模型计价".to_owned(),
    };
    card.facts = vec![
        fact(
            "API 等效成本",
            roi.api_cost_microusd.map_or_else(
                || "暂无报价".to_owned(),
                |cost| format_cost(Some(cost), currency),
            ),
        ),
        fact(
            if roi.period_days == 30 {
                "订阅月费"
            } else {
                "周期折算订阅"
            },
            format_cost_i128(roi.prorated_subscription_microusd, currency),
        ),
        fact(
            "启用计划月费合计",
            format_cost_i128(roi.monthly_subscription_microusd, currency),
        ),
    ];

    let mut groups = BTreeMap::<Option<String>, Vec<&SubscriptionPlan>>::new();
    for plan in &roi.active_plans {
        groups.entry(plan.tool_id.clone()).or_default().push(plan);
    }
    card.rows = groups
        .into_iter()
        .map(|(tool_id, plans)| {
            let monthly = plans.iter().fold(0_i128, |sum, plan| {
                sum.saturating_add(i128::from(plan.monthly_price_microusd))
            });
            let prorated = if roi.period_days == 30 {
                monthly
            } else {
                (monthly
                    .saturating_mul(i128::from(roi.period_days))
                    .saturating_add(15))
                    / 30
            };
            let cost = match tool_id.as_deref() {
                None => roi.api_cost_microusd,
                Some(id) => tool_rows
                    .iter()
                    .find(|row| row.key == id)
                    .and_then(|row| row.estimated_cost_microusd),
            };
            let multiple = cost
                .filter(|_| prorated > 0)
                .map(|cost| i128::from(cost) as f64 / prorated as f64);
            let paid = multiple.is_some_and(|value| value >= 1.0);
            let names = plans
                .iter()
                .map(|plan| plan.plan_name.as_str())
                .collect::<Vec<_>>()
                .join(" / ");
            CardRowView {
                label: format!(
                    "{} · {names}",
                    tool_id
                        .as_deref()
                        .map(format_tool_label)
                        .unwrap_or("通用订阅")
                ),
                detail: format!(
                    "月费 {} · 折算 {}",
                    format_cost_i128(monthly, currency),
                    format_cost_i128(prorated, currency)
                ),
                value: multiple.map_or_else(|| "—".to_owned(), |value| format!("{value:.2}x")),
                share: String::new(),
                bar: multiple.map_or(0.0, |value| value.clamp(0.0, 1.0) as f32),
                status: match multiple {
                    Some(_) if paid => "已回本",
                    Some(_) => "未回本",
                    None => "暂无费率",
                }
                .to_owned(),
                status_kind: match multiple {
                    Some(_) if paid => 1,
                    Some(_) => 2,
                    None => 0,
                },
                ..Default::default()
            }
        })
        .collect();
    card.note = if roi.period_days == 30 {
        "按 30 天整月口径：当前范围 API 等效成本对比订阅月费。".to_owned()
    } else {
        format!(
            "按 {} 天实际口径：当前范围 API 成本对比 {}/30 折算订阅成本。",
            roi.period_days, roi.period_days
        )
    };
    card.empty_text = "暂无可计算的订阅 ROI".to_owned();
    card
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{
        BudgetStatusSnapshot, DemoSource, OverviewSource, RangePreset, SubscriptionPlan,
    };
    use crate::format::DisplayCurrency;
    use crate::projection::DeviceScope;
    use tokenscope_local_store::{CodexQuota, DailyUsage};

    fn fixed_bundle(selection: RangeSelection) -> crate::data::OverviewBundle {
        let today = NaiveDate::from_ymd_opt(2026, 6, 18).unwrap();
        let now_ms = today
            .and_hms_opt(12, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis();
        DemoSource::with_clock(today, now_ms)
            .load(&selection)
            .unwrap()
    }

    fn build(
        bundle: &crate::data::OverviewBundle,
        selection: &RangeSelection,
        scope: &DeviceScope,
    ) -> OptionalCardsView {
        let totals = crate::projection::resolve_scoped_totals(&bundle.snapshot, scope).unwrap();
        build_optional_cards(
            &bundle.snapshot,
            &bundle.supplemental,
            selection,
            scope,
            &totals,
            DisplayCurrency::USD,
            bundle.snapshot.generated_at_ms,
        )
        .unwrap()
    }

    #[test]
    fn integrity_distinguishes_all_precision_buckets_and_untimed_records() {
        let selection = RangeSelection::preset(RangePreset::All);
        let bundle = fixed_bundle(selection.clone());
        let cards = build(&bundle, &selection, &DeviceScope::All);
        assert_eq!(cards.integrity.facts.len(), 4);
        assert!(cards.integrity.facts[0].label.contains("精确"));
        assert!(cards.integrity.facts[1].label.contains("聚合"));
        assert!(cards.integrity.facts[2].label.contains("估算"));
        assert!(cards.integrity.facts[3].label.contains("未知"));
        assert!(cards.integrity.badge.contains("时间校验"));
        assert!(cards.integrity.note.contains("时间") || cards.integrity.note.contains("完整"));
    }

    #[test]
    fn overview_groups_named_workspaces_without_changing_the_raw_breakdown() {
        let selection = RangeSelection::preset(RangePreset::All);
        let mut bundle = fixed_bundle(selection.clone());
        bundle.snapshot.by_project = vec![
            UsageBreakdown {
                key: "project-a".to_owned(),
                label: "同名项目".to_owned(),
                total_tokens: 60,
                ..Default::default()
            },
            UsageBreakdown {
                key: "project-b".to_owned(),
                label: "同名项目".to_owned(),
                total_tokens: 40,
                ..Default::default()
            },
        ];
        bundle.snapshot.remote_by_project.clear();
        let totals = UsageTotals {
            total_tokens: 100,
            ..Default::default()
        };
        let cards = build_optional_cards(
            &bundle.snapshot,
            &bundle.supplemental,
            &selection,
            &DeviceScope::Local,
            &totals,
            DisplayCurrency::USD,
            bundle.snapshot.generated_at_ms,
        )
        .unwrap();
        assert_eq!(cards.projects.rows.len(), 1);
        assert_eq!(cards.projects.rows[0].share, "100.0%");
        assert_eq!(cards.projects.rows[0].tokens_full, "100");
        assert_eq!(bundle.snapshot.by_project.len(), 2);
        assert_eq!(bundle.snapshot.by_project[0].total_tokens, 60);
        let raw = build_project_ranking(&bundle.snapshot.by_project);
        assert_eq!(raw.rows.len(), 2);
        assert_eq!(raw.rows[0].share, "60.0%");
    }

    #[test]
    fn zero_denominators_never_imply_known_efficiency() {
        let empty_totals = UsageTotals::default();
        let efficiency = build_efficiency_card(&empty_totals, DisplayCurrency::USD);
        assert!(efficiency.rows.iter().all(|row| row.share == "—"));
        assert_eq!(efficiency.badge, "缓存率 —");
        assert!(efficiency
            .facts
            .iter()
            .any(|item| item.value.starts_with("—")));
    }

    #[test]
    fn quota_card_separates_zero_unknown_and_marks_stale_observation() {
        let selection = RangeSelection::preset(RangePreset::All);
        let bundle = fixed_bundle(selection.clone());
        let cards = build(&bundle, &selection, &DeviceScope::Local);
        assert!(cards
            .quotas
            .rows
            .iter()
            .any(|row| row.value == "0.0%" && row.status.contains("耗尽")));
        assert!(cards.quotas.rows.iter().any(|row| row.value == "未知"));
        assert!(cards
            .quotas
            .rows
            .iter()
            .any(|row| row.status.contains("过期")));
        assert!(cards.quotas.badge.contains("耗尽"));
    }

    #[test]
    fn cost_card_keeps_real_zero_separate_from_missing_price() {
        let selection = RangeSelection::preset(RangePreset::All);
        let bundle = fixed_bundle(selection.clone());
        let zero = UsageTotals {
            record_count: 1,
            priced_records: 1,
            estimated_cost_microusd: Some(0),
            ..Default::default()
        };
        let roi = RoiSummary {
            period_days: 1,
            monthly_subscription_microusd: 0,
            prorated_subscription_microusd: 0,
            api_cost_microusd: Some(0),
            roi_multiple: None,
            net_difference_microusd: None,
            paid_back: false,
            active_plans: vec![],
        };
        let zero_card = build_cost_card(
            &bundle.snapshot,
            &bundle.supplemental,
            &zero,
            &[],
            &roi,
            DisplayCurrency::USD,
        );
        assert_eq!(zero_card.hero, "$0.00");
        let missing = UsageTotals {
            record_count: 1,
            unpriced_records: 1,
            estimated_cost_microusd: None,
            ..Default::default()
        };
        let missing_card = build_cost_card(
            &bundle.snapshot,
            &bundle.supplemental,
            &missing,
            &[],
            &roi,
            DisplayCurrency::USD,
        );
        assert_eq!(missing_card.hero, "暂无报价");
        assert!(missing_card.badge.contains("0%"));
    }

    #[test]
    fn efficiency_does_not_double_count_reasoning() {
        let totals = UsageTotals {
            total_tokens: 1_250,
            input_tokens: 100,
            cache_read_tokens: 800,
            cache_write_tokens: 100,
            output_tokens: 200,
            unclassified_tokens: 50,
            reasoning_tokens: 40,
            record_count: 1,
            ..Default::default()
        };
        let card = build_efficiency_card(&totals, DisplayCurrency::USD);
        assert_eq!(card.badge, "缓存率 80.0%");
        assert_eq!(
            card.rows
                .iter()
                .map(|row| row.value.as_str())
                .collect::<Vec<_>>()
                .len(),
            5
        );
        assert!(card
            .facts
            .iter()
            .any(|fact| fact.label == "推理量（已含于输出）"));
        assert_eq!(
            card.facts
                .iter()
                .find(|fact| fact.label == "输出 / 输入比")
                .unwrap()
                .value,
            "2.00x"
        );
    }

    #[test]
    fn budget_card_covers_unavailable_disabled_warning_and_exceeded() {
        let mut supplemental = SupplementalData::default();
        let unavailable = build_budget_card(&supplemental, DisplayCurrency::USD, 1);
        assert!(unavailable.empty_text.contains("未接入"));

        supplemental.availability.budgets = true;
        supplemental.budget_status = Some(BudgetStatusSnapshot {
            generated_at_ms: 1,
            time_zone: "Asia/Shanghai".to_owned(),
            rules: vec![],
        });
        let disabled = build_budget_card(&supplemental, DisplayCurrency::USD, 1);
        assert!(disabled.empty_text.contains("暂未启用"));

        supplemental.budget_status.as_mut().unwrap().rules = vec![
            BudgetRuleStatus {
                rule_id: "warn".to_owned(),
                label: "周预算".to_owned(),
                tool_id: None,
                period: "weekly".to_owned(),
                period_key: "W".to_owned(),
                period_start_date: None,
                period_end_date: None,
                limit_microusd: 100,
                spent_microusd: 85,
                priced_records: 1,
                unpriced_records: 0,
                percent_used: 85.0,
                alert_level: "warning".to_owned(),
                enabled: true,
            },
            BudgetRuleStatus {
                rule_id: "over".to_owned(),
                label: "月预算".to_owned(),
                tool_id: None,
                period: "monthly".to_owned(),
                period_key: "M".to_owned(),
                period_start_date: None,
                period_end_date: None,
                limit_microusd: 100,
                spent_microusd: 120,
                priced_records: 1,
                unpriced_records: 0,
                percent_used: 120.0,
                alert_level: "exceeded".to_owned(),
                enabled: true,
            },
        ];
        let card = build_budget_card(&supplemental, DisplayCurrency::USD, 1);
        assert_eq!(card.rows[0].status, "超额");
        assert_eq!(card.rows[1].status, "预警");
        assert_eq!(card.badge, "1 项超额");
    }

    #[test]
    fn subscription_roi_distinguishes_empty_zero_price_and_proration() {
        let selection = RangeSelection::preset(RangePreset::SevenDays);
        let bundle = fixed_bundle(selection.clone());
        let mut supplemental = SupplementalData::default();
        let unavailable = build_subscription_roi_card(
            &supplemental,
            &calculate_roi(
                &bundle.snapshot,
                &supplemental,
                &selection,
                &bundle.snapshot.local,
            ),
            &[],
            DisplayCurrency::USD,
        );
        assert!(unavailable.empty_text.contains("未接入"));

        supplemental.availability.subscriptions = true;
        supplemental.subscription_plans = vec![SubscriptionPlan {
            id: "zero".to_owned(),
            tool_id: None,
            plan_name: "Free".to_owned(),
            monthly_price_microusd: 0,
            billing_day: None,
            enabled: true,
        }];
        let roi = calculate_roi(
            &bundle.snapshot,
            &supplemental,
            &selection,
            &bundle.snapshot.local,
        );
        let zero = build_subscription_roi_card(&supplemental, &roi, &[], DisplayCurrency::USD);
        assert!(zero.empty_text.contains("月费为 0"));

        supplemental.subscription_plans.push(SubscriptionPlan {
            id: "paid".to_owned(),
            tool_id: Some("codex".to_owned()),
            plan_name: "Plus".to_owned(),
            monthly_price_microusd: 30_000_000,
            billing_day: Some(1),
            enabled: true,
        });
        let roi = calculate_roi(
            &bundle.snapshot,
            &supplemental,
            &selection,
            &bundle.snapshot.local,
        );
        assert_eq!(roi.period_days, 7);
        assert_eq!(roi.monthly_subscription_microusd, 30_000_000);
        assert_eq!(roi.prorated_subscription_microusd, 7_000_000);
        let card = build_subscription_roi_card(
            &supplemental,
            &roi,
            &bundle.snapshot.by_tool,
            DisplayCurrency::USD,
        );
        assert_eq!(card.hero_label, "7 天折算倍率");
        assert!(!card.rows.is_empty());
    }

    #[test]
    fn reset_rows_put_upcoming_first_and_mark_expired() {
        let now = 1_000_000;
        let quotas = vec![
            UnifiedQuota {
                provider: "codex",
                provider_label: "Codex",
                name: "Expired".to_owned(),
                period: "每日".to_owned(),
                remaining_basis_points: Some(5_000),
                reset_at_ms: Some(now - 1),
                observed_at_ms: now - 10,
                stale: false,
            },
            UnifiedQuota {
                provider: "codex",
                provider_label: "Codex",
                name: "Later".to_owned(),
                period: "每日".to_owned(),
                remaining_basis_points: Some(5_000),
                reset_at_ms: Some(now + 200_000),
                observed_at_ms: now - 10,
                stale: false,
            },
            UnifiedQuota {
                provider: "antigravity",
                provider_label: "Antigravity",
                name: "Next".to_owned(),
                period: "每日".to_owned(),
                remaining_basis_points: Some(8_000),
                reset_at_ms: Some(now + 100_000),
                observed_at_ms: now - 10,
                stale: false,
            },
        ];
        let selection = RangeSelection::preset(RangePreset::All);
        let bundle = fixed_bundle(selection);
        let card = build_resets_card(
            &bundle.snapshot,
            &bundle.supplemental,
            &DeviceScope::Local,
            &quotas,
            now,
        );
        assert!(card.rows[0].label.contains("Next"));
        assert!(card.rows[1].label.contains("Later"));
        assert_eq!(card.rows[2].status, "已过期");
        assert!(card.rows[2].detail.contains("重置时间已过"));
    }

    #[test]
    fn activity_streak_crosses_month_and_stops_at_gap() {
        let days = vec![
            DailyUsage {
                total_tokens: 1,
                ..crate::projection::empty_daily("2026-02-27")
            },
            DailyUsage {
                total_tokens: 1,
                ..crate::projection::empty_daily("2026-02-28")
            },
            DailyUsage {
                total_tokens: 1,
                ..crate::projection::empty_daily("2026-03-01")
            },
        ];
        assert_eq!(consecutive_streak(&days), 3);
        let gapped = vec![
            DailyUsage {
                total_tokens: 1,
                ..crate::projection::empty_daily("2026-02-27")
            },
            DailyUsage {
                total_tokens: 1,
                ..crate::projection::empty_daily("2026-03-01")
            },
        ];
        assert_eq!(consecutive_streak(&gapped), 1);
    }

    #[test]
    fn activity_uses_scoped_daily_and_local_session_semantics() {
        let selection = RangeSelection::preset(RangePreset::All);
        let bundle = fixed_bundle(selection.clone());
        let all = build(&bundle, &selection, &DeviceScope::All).activity;
        let local = build(&bundle, &selection, &DeviceScope::Local).activity;
        let remote = build(&bundle, &selection, &DeviceScope::Remote("device-a".into())).activity;
        assert_eq!(all.badge, local.badge);
        assert!(all.rows.len() <= 14);
        assert!(
            remote
                .facts
                .iter()
                .find(|fact| fact.label == "本机会话数")
                .unwrap()
                .value
                == "—"
        );
    }

    #[test]
    fn device_card_never_reports_never_as_healthy() {
        let selection = RangeSelection::preset(RangePreset::All);
        let mut bundle = fixed_bundle(selection.clone());
        bundle.snapshot.sync_status.last_status = "never".to_owned();
        bundle.snapshot.sync_status.pending = 0;
        let card = build_devices_card(
            &bundle.snapshot,
            DisplayCurrency::USD,
            bundle.snapshot.generated_at_ms,
        );
        assert_eq!(card.badge, "未同步");
        assert!(card.hero_note.contains("未显示为正常"));
    }

    #[test]
    fn quota_filtering_keeps_latest_and_visible_stale_status() {
        let now = 10_000_000;
        let codex = vec![
            CodexQuota {
                source_id: "s".to_owned(),
                pool_id: "default".to_owned(),
                window_duration_minutes: 300,
                remaining_basis_points: Some(5_000),
                reset_at_ms: Some(now + 10),
                observed_at_ms: now - 1_000,
            },
            CodexQuota {
                source_id: "s".to_owned(),
                pool_id: "default".to_owned(),
                window_duration_minutes: 300,
                remaining_basis_points: Some(4_000),
                reset_at_ms: Some(now + 20),
                observed_at_ms: now - 500,
            },
        ];
        let quotas = unified_quotas(&codex, &[], now + 20 * 60_000);
        assert_eq!(quotas.len(), 1);
        assert_eq!(quotas[0].remaining_basis_points, Some(4_000));
        assert!(quotas[0].stale);
    }

    #[test]
    fn countdown_handles_hours_days_and_expired() {
        let now = 1_000_000;
        assert_eq!(
            format_countdown(Some(now + 3_661_000), now),
            "01:01:01 后重置"
        );
        assert_eq!(
            format_countdown(Some(now + DAY_MS + 3_600_000), now),
            "1天 1小时 后重置"
        );
        assert_eq!(format_countdown(Some(now), now), "重置时间已过");
        assert_eq!(format_countdown(None, now), "未提供重置时间");
    }

    #[test]
    fn remote_scope_explicitly_hides_local_quota_and_reset_data() {
        let selection = RangeSelection::preset(RangePreset::All);
        let bundle = fixed_bundle(selection.clone());
        let cards = build(&bundle, &selection, &DeviceScope::Remote("device-a".into()));
        assert!(cards.quotas.rows.is_empty());
        assert!(cards.quotas.empty_text.contains("本机"));
        assert!(cards.resets.rows.is_empty());
        assert!(cards.resets.empty_text.contains("本机"));
    }

    #[test]
    fn read_only_default_supplemental_produces_explicit_gap_states() {
        let selection = RangeSelection::preset(RangePreset::Today);
        let bundle = fixed_bundle(selection.clone());
        let supplemental = SupplementalData::default();
        let totals = bundle.snapshot.local.clone();
        let cards = build_optional_cards(
            &bundle.snapshot,
            &supplemental,
            &selection,
            &DeviceScope::Local,
            &totals,
            DisplayCurrency::USD,
            bundle.snapshot.generated_at_ms,
        )
        .unwrap();
        assert!(cards.budget.empty_text.contains("未接入"));
        assert!(cards.subscription_roi.empty_text.contains("未接入"));
    }
}
