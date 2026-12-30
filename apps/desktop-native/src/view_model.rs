use chrono::{Datelike, NaiveDate, Weekday};

use crate::data::{
    ActivityState, OverviewBundle, RangeSelection, SessionActivityView, SupplementalData,
};
use crate::format::{
    format_compact_tokens, format_cost, format_number, format_ratio, format_relative_time,
    format_tool_label, DisplayCurrency,
};
use crate::projection::{
    resolve_scoped_breakdown, resolve_scoped_daily, resolve_scoped_totals, sort_models,
    split_model_label, token_shares, DeviceScope, ModelSortBy,
};

#[derive(Clone, Debug, PartialEq)]
pub struct DeviceOptionView {
    pub id: String,
    pub label: String,
    pub detail: String,
    pub tokens_compact: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MetricsView {
    pub total_full: String,
    pub total_compact: String,
    pub exact_ratio: String,
    pub non_cache_full: String,
    pub base_cost: String,
    pub input_full: String,
    pub input_compact: String,
    pub input_share: String,
    pub input_bar: f32,
    pub output_full: String,
    pub output_compact: String,
    pub output_share: String,
    pub output_bar: f32,
    pub reasoning_full: String,
    pub reasoning_share: String,
    pub cache_full: String,
    pub cache_compact: String,
    pub cache_rate: String,
    pub cache_bar: f32,
    pub cache_read_full: String,
    pub cache_write_full: String,
    pub cache_savings: String,
    pub unpriced_records: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelRowView {
    pub key: String,
    pub name: String,
    pub provider: String,
    pub accessible_title: String,
    pub total_compact: String,
    pub total_full: String,
    pub cost: String,
    pub share_label: String,
    pub share_fraction: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionRowView {
    pub session_id: String,
    pub name: String,
    pub tool: String,
    pub tokens_compact: String,
    pub tokens_full: String,
    pub status: String,
    pub status_kind: i32,
    pub speed: String,
    pub responses: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SourceRowView {
    pub tool: String,
    pub status: String,
    pub status_kind: i32,
    pub last_scan: String,
    pub source_count: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrendPointView {
    pub date: String,
    pub weekday: String,
    pub total_full: String,
    pub total_compact: String,
    pub cache_rate: String,
    pub cost: String,
    pub input_full: String,
    pub output_full: String,
    pub cache_read_full: String,
    pub cache_write_full: String,
    pub unclassified_full: String,
    pub bar_fraction: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrendView {
    pub points: Vec<TrendPointView>,
    pub summary: String,
    pub has_data: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverviewViewModel {
    pub range_label: String,
    pub device_label: String,
    pub mode_label: String,
    pub generated_label: String,
    pub has_business_data: bool,
    pub devices: Vec<DeviceOptionView>,
    pub metrics: MetricsView,
    pub models: Vec<ModelRowView>,
    pub sessions_title: String,
    pub sessions: Vec<SessionRowView>,
    pub sessions_empty_text: String,
    pub sources: Vec<SourceRowView>,
    pub sources_empty_text: String,
    pub trend: TrendView,
}

pub fn build_overview_view(
    bundle: &OverviewBundle,
    selection: &RangeSelection,
    scope: &DeviceScope,
    mode_label: &str,
    currency: DisplayCurrency,
    now_ms: i64,
) -> Result<OverviewViewModel, String> {
    build_overview_view_parts(
        &bundle.snapshot,
        &bundle.supplemental,
        selection,
        scope,
        mode_label,
        currency,
        now_ms,
    )
}

pub fn build_overview_view_parts(
    snapshot: &tokenscope_local_store::DashboardSnapshot,
    supplemental: &SupplementalData,
    selection: &RangeSelection,
    scope: &DeviceScope,
    mode_label: &str,
    currency: DisplayCurrency,
    now_ms: i64,
) -> Result<OverviewViewModel, String> {
    let totals = resolve_scoped_totals(snapshot, scope).map_err(|error| error.to_string())?;
    let shares = token_shares(&totals).map_err(|error| error.to_string())?;
    let cache_tokens = totals
        .cache_read_tokens
        .checked_add(totals.cache_write_tokens)
        .ok_or_else(|| "缓存 Token 超出安全范围".to_owned())?;
    let non_cache_tokens = totals
        .total_tokens
        .saturating_sub(totals.cache_read_tokens)
        .saturating_sub(totals.cache_write_tokens);
    let exact_ratio = if totals.record_count > 0 {
        format_ratio(Some(
            totals.exact_records as f64 / totals.record_count as f64,
        ))
    } else {
        "—".to_owned()
    };

    let metrics = MetricsView {
        total_full: format_number(totals.total_tokens),
        total_compact: format_compact_tokens(totals.total_tokens),
        exact_ratio,
        non_cache_full: format_number(non_cache_tokens),
        base_cost: format_cost(totals.estimated_cost_microusd, currency),
        input_full: format_number(totals.input_tokens),
        input_compact: format_compact_tokens(totals.input_tokens),
        input_share: format_ratio(shares.input_fraction),
        input_bar: fraction_f32(shares.input_fraction),
        output_full: format_number(totals.output_tokens),
        output_compact: format_compact_tokens(totals.output_tokens),
        output_share: format_ratio(shares.output_fraction),
        output_bar: fraction_f32(shares.output_fraction),
        reasoning_full: format_number(totals.reasoning_tokens),
        reasoning_share: format_ratio(shares.reasoning_fraction),
        cache_full: format_number(cache_tokens),
        cache_compact: format_compact_tokens(cache_tokens),
        cache_rate: format_ratio(shares.cache_read_fraction),
        cache_bar: fraction_f32(shares.cache_read_fraction),
        cache_read_full: format_number(totals.cache_read_tokens),
        cache_write_full: format_number(totals.cache_write_tokens),
        cache_savings: format_cost(totals.estimated_cache_savings_microusd, currency),
        unpriced_records: format_number(totals.unpriced_records),
    };

    let devices = build_device_options(snapshot)?;
    let device_label = current_device_label(snapshot, scope);

    let mut model_rows =
        resolve_scoped_breakdown(&snapshot.by_model, &snapshot.remote_by_model, scope)
            .map_err(|error| error.to_string())?;
    sort_models(&mut model_rows, &ModelSortBy::Tokens);
    let models = model_rows
        .into_iter()
        .map(|row| {
            let parts = split_model_label(&row.label);
            let share = if totals.total_tokens > 0 {
                Some(row.total_tokens as f64 / totals.total_tokens as f64)
            } else {
                None
            };
            ModelRowView {
                key: row.key,
                name: parts.name,
                provider: parts.provider.unwrap_or_default(),
                accessible_title: parts.accessible_title,
                total_compact: format_compact_tokens(row.total_tokens),
                total_full: format_number(row.total_tokens),
                cost: format_cost(row.estimated_cost_microusd, currency),
                share_label: format_ratio(share),
                share_fraction: fraction_f32(share),
            }
        })
        .collect();

    let (sessions_title, sessions, sessions_empty_text) =
        build_sessions(snapshot, supplemental, scope, now_ms);
    let (sources, sources_empty_text) = build_sources(snapshot, scope, now_ms);
    let trend = build_trend(snapshot, scope, currency)?;

    Ok(OverviewViewModel {
        range_label: selection.label(),
        device_label,
        mode_label: mode_label.to_owned(),
        has_business_data: totals.record_count > 0 || totals.total_tokens > 0,
        generated_label: format!(
            "更新于 {}",
            format_relative_time(Some(snapshot.generated_at_ms), now_ms)
        ),
        devices,
        metrics,
        models,
        sessions_title,
        sessions,
        sessions_empty_text,
        sources,
        sources_empty_text,
        trend,
    })
}

fn fraction_f32(ratio: Option<f64>) -> f32 {
    ratio
        .filter(|value| value.is_finite())
        .map(|value| value.clamp(0.0, 1.0) as f32)
        .unwrap_or(0.0)
}

fn short_device_id(id: &str) -> String {
    let suffix = id.chars().rev().take(6).collect::<String>();
    suffix.chars().rev().collect()
}

fn build_device_options(
    snapshot: &tokenscope_local_store::DashboardSnapshot,
) -> Result<Vec<DeviceOptionView>, String> {
    let all =
        resolve_scoped_totals(snapshot, &DeviceScope::All).map_err(|error| error.to_string())?;
    let local = &snapshot.local;
    let mut options = vec![
        DeviceOptionView {
            id: "all".to_owned(),
            label: "全部设备".to_owned(),
            detail: "本机 + 已同步远端".to_owned(),
            tokens_compact: format_compact_tokens(all.total_tokens),
        },
        DeviceOptionView {
            id: "local".to_owned(),
            label: snapshot
                .identity
                .as_ref()
                .map(|identity| identity.display_name.clone())
                .unwrap_or_else(|| "本机设备".to_owned()),
            detail: "本机".to_owned(),
            tokens_compact: format_compact_tokens(local.total_tokens),
        },
    ];
    for device in &snapshot.remote_by_device {
        let id = format!("device:{}", device.owner_device_id);
        options.push(DeviceOptionView {
            id,
            label: format!("远端设备 {}", short_device_id(&device.owner_device_id)),
            detail: format!("ID …{}", short_device_id(&device.owner_device_id)),
            tokens_compact: format_compact_tokens(device.total_tokens),
        });
    }
    Ok(options)
}

fn current_device_label(
    snapshot: &tokenscope_local_store::DashboardSnapshot,
    scope: &DeviceScope,
) -> String {
    match scope {
        DeviceScope::All => "全部设备".to_owned(),
        DeviceScope::Local => snapshot
            .identity
            .as_ref()
            .map(|identity| identity.display_name.clone())
            .unwrap_or_else(|| "本机设备".to_owned()),
        DeviceScope::Remote(id) => format!("远端设备 {}", short_device_id(id)),
    }
}

fn activity_is_fresh(activity: &SessionActivityView, now_ms: i64) -> Option<ActivityState> {
    if activity.observed_at_ms - now_ms > 60_000 {
        return None;
    }
    let age = (now_ms - activity.observed_at_ms).max(0);
    if activity.state == ActivityState::Generating && age <= 20 * 60_000 {
        return Some(ActivityState::Generating);
    }
    (age <= 180_000).then_some(activity.state)
}

fn build_sessions(
    snapshot: &tokenscope_local_store::DashboardSnapshot,
    supplemental: &SupplementalData,
    scope: &DeviceScope,
    now_ms: i64,
) -> (String, Vec<SessionRowView>, String) {
    match scope {
        DeviceScope::Remote(_) => (
            "最近会话动态".to_owned(),
            vec![],
            "远端会话与输出速率尚未接入只读数据源".to_owned(),
        ),
        DeviceScope::Local => (
            "最近会话动态".to_owned(),
            build_local_sessions(snapshot, supplemental, now_ms),
            "当前范围没有会话用量".to_owned(),
        ),
        DeviceScope::All => (
            "最近本机会话动态".to_owned(),
            build_local_sessions(snapshot, supplemental, now_ms),
            "当前范围没有本机会话用量".to_owned(),
        ),
    }
}

fn build_local_sessions(
    snapshot: &tokenscope_local_store::DashboardSnapshot,
    supplemental: &SupplementalData,
    now_ms: i64,
) -> Vec<SessionRowView> {
    snapshot
        .session_usage
        .sessions
        .iter()
        .map(|session| {
            let current_activity = supplemental.session_activity.iter().find(|activity| {
                activity.tool_id == session.tool_id && activity.session_id == session.session_id
            });
            let fresh_activity = current_activity.and_then(|activity| {
                activity_is_fresh(activity, now_ms).map(|state| (activity, state))
            });
            let recently_active = session.last_event_at_ms.is_some_and(|event| {
                event - now_ms <= 60_000 && (now_ms - event).max(0) <= 240_000
            }) || session.activity_observed_at_ms.is_some_and(|observed| {
                observed - now_ms <= 60_000
                    && (now_ms - observed).max(0) <= 90_000
                    && session
                        .last_event_at_ms
                        .is_some_and(|event| now_ms - event <= 10 * 60_000)
            });
            let (status, status_kind) = if let Some((_, state)) = fresh_activity {
                match state {
                    ActivityState::Generating => ("正在生成", 2),
                    ActivityState::Recent => ("近期活跃", 1),
                }
            } else if recently_active {
                ("近期活跃", 1)
            } else if supplemental.availability.session_activity {
                ("已结束", 0)
            } else {
                ("无活动数据", 3)
            };
            let speed = if supplemental.availability.session_activity {
                current_activity
                    .and_then(|activity| activity.output_speed.as_ref())
                    .and_then(|speed| speed.tokens_per_second())
                    .map(|value| format!("{value:.1} tok/s"))
                    .unwrap_or_else(|| "—".to_owned())
            } else {
                "—".to_owned()
            };
            let responses = match session.known_response_count {
                Some(count) => format!("{} 次响应", format_number(count)),
                None => "响应数未知".to_owned(),
            };
            SessionRowView {
                session_id: session.session_id.clone(),
                name: session
                    .display_name
                    .clone()
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| "未命名会话".to_owned()),
                tool: format_tool_label(&session.tool_id).to_owned(),
                tokens_compact: format_compact_tokens(session.total_tokens),
                tokens_full: format_number(session.total_tokens),
                status: status.to_owned(),
                status_kind,
                speed,
                responses,
            }
        })
        .collect()
}

fn build_sources(
    snapshot: &tokenscope_local_store::DashboardSnapshot,
    scope: &DeviceScope,
    now_ms: i64,
) -> (Vec<SourceRowView>, String) {
    if matches!(scope, DeviceScope::Remote(_)) {
        return (
            vec![],
            "远端采集源状态尚未接入；本机采集状态不会归入远端设备".to_owned(),
        );
    }
    let rows: Vec<SourceRowView> = snapshot
        .source_health
        .iter()
        .map(|source| {
            let (status, status_kind) = match source.status.as_str() {
                "complete" => ("正常", 1),
                "partial" => ("部分", 2),
                "degraded" => ("异常", 3),
                _ => ("未知", 0),
            };
            SourceRowView {
                tool: format_tool_label(&source.tool_id).to_owned(),
                status: status.to_owned(),
                status_kind,
                last_scan: format_relative_time(source.last_scan_ms, now_ms),
                source_count: format!("{} 个来源", format_number(source.source_count)),
            }
        })
        .collect();
    let empty = if rows.is_empty() {
        "暂无采集源状态".to_owned()
    } else {
        String::new()
    };
    (rows, empty)
}

fn daily_cost_label(day: &tokenscope_local_store::DailyUsage, currency: DisplayCurrency) -> String {
    if day.record_count == 0 {
        "—".to_owned()
    } else if day.priced_records == 0 {
        "暂无价格数据".to_owned()
    } else {
        format_cost(day.estimated_cost_microusd, currency)
    }
}

fn daily_cache_rate(day: &tokenscope_local_store::DailyUsage) -> String {
    let denominator = day
        .input_tokens
        .checked_add(day.cache_read_tokens)
        .and_then(|value| value.checked_add(day.cache_write_tokens));
    match denominator {
        Some(value) if value > 0 => format_ratio(Some(day.cache_read_tokens as f64 / value as f64)),
        _ => "—".to_owned(),
    }
}

fn weekday_label(date: &str) -> String {
    let parsed = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok();
    let label = parsed.map(|date| match date.weekday() {
        Weekday::Mon => "周一",
        Weekday::Tue => "周二",
        Weekday::Wed => "周三",
        Weekday::Thu => "周四",
        Weekday::Fri => "周五",
        Weekday::Sat => "周六",
        Weekday::Sun => "周日",
    });
    label.unwrap_or("").to_owned()
}

fn build_trend(
    snapshot: &tokenscope_local_store::DashboardSnapshot,
    scope: &DeviceScope,
    currency: DisplayCurrency,
) -> Result<TrendView, String> {
    let daily = resolve_scoped_daily(snapshot, scope).map_err(|error| error.to_string())?;
    let max_tokens = daily.iter().map(|day| day.total_tokens).max().unwrap_or(0);
    let scale = max_tokens.max(1);
    let points = daily
        .iter()
        .map(|day| TrendPointView {
            date: day.date.clone(),
            weekday: weekday_label(&day.date),
            total_full: format_number(day.total_tokens),
            total_compact: format_compact_tokens(day.total_tokens),
            cache_rate: daily_cache_rate(day),
            cost: daily_cost_label(day, currency),
            input_full: format_number(day.input_tokens),
            output_full: format_number(day.output_tokens),
            cache_read_full: format_number(day.cache_read_tokens),
            cache_write_full: format_number(day.cache_write_tokens),
            unclassified_full: format_number(day.unclassified_tokens),
            bar_fraction: day.total_tokens as f32 / scale as f32,
        })
        .collect::<Vec<_>>();
    let has_data = daily.iter().any(|day| day.total_tokens > 0);
    let summary = if daily.is_empty() {
        "当前范围没有日期数据".to_owned()
    } else if has_data {
        format!(
            "{} 个日期 · 峰值 {}",
            daily.len(),
            format_compact_tokens(max_tokens)
        )
    } else {
        "当前范围用量为零".to_owned()
    };
    Ok(TrendView {
        points,
        summary,
        has_data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{
        ActivityState, DemoSource, OutputSpeedView, OverviewSource, RangePreset,
        SessionActivityView,
    };

    fn fixed_bundle(selection: RangeSelection) -> OverviewBundle {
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

    #[test]
    fn remote_scope_does_not_label_local_sessions_or_sources_as_remote() {
        let selection = RangeSelection::preset(RangePreset::All);
        let bundle = fixed_bundle(selection.clone());
        let view = build_overview_view(
            &bundle,
            &selection,
            &DeviceScope::Remote("device-a".into()),
            "demo",
            DisplayCurrency::USD,
            1_781_798_400_000,
        )
        .unwrap();
        assert_eq!(view.metrics.total_full, "200");
        assert!(view.sessions.is_empty());
        assert!(view.sources.is_empty());
        assert!(view.sessions_empty_text.contains("未接入"));
        assert!(view.sources_empty_text.contains("不会归入远端"));
    }

    #[test]
    fn generating_session_requires_fresh_activity_and_speed() {
        let selection = RangeSelection::preset(RangePreset::All);
        let mut bundle = fixed_bundle(selection.clone());
        let now = bundle.snapshot.generated_at_ms;
        bundle.supplemental.session_activity = vec![SessionActivityView {
            tool_id: "codex".into(),
            session_id: bundle.snapshot.session_usage.sessions[0].session_id.clone(),
            state: ActivityState::Generating,
            observed_at_ms: now - 10_000,
            display_name: None,
            model_id: None,
            output_speed: Some(OutputSpeedView {
                output_tokens: 600,
                generation_ms: 12_000,
                completed_at_ms: now - 10_000,
                kind: "decode".into(),
                request_count: Some(1),
                ttft_ms: None,
            }),
        }];
        let view = build_overview_view(
            &bundle,
            &selection,
            &DeviceScope::Local,
            "demo",
            DisplayCurrency::USD,
            now,
        )
        .unwrap();
        assert_eq!(view.sessions[0].status, "正在生成");
        assert_eq!(view.sessions[0].status_kind, 2);
        assert_eq!(view.sessions[0].speed, "50.0 tok/s");
    }

    #[test]
    fn missing_activity_source_never_infers_running_or_ended() {
        let selection = RangeSelection::preset(RangePreset::All);
        let mut bundle = fixed_bundle(selection.clone());
        bundle.supplemental.availability.session_activity = false;
        bundle.supplemental.session_activity.clear();
        let now = bundle.snapshot.generated_at_ms;
        let view = build_overview_view(
            &bundle,
            &selection,
            &DeviceScope::Local,
            "read-only",
            DisplayCurrency::USD,
            now,
        )
        .unwrap();
        assert!(view
            .sessions
            .iter()
            .all(|session| session.status != "正在生成"
                && session.status != "已结束"
                && session.speed == "—"));
    }

    #[test]
    fn model_rows_keep_same_display_name_separate_with_provider_identity() {
        let selection = RangeSelection::preset(RangePreset::All);
        let bundle = fixed_bundle(selection.clone());
        let view = build_overview_view(
            &bundle,
            &selection,
            &DeviceScope::All,
            "demo",
            DisplayCurrency::USD,
            1_781_798_400_000,
        )
        .unwrap();
        let shared = view
            .models
            .iter()
            .filter(|row| row.name == "shared-model")
            .collect::<Vec<_>>();
        assert!(shared.len() >= 2);
        let providers = shared
            .iter()
            .map(|row| row.provider.as_str())
            .collect::<Vec<_>>();
        assert!(providers.contains(&"openai"));
        assert!(providers.contains(&"anthropic"));
        assert!(shared
            .iter()
            .all(|row| row.accessible_title.contains(&row.provider)));
    }
}
