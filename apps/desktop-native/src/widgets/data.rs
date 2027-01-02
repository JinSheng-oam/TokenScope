use super::{WidgetCurrencyConfig, WidgetHost, WidgetsConfig};
use crate::{
    data::{DataMode, RangePreset, RangeSelection},
    finance, preferences,
    session_activity::{self, OutputSpeed, SessionActivity},
};
use std::{collections::HashSet, path::PathBuf};
use tokenscope_local_store::{AntigravityQuota, CodexQuota, LocalStore, UsageBreakdown};

#[derive(Clone, Debug, Default)]
pub(crate) struct QuotaItem {
    pub(crate) label: String,
    pub(crate) window: String,
    pub(crate) remaining_percent: Option<f32>,
    pub(crate) reset_at_ms: Option<i64>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct BudgetSummary {
    pub(crate) label: String,
    pub(crate) percent_used: f64,
    pub(crate) spent_microusd: i64,
    pub(crate) limit_microusd: i64,
    pub(crate) alert_level: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct SpeedSummary {
    pub(crate) tool_label: String,
    pub(crate) model_label: String,
    pub(crate) kind_label: String,
    pub(crate) tok_per_sec: f64,
    pub(crate) is_live: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ToolShare {
    pub(crate) label: String,
    pub(crate) tokens: u64,
    pub(crate) ratio: f32,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct WidgetTelemetrySnapshot {
    pub(crate) today_tokens: u64,
    pub(crate) today_cost_microusd: Option<i64>,
    pub(crate) today_cache_savings_microusd: Option<i64>,
    pub(crate) today_cache_hit_rate: Option<f64>,
    pub(crate) today_records: u64,
    pub(crate) budget: Option<BudgetSummary>,
    pub(crate) codex_quotas: Vec<QuotaItem>,
    pub(crate) antigravity_quotas: Vec<QuotaItem>,
    pub(crate) daily_7d: Vec<u64>,
    pub(crate) top_tools: Vec<ToolShare>,
    pub(crate) active_sessions: usize,
    pub(crate) featured_speed: Option<SpeedSummary>,
    pub(crate) currency: WidgetCurrencyConfig,
    pub(crate) updated_at_ms: i64,
    pub(crate) has_db: bool,
}

impl WidgetTelemetrySnapshot {
    pub(crate) fn lowest_quota_with_source(&self) -> Option<(&'static str, &QuotaItem)> {
        self.codex_quotas
            .iter()
            .map(|q| ("Codex", q))
            .chain(self.antigravity_quotas.iter().map(|q| ("AG", q)))
            .filter(|(_, q)| q.remaining_percent.is_some())
            .min_by(|(_, a), (_, b)| {
                a.remaining_percent
                    .unwrap_or(100.0)
                    .partial_cmp(&b.remaining_percent.unwrap_or(100.0))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    }
}

pub(crate) fn compact_tokens(value: u64) -> String {
    if value >= 1_000_000_000 {
        format!("{:.2}B", value as f64 / 1_000_000_000.0)
    } else if value >= 1_000_000 {
        let m = value as f64 / 1_000_000.0;
        if m >= 100.0 {
            format!("{m:.0}M")
        } else {
            format!("{m:.1}M")
        }
    } else if value >= 1_000 {
        let k = value as f64 / 1_000.0;
        if k >= 100.0 {
            format!("{k:.0}K")
        } else {
            format!("{k:.1}K")
        }
    } else {
        value.to_string()
    }
}

pub(crate) fn format_money(microusd: i64, currency: &WidgetCurrencyConfig) -> String {
    let usd = microusd as f64 / 1_000_000.0;
    let is_cny = currency.code.eq_ignore_ascii_case("CNY");
    let multiplier = if is_cny { currency.exchange_rate } else { 1.0 };
    let value = usd * multiplier;
    let symbol = if is_cny { "¥" } else { "$" };
    let places = usize::from(currency.decimal_places.min(6));
    if value.abs() > 0.0 && value.abs() < 0.01 && places <= 2 {
        format!("{symbol}<0.01")
    } else {
        format!("{symbol}{value:.places$}")
    }
}

pub(crate) fn format_rate(tok_per_sec: f64) -> String {
    if tok_per_sec < 1.0 {
        "<1".into()
    } else if tok_per_sec < 100.0 {
        format!("{tok_per_sec:.1}")
    } else {
        compact_tokens(tok_per_sec.round() as u64)
    }
}

pub(crate) fn format_countdown_short(reset_at_ms: Option<i64>, now_ms: i64) -> String {
    let Some(reset) = reset_at_ms else {
        return String::new();
    };
    let diff = reset - now_ms;
    if diff <= 0 {
        return "即将重置".into();
    }
    let total_mins = diff / 60_000;
    let hours = total_mins / 60;
    let mins = total_mins % 60;
    if hours >= 24 {
        let days = hours / 24;
        let rem_h = hours % 24;
        if rem_h > 0 {
            format!("{days}天{rem_h}h")
        } else {
            format!("{days}天")
        }
    } else if hours > 0 {
        format!("{hours}h{mins:02}m")
    } else {
        format!("{mins}m")
    }
}

pub(crate) fn compute_cache_hit_rate(
    input_tokens: u64,
    cache_read_tokens: u64,
    cache_write_tokens: u64,
) -> Option<f64> {
    let denom = input_tokens
        .saturating_add(cache_read_tokens)
        .saturating_add(cache_write_tokens);
    if denom == 0 {
        return None;
    }
    Some((cache_read_tokens as f64 / denom as f64 * 100.0).clamp(0.0, 100.0))
}

fn tool_display_name(tool_id: &str) -> String {
    match tool_id {
        "codex" => "Codex".into(),
        "claude" | "claude-code" => "Claude".into(),
        "antigravity" => "AG".into(),
        "deepseek-harness" => "DSH".into(),
        "pi" => "Pi".into(),
        other => other.to_string(),
    }
}

fn pool_display_name(pool_id: &str) -> String {
    match pool_id.to_ascii_lowercase().trim() {
        "claude_gpt" => "Claude/GPT".into(),
        "gemini_4_argon" => "Gemini Argon".into(),
        "gemini" => "Gemini".into(),
        "codex" => "Codex".into(),
        other => other.replace('_', " "),
    }
}

fn codex_window_short(minutes: u32) -> String {
    if minutes == 300 {
        "5h".into()
    } else if minutes == 10_080 {
        "周".into()
    } else if minutes == 1_440 {
        "日".into()
    } else if minutes.is_multiple_of(1_440) {
        format!("{}天", minutes / 1_440)
    } else if minutes.is_multiple_of(60) {
        format!("{}h", minutes / 60)
    } else {
        format!("{minutes}m")
    }
}

fn antigravity_window_short(window_id: &str) -> String {
    match window_id {
        "five_hour" => "5h".into(),
        "weekly" => "周".into(),
        "daily" => "日".into(),
        _ => "其他".into(),
    }
}

fn antigravity_window_order(window_id: &str) -> u8 {
    match window_id {
        "five_hour" => 1,
        "daily" => 2,
        "weekly" => 3,
        _ => 4,
    }
}

fn antigravity_pool_order(pool_id: &str) -> u8 {
    match pool_id.to_ascii_lowercase().as_str() {
        "claude_gpt" => 1,
        "gemini" => 2,
        "gemini_4_argon" => 3,
        _ => 99,
    }
}

pub(crate) fn map_codex_quotas(rows: &[CodexQuota]) -> Vec<QuotaItem> {
    let mut items: Vec<_> = rows
        .iter()
        .map(|row| QuotaItem {
            label: "Codex".into(),
            window: codex_window_short(row.window_duration_minutes),
            remaining_percent: row.remaining_basis_points.map(|bp| bp as f32 / 100.0),
            reset_at_ms: row.reset_at_ms,
        })
        .collect();
    items.sort_by_key(|item| match item.window.as_str() {
        "5h" => 1,
        "日" => 2,
        "周" => 3,
        _ => 4,
    });
    items.truncate(2);
    items
}

pub(crate) fn map_active_antigravity_quotas(rows: &[AntigravityQuota]) -> Vec<QuotaItem> {
    if rows.is_empty() {
        return Vec::new();
    }
    let max_observed = rows.iter().map(|q| q.observed_at_ms).max().unwrap_or(0);
    let mut structured = HashSet::new();
    for q in rows {
        if matches!(q.window_id.as_str(), "five_hour" | "weekly" | "daily") {
            structured.insert((q.source_id.as_str(), q.pool_id.as_str()));
        }
    }
    let mut filtered: Vec<&AntigravityQuota> = rows
        .iter()
        .filter(|q| {
            if q.window_id == "other"
                && structured.contains(&(q.source_id.as_str(), q.pool_id.as_str()))
            {
                return false;
            }
            if max_observed > 0 && max_observed - q.observed_at_ms > 30 * 60_000 {
                return false;
            }
            true
        })
        .collect();
    filtered.sort_by(|a, b| {
        antigravity_pool_order(&a.pool_id)
            .cmp(&antigravity_pool_order(&b.pool_id))
            .then_with(|| a.pool_id.cmp(&b.pool_id))
            .then_with(|| {
                antigravity_window_order(&a.window_id).cmp(&antigravity_window_order(&b.window_id))
            })
    });
    filtered
        .into_iter()
        .take(4)
        .map(|row| QuotaItem {
            label: pool_display_name(&row.pool_id),
            window: antigravity_window_short(&row.window_id),
            remaining_percent: row.remaining_basis_points.map(|bp| bp as f32 / 100.0),
            reset_at_ms: row.reset_at_ms,
        })
        .collect()
}

fn has_separate_ttft(speed: &OutputSpeed) -> bool {
    speed.ttft_ms.is_some_and(|t| t > 0)
        && speed.kind != "live_turn_est"
        && speed.kind != "request_est"
}

fn speed_kind_label(kind: &str, include_ttft: bool) -> &'static str {
    match kind {
        "live_turn_est" => "实时",
        "ag_decode" | "claude_decode" | "dsh_decode" => {
            if include_ttft {
                "端到端"
            } else {
                "输出"
            }
        }
        "turn_est" => {
            if include_ttft {
                "端到端"
            } else {
                "回合"
            }
        }
        "request_est" => "请求",
        _ => {
            if include_ttft {
                "端到端"
            } else {
                "解码"
            }
        }
    }
}

fn valid_speed(speed: &OutputSpeed, now_ms: i64, include_ttft: bool) -> Option<(f64, bool)> {
    if speed.generation_ms == 0 || speed.output_tokens == 0 {
        return None;
    }
    if speed.kind == "live_turn_est" && now_ms - speed.completed_at_ms > 20 * 60_000 {
        return None;
    }
    let used_ttft = include_ttft && has_separate_ttft(speed);
    let denom_ms = if used_ttft {
        speed
            .generation_ms
            .saturating_add(speed.ttft_ms.unwrap_or(0))
    } else {
        speed.generation_ms
    };
    if denom_ms == 0 {
        return None;
    }
    Some((
        (speed.output_tokens as f64 * 1000.0) / denom_ms as f64,
        used_ttft,
    ))
}

pub(crate) fn summarize_activity(
    activities: &[SessionActivity],
    now_ms: i64,
    include_ttft: bool,
) -> (usize, Option<SpeedSummary>) {
    let active_sessions = activities
        .iter()
        .filter(|a| a.state == "generating")
        .count();
    let best = activities
        .iter()
        .filter_map(|item| {
            let speed = item.output_speed.as_ref()?;
            let (tok_per_sec, used_ttft) = valid_speed(speed, now_ms, include_ttft)?;
            let is_live = speed.kind == "live_turn_est";
            let is_active = item.state == "generating";
            let rank = (is_live, is_active, speed.completed_at_ms);
            Some((rank, item, speed, tok_per_sec, used_ttft, is_live))
        })
        .max_by_key(|(rank, ..)| *rank)
        .map(
            |(_, item, speed, tok_per_sec, used_ttft, is_live)| SpeedSummary {
                tool_label: tool_display_name(item.tool_id),
                model_label: item
                    .model_id
                    .as_deref()
                    .unwrap_or("")
                    .chars()
                    .take(18)
                    .collect(),
                kind_label: speed_kind_label(speed.kind, used_ttft).into(),
                tok_per_sec,
                is_live,
            },
        );
    (active_sessions, best)
}

fn map_top_tools(rows: &[UsageBreakdown], total: u64) -> Vec<ToolShare> {
    let mut sorted: Vec<_> = rows.iter().filter(|r| r.total_tokens > 0).collect();
    sorted.sort_by(|a, b| b.total_tokens.cmp(&a.total_tokens));
    let denom = total.max(1) as f32;
    sorted
        .into_iter()
        .take(4)
        .map(|r| ToolShare {
            label: tool_display_name(&r.key),
            tokens: r.total_tokens,
            ratio: (r.total_tokens as f32 / denom).clamp(0.0, 1.0),
        })
        .collect()
}

#[derive(Default)]
pub(crate) struct WidgetStoreCache {
    cached: Option<(PathBuf, LocalStore)>,
}

impl WidgetStoreCache {
    fn with_store<R>(&mut self, host: &WidgetHost, f: impl FnOnce(&LocalStore) -> R) -> Option<R> {
        let db_path = match &host.data_mode {
            DataMode::Live(path) | DataMode::ReadOnly(path) => path.clone(),
            DataMode::Demo => return None,
        };
        let need_open = self
            .cached
            .as_ref()
            .is_none_or(|(cached_path, _)| cached_path != &db_path);
        if need_open {
            let store = LocalStore::open_readonly(&db_path).ok()?;
            self.cached = Some((db_path, store));
        }
        let (_, store) = self.cached.as_ref()?;
        Some(f(store))
    }

    fn invalidate(&mut self) {
        self.cached = None;
    }
}

pub(crate) fn read_db_revisions(
    host: &WidgetHost,
    cache: &mut WidgetStoreCache,
) -> Option<(u64, u64)> {
    let result = cache.with_store(host, |store| store.dashboard_revisions().ok())?;
    if result.is_none() {
        cache.invalidate();
    }
    result
}

fn load_budget_summary(
    host: &WidgetHost,
    prefs: &preferences::Preferences,
) -> Option<BudgetSummary> {
    let source = finance::source(&host.data_mode, prefs);
    let extra = source.load_supplemental(&RangeSelection::today()).ok()?;
    let rule = extra
        .budget_status?
        .rules
        .into_iter()
        .filter(|r| r.enabled)
        .min_by_key(|r| match r.period.as_str() {
            "monthly" => 0,
            "weekly" => 1,
            _ => 2,
        })?;
    let label = match rule.period.as_str() {
        "daily" => "日预算",
        "weekly" => "周预算",
        _ => "月预算",
    };
    Some(BudgetSummary {
        label: label.into(),
        percent_used: rule.percent_used,
        spent_microusd: rule.spent_microusd,
        limit_microusd: rule.limit_microusd,
        alert_level: rule.alert_level,
    })
}

pub(crate) fn refresh_full(
    host: &WidgetHost,
    config: &WidgetsConfig,
    prev: &WidgetTelemetrySnapshot,
    cache: &mut WidgetStoreCache,
) -> WidgetTelemetrySnapshot {
    let mut next = prev.clone();
    next.currency = config.currency.clone();
    next.updated_at_ms = chrono::Utc::now().timestamp_millis();
    let prefs = preferences::default_path()
        .ok()
        .map(|p| preferences::load_from_path(&p).preferences)
        .unwrap_or_default();

    if matches!(host.data_mode, DataMode::Demo) {
        let source = finance::source(&host.data_mode, &prefs);
        if let Ok(today) = source.load_snapshot(&RangeSelection::today()) {
            next.today_tokens = today.local.total_tokens;
            next.today_cost_microusd = today.local.estimated_cost_microusd;
            next.today_cache_savings_microusd = today.local.estimated_cache_savings_microusd;
            next.today_cache_hit_rate = compute_cache_hit_rate(
                today.local.input_tokens,
                today.local.cache_read_tokens,
                today.local.cache_write_tokens,
            );
            next.today_records = today.local.record_count;
            next.top_tools = map_top_tools(&today.by_tool, today.local.total_tokens);
            next.codex_quotas = map_codex_quotas(&today.codex_quota);
            next.antigravity_quotas = map_active_antigravity_quotas(&today.antigravity_quota);
            next.has_db = true;
        }
        if config.needs_daily_trend() {
            if let Ok(week) = source.load_snapshot(&RangeSelection::preset(RangePreset::SevenDays))
            {
                next.daily_7d = week.daily.iter().map(|d| d.total_tokens).collect();
            }
        }
        next.budget = load_budget_summary(host, &prefs);
        return next;
    }

    let Some(query_ok) = cache.with_store(host, |store| {
        let mut ok = true;
        match store.dashboard_snapshot_for_range_with_details("today", 0, None, None, false) {
            Ok(today) => {
                next.today_tokens = today.local.total_tokens;
                next.today_cost_microusd = today.local.estimated_cost_microusd;
                next.today_cache_savings_microusd = today.local.estimated_cache_savings_microusd;
                next.today_cache_hit_rate = compute_cache_hit_rate(
                    today.local.input_tokens,
                    today.local.cache_read_tokens,
                    today.local.cache_write_tokens,
                );
                next.today_records = today.local.record_count;
                next.top_tools = map_top_tools(&today.by_tool, today.local.total_tokens);
            }
            Err(_) => ok = false,
        }

        if config.needs_daily_trend() {
            match store.dashboard_snapshot_for_range_with_details("7d", 0, None, None, false) {
                Ok(week) => {
                    next.daily_7d = week.daily.iter().map(|d| d.total_tokens).collect();
                }
                Err(_) => ok = false,
            }
        }

        refresh_quotas_into(store, &mut next);
        ok
    }) else {
        next.has_db = false;
        return next;
    };
    next.has_db = true;
    if !query_ok {
        cache.invalidate();
    }

    next.budget = load_budget_summary(host, &prefs);
    next
}

pub(crate) fn refresh_quotas_only(
    host: &WidgetHost,
    prev: &WidgetTelemetrySnapshot,
    cache: &mut WidgetStoreCache,
) -> WidgetTelemetrySnapshot {
    let mut next = prev.clone();
    next.updated_at_ms = chrono::Utc::now().timestamp_millis();
    if matches!(host.data_mode, DataMode::Demo) {
        return next;
    }
    let ok = cache.with_store(host, |store| {
        refresh_quotas_into(store, &mut next);
        true
    });
    if ok.is_none() {
        cache.invalidate();
    }
    next
}

fn refresh_quotas_into(store: &LocalStore, target: &mut WidgetTelemetrySnapshot) {
    if let Ok(codex) = store.codex_quota_snapshots(32) {
        target.codex_quotas = map_codex_quotas(&codex);
    }
    if let Ok(ag) = store.antigravity_quota_snapshots(200) {
        target.antigravity_quotas = map_active_antigravity_quotas(&ag);
    }
}

pub(crate) fn refresh_activity_only(
    snap: &mut WidgetTelemetrySnapshot,
    include_ttft: bool,
) -> bool {
    let now_ms = chrono::Utc::now().timestamp_millis();
    let Ok(activities) = session_activity::read_activity() else {
        return false;
    };
    let (active, speed) = summarize_activity(&activities, now_ms, include_ttft);
    let changed = snap.active_sessions != active
        || snap.featured_speed.as_ref().map(|s| {
            (
                s.is_live,
                (s.tok_per_sec * 10.0).round() as i64,
                &s.tool_label,
                &s.kind_label,
            )
        }) != speed.as_ref().map(|s| {
            (
                s.is_live,
                (s.tok_per_sec * 10.0).round() as i64,
                &s.tool_label,
                &s.kind_label,
            )
        });
    snap.active_sessions = active;
    snap.featured_speed = speed;
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_tokens_money_and_cache_hit_rate() {
        assert_eq!(compact_tokens(0), "0");
        assert_eq!(compact_tokens(950), "950");
        assert_eq!(compact_tokens(1_250), "1.2K");
        assert_eq!(compact_tokens(125_400), "125K");
        assert_eq!(compact_tokens(18_340_000), "18.3M");
        assert_eq!(compact_tokens(1_250_000_000), "1.25B");

        let usd = WidgetCurrencyConfig::default();
        assert_eq!(format_money(1_500_000, &usd), "$1.50");
        assert_eq!(format_money(500, &usd), "$<0.01");

        let cny = WidgetCurrencyConfig {
            code: "CNY".into(),
            exchange_rate: 7.2,
            decimal_places: 2,
        };
        assert_eq!(format_money(1_000_000, &cny), "¥7.20");
        assert_eq!(compute_cache_hit_rate(0, 0, 0), None);
        let rate = compute_cache_hit_rate(100, 900, 0).unwrap();
        assert!((rate - 90.0).abs() < 1e-6);
    }

    #[test]
    fn formats_short_countdowns() {
        let now = 1_000_000;
        assert_eq!(format_countdown_short(None, now), "");
        assert_eq!(format_countdown_short(Some(now - 10), now), "即将重置");
        assert_eq!(format_countdown_short(Some(now + 45 * 60_000), now), "45m");
        assert_eq!(
            format_countdown_short(Some(now + (3 * 60 + 12) * 60_000), now),
            "3h12m"
        );
        assert_eq!(
            format_countdown_short(Some(now + (2 * 24 + 5) * 3_600_000), now),
            "2天5h"
        );
    }

    #[test]
    fn filters_stale_and_legacy_antigravity_quotas() {
        let rows = vec![
            AntigravityQuota {
                source_id: "s1".into(),
                pool_id: "claude_gpt".into(),
                window_id: "other".into(),
                remaining_basis_points: Some(5000),
                reset_at_ms: None,
                observed_at_ms: 100_000_000,
            },
            AntigravityQuota {
                source_id: "s1".into(),
                pool_id: "claude_gpt".into(),
                window_id: "five_hour".into(),
                remaining_basis_points: Some(8000),
                reset_at_ms: None,
                observed_at_ms: 100_000_000,
            },
            AntigravityQuota {
                source_id: "s1".into(),
                pool_id: "gemini".into(),
                window_id: "five_hour".into(),
                remaining_basis_points: Some(4000),
                reset_at_ms: None,
                observed_at_ms: 100_000_000 - 45 * 60_000,
            },
        ];
        let mapped = map_active_antigravity_quotas(&rows);
        assert_eq!(mapped.len(), 1);
        assert_eq!(mapped[0].label, "Claude/GPT");
        assert_eq!(mapped[0].window, "5h");
        assert_eq!(mapped[0].remaining_percent, Some(80.0));
    }

    #[test]
    fn prioritizes_live_speed_and_expires_stale_live_estimate() {
        let now = 10_000_000_000i64;
        let activities = vec![
            SessionActivity {
                tool_id: "codex",
                session_id: "a".into(),
                state: "completed",
                observed_at_ms: now as u64,
                display_name: None,
                model_id: Some("gpt-5".into()),
                output_speed: Some(OutputSpeed {
                    output_tokens: 500,
                    generation_ms: 10_000,
                    completed_at_ms: now - 5_000,
                    kind: "decode",
                    request_count: None,
                    ttft_ms: None,
                }),
            },
            SessionActivity {
                tool_id: "codex",
                session_id: "b".into(),
                state: "generating",
                observed_at_ms: now as u64,
                display_name: None,
                model_id: Some("gpt-6".into()),
                output_speed: Some(OutputSpeed {
                    output_tokens: 200,
                    generation_ms: 10_000,
                    completed_at_ms: now - 2_000,
                    kind: "live_turn_est",
                    request_count: Some(2),
                    ttft_ms: None,
                }),
            },
        ];
        let (active, best) = summarize_activity(&activities, now, false);
        assert_eq!(active, 1);
        let best = best.unwrap();
        assert!(best.is_live);
        assert_eq!(best.kind_label, "实时");
        assert!((best.tok_per_sec - 20.0).abs() < 1e-6);

        let expired_activities = vec![SessionActivity {
            tool_id: "codex",
            session_id: "b".into(),
            state: "completed",
            observed_at_ms: now as u64,
            display_name: None,
            model_id: Some("gpt-6".into()),
            output_speed: Some(OutputSpeed {
                output_tokens: 200,
                generation_ms: 10_000,
                completed_at_ms: now - 25 * 60_000,
                kind: "live_turn_est",
                request_count: None,
                ttft_ms: None,
            }),
        }];
        let (_, expired_best) = summarize_activity(&expired_activities, now, false);
        assert!(expired_best.is_none());

        let ag_activities = vec![SessionActivity {
            tool_id: "antigravity",
            session_id: "ag".into(),
            state: "generating",
            observed_at_ms: now as u64,
            display_name: None,
            model_id: None,
            output_speed: Some(OutputSpeed {
                output_tokens: 15_948,
                generation_ms: 47_033,
                completed_at_ms: now - 1_000,
                kind: "ag_decode",
                request_count: Some(7),
                ttft_ms: Some(6_838),
            }),
        }];
        let (_, decode_best) = summarize_activity(&ag_activities, now, false);
        let decode_best = decode_best.unwrap();
        assert_eq!(decode_best.kind_label, "输出");
        assert!((decode_best.tok_per_sec - 339.081).abs() < 0.1);

        let (_, total_best) = summarize_activity(&ag_activities, now, true);
        let total_best = total_best.unwrap();
        assert_eq!(total_best.kind_label, "端到端");
        assert!((total_best.tok_per_sec - 296.040).abs() < 0.1);
    }
}
