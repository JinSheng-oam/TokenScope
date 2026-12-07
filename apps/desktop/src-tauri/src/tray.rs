use crate::{
    agent,
    budgets::{self, BudgetPeriod, QuotaNotificationState},
    lifecycle::{show_or_create_main_window, TRAY_OPEN_MENU_ID, TRAY_QUIT_MENU_ID},
    paths::database_path,
};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    AppHandle, Manager,
};
use tokenscope_local_store::{AntigravityQuota, CodexQuota, LocalStore};

static QUOTA_REFRESHING: AtomicBool = AtomicBool::new(false);
static ALERT_REFRESHING: AtomicBool = AtomicBool::new(false);

struct AlertRefreshGuard;

impl Drop for AlertRefreshGuard {
    fn drop(&mut self) {
        ALERT_REFRESHING.store(false, Ordering::Release);
    }
}

fn compact_tokens(value: u64) -> String {
    if value >= 1_000_000 {
        format!("{:.1}M", value as f64 / 1_000_000.0)
    } else if value >= 1_000 {
        format!("{:.1}K", value as f64 / 1_000.0)
    } else {
        value.to_string()
    }
}

fn money(value: i64) -> String {
    format!("${:.2}", value as f64 / 1_000_000.0)
}

pub(crate) fn format_tooltip(value: &str) -> String {
    let mut chars = value.chars();
    let text: String = chars.by_ref().take(120).collect();
    if chars.next().is_some() {
        text.chars().take(119).collect::<String>() + "…"
    } else {
        text
    }
}

fn quota_percent(value: Option<u16>) -> String {
    value
        .map(|basis| format!("{}%", basis / 100))
        .unwrap_or_else(|| "?".into())
}

fn quota_summary(codex_rows: &[CodexQuota], antigravity_rows: &[AntigravityQuota]) -> String {
    let codex = codex_rows
        .iter()
        .filter(|row| row.remaining_basis_points.is_some())
        .min_by_key(|row| row.window_duration_minutes);
    let antigravity = antigravity_rows
        .iter()
        .find(|row| row.remaining_basis_points.is_some());
    match (codex, antigravity) {
        (None, None) => "额度：暂无快照".into(),
        (codex, antigravity) => {
            let mut labels = Vec::new();
            if let Some(row) = codex {
                labels.push(format!(
                    "Codex {}h {}",
                    row.window_duration_minutes / 60,
                    quota_percent(row.remaining_basis_points)
                ));
            }
            if let Some(row) = antigravity {
                labels.push(format!("AG {}", quota_percent(row.remaining_basis_points)));
            }
            format!("额度：{}", labels.join(" · "))
        }
    }
}

fn summaries(app: &AppHandle) -> (String, String, String) {
    let Ok(db_path) = database_path(app) else {
        return (
            "今日：暂无用量".into(),
            "预算：未配置".into(),
            "额度：暂无快照".into(),
        );
    };
    let Ok(store) = LocalStore::open_readonly(&db_path) else {
        return (
            "今日：暂无用量".into(),
            "预算：未配置".into(),
            "额度：暂无快照".into(),
        );
    };
    let today = store
        .dashboard_snapshot_for_range_with_details("today", 0, None, None, false)
        .ok();
    let today_summary = today
        .as_ref()
        .filter(|snapshot| snapshot.local.record_count > 0)
        .map(|snapshot| {
            format!(
                "今日：{} Token · {}",
                compact_tokens(snapshot.local.total_tokens),
                money(snapshot.local.estimated_cost_microusd.unwrap_or_default())
            )
        })
        .unwrap_or_else(|| "今日：暂无用量".into());
    let budget_summary = budgets::get_budget_alert_config(app.clone())
        .ok()
        .and_then(|config| {
            let monthly = config
                .rules
                .into_iter()
                .filter(|rule| rule.enabled)
                .min_by_key(|rule| match rule.period {
                    BudgetPeriod::Monthly => 0,
                    BudgetPeriod::Weekly => 1,
                    BudgetPeriod::Daily => 2,
                })?;
            let snapshot = budgets::compute_budget_status_for_rule(app, &monthly).ok()?;
            Some(format!(
                "预算：{} {:.0}% ({} / {})",
                match monthly.period {
                    BudgetPeriod::Daily => "日度",
                    BudgetPeriod::Weekly => "周度",
                    BudgetPeriod::Monthly => "月度",
                },
                snapshot.percent_used,
                money(snapshot.spent_microusd),
                money(snapshot.limit_microusd)
            ))
        })
        .unwrap_or_else(|| "预算：未配置".into());
    let codex = store.codex_quota_snapshots(32).unwrap_or_default();
    let antigravity = store.antigravity_quota_snapshots(200).unwrap_or_default();
    let quota_summary = quota_summary(&codex, &antigravity);
    (today_summary, budget_summary, quota_summary)
}

fn quota_state(
    provider: &str,
    source: &str,
    pool: &str,
    window: &str,
    remaining: Option<u16>,
    reset: Option<i64>,
    threshold: u8,
) -> QuotaNotificationState {
    let percent = remaining.map(|value| value / 100);
    let state = match percent {
        Some(0) => "exhausted",
        Some(value) if value >= u16::from(threshold) => "healthy",
        Some(_) => "warning",
        None => "unknown",
    };
    QuotaNotificationState {
        provider: provider.into(),
        source_id: source.into(),
        pool_id: pool.into(),
        window_key: window.into(),
        state: state.into(),
        remaining_basis_points: remaining,
        reset_at_ms: reset,
    }
}

fn quota_transition(
    previous: &QuotaNotificationState,
    next: &QuotaNotificationState,
    reset_notify_enabled: bool,
) -> Option<&'static str> {
    if previous.state == "healthy" && next.state == "warning" {
        Some("warning")
    } else if matches!(previous.state.as_str(), "healthy" | "warning" | "unknown")
        && next.state == "exhausted"
    {
        Some("exhausted")
    } else if matches!(previous.state.as_str(), "exhausted" | "warning")
        && next.state == "healthy"
        && reset_notify_enabled
        && (next
            .remaining_basis_points
            .is_some_and(|value| value >= 8_000)
            || next
                .reset_at_ms
                .zip(previous.reset_at_ms)
                .is_some_and(|(new, old)| new > old))
    {
        Some("reset")
    } else {
        None
    }
}

fn evaluate_quota_transitions(
    app: &AppHandle,
    refreshed_codex: Option<&[CodexQuota]>,
    refreshed_antigravity: Option<&[AntigravityQuota]>,
) {
    if ALERT_REFRESHING.swap(true, Ordering::AcqRel) {
        return;
    }
    let _guard = AlertRefreshGuard;
    let Ok(config) = budgets::get_budget_alert_config(app.clone()) else {
        return;
    };
    let Ok(path) = database_path(app) else {
        return;
    };
    let Ok(store) = LocalStore::open_readonly(&path) else {
        return;
    };
    let Ok(mut state) = budgets::read_budget_alert_state(app) else {
        return;
    };
    let mut current = Vec::new();
    if let Some(rows) = refreshed_codex
        .map(ToOwned::to_owned)
        .or_else(|| store.codex_quota_snapshots(32).ok())
    {
        for row in rows {
            current.push(quota_state(
                "codex",
                &row.source_id,
                &row.pool_id,
                &row.window_duration_minutes.to_string(),
                row.remaining_basis_points,
                row.reset_at_ms,
                config.quota_warning_percent,
            ));
        }
    }
    if let Some(rows) = refreshed_antigravity
        .map(ToOwned::to_owned)
        .or_else(|| store.antigravity_quota_snapshots(200).ok())
    {
        for row in rows {
            current.push(quota_state(
                "antigravity",
                &row.source_id,
                &row.pool_id,
                &row.window_id,
                row.remaining_basis_points,
                row.reset_at_ms,
                config.quota_warning_percent,
            ));
        }
    }
    let now = chrono::Utc::now().timestamp_millis();
    let mut pending = Vec::new();
    for next in &current {
        let Some(previous) = state.quotas.iter_mut().find(|row| {
            row.provider == next.provider
                && row.source_id == next.source_id
                && row.pool_id == next.pool_id
                && row.window_key == next.window_key
        }) else {
            // First observation establishes a quiet baseline.
            state.quotas.push(next.clone());
            continue;
        };
        if config.quota_alerts_enabled {
            match quota_transition(previous, next, config.quota_reset_notify_enabled) {
                Some("warning") => {
                    pending.push((
                        "TokenScope 配额预警",
                        format!(
                            "{} 配额剩余 {}%",
                            next.provider,
                            next.remaining_basis_points.unwrap_or_default() / 100
                        ),
                    ));
                }
                Some("exhausted") => {
                    let countdown = next
                        .reset_at_ms
                        .map(|reset| {
                            let minutes = reset.saturating_sub(now).max(0) / 60_000;
                            format!("，预计 {} 小时 {} 分钟后重置", minutes / 60, minutes % 60)
                        })
                        .unwrap_or_default();
                    pending.push((
                        "TokenScope 配额已耗尽",
                        format!("{} 配额已耗尽{countdown}", next.provider),
                    ));
                }
                Some("reset") => {
                    pending.push((
                        "TokenScope 配额已重置",
                        format!("{} 配额已恢复", next.provider),
                    ));
                }
                _ => {}
            }
        }
        *previous = next.clone();
    }
    state.quotas.retain(|old| {
        current.iter().any(|next| {
            old.provider == next.provider
                && old.source_id == next.source_id
                && old.pool_id == next.pool_id
                && old.window_key == next.window_key
        })
    });
    if budgets::write_budget_alert_state(app, &state).is_err() {
        return;
    }
    for (title, body) in pending {
        let _ = budgets::send_notification(app, title, &body);
    }
    budgets::evaluate_budget_alerts(app);
}

fn install_menu(app: &AppHandle, values: &(String, String, String)) -> tauri::Result<()> {
    let today = MenuItem::with_id(
        app,
        "tray-summary-today",
        format_tooltip(&values.0),
        false,
        None::<&str>,
    )?;
    let budget = MenuItem::with_id(
        app,
        "tray-summary-budget",
        format_tooltip(&values.1),
        false,
        None::<&str>,
    )?;
    let quota = MenuItem::with_id(
        app,
        "tray-summary-quota",
        format_tooltip(&values.2),
        false,
        None::<&str>,
    )?;
    let separator = PredefinedMenuItem::separator(app)?;
    let refresh = MenuItem::with_id(app, "refresh-quota", "立即刷新额度", true, None::<&str>)?;
    let open = MenuItem::with_id(
        app,
        TRAY_OPEN_MENU_ID,
        "打开 TokenScope",
        true,
        None::<&str>,
    )?;
    let separator2 = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(
        app,
        TRAY_QUIT_MENU_ID,
        "退出 TokenScope",
        true,
        None::<&str>,
    )?;
    let menu = Menu::with_items(
        app,
        &[
            &today,
            &budget,
            &quota,
            &separator,
            &refresh,
            &open,
            &separator2,
            &quit,
        ],
    )?;
    if let Some(tray) = app.tray_by_id("main") {
        tray.set_menu(Some(menu))?;
        let tooltip = format_tooltip(&format!("{} · {} · {}", values.0, values.1, values.2));
        tray.set_tooltip(Some(tooltip))?;
    }
    Ok(())
}

pub(crate) fn build_tray(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    use tauri::tray::TrayIconBuilder;
    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or("missing default tray icon")?;
    let values = (
        "今日：暂无用量".to_string(),
        "预算：未配置".to_string(),
        "额度：暂无快照".to_string(),
    );
    let today = MenuItem::with_id(
        app,
        "tray-summary-today",
        format_tooltip(&values.0),
        false,
        None::<&str>,
    )?;
    let budget = MenuItem::with_id(
        app,
        "tray-summary-budget",
        format_tooltip(&values.1),
        false,
        None::<&str>,
    )?;
    let quota = MenuItem::with_id(
        app,
        "tray-summary-quota",
        format_tooltip(&values.2),
        false,
        None::<&str>,
    )?;
    let separator = PredefinedMenuItem::separator(app)?;
    let refresh = MenuItem::with_id(app, "refresh-quota", "立即刷新额度", true, None::<&str>)?;
    let open = MenuItem::with_id(
        app,
        TRAY_OPEN_MENU_ID,
        "打开 TokenScope",
        true,
        None::<&str>,
    )?;
    let separator2 = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(
        app,
        TRAY_QUIT_MENU_ID,
        "退出 TokenScope",
        true,
        None::<&str>,
    )?;
    let menu = Menu::with_items(
        app,
        &[
            &today,
            &budget,
            &quota,
            &separator,
            &refresh,
            &open,
            &separator2,
            &quit,
        ],
    )?;
    TrayIconBuilder::with_id("main")
        .icon(icon)
        .tooltip(format_tooltip(&format!(
            "{} · {} · {}",
            values.0, values.1, values.2
        )))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let tauri::tray::TrayIconEvent::Click {
                button: tauri::tray::MouseButton::Left,
                button_state: tauri::tray::MouseButtonState::Up,
                ..
            } = event
            {
                let handle = tray.app_handle().clone();
                let _ = show_or_create_main_window(&handle);
            }
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            TRAY_OPEN_MENU_ID => {
                let _ = show_or_create_main_window(app);
            }
            "refresh-quota" => refresh_quotas(app.clone()),
            TRAY_QUIT_MENU_ID => {
                crate::native_splash::close();
                app.state::<crate::state::AppLifecycle>()
                    .quit_requested
                    .store(true, Ordering::SeqCst);
                app.exit(0);
            }
            _ => {}
        })
        .build(app)?;
    Ok(())
}

pub(crate) fn refresh_now(app: &AppHandle) {
    refresh_now_with_quotas(app, None, None);
}

fn refresh_now_with_quotas(
    app: &AppHandle,
    codex: Option<&[CodexQuota]>,
    antigravity: Option<&[AntigravityQuota]>,
) {
    evaluate_quota_transitions(app, codex, antigravity);
    let values = summaries(app);
    let mut values = values;
    if let (Some(codex), Some(antigravity)) = (codex, antigravity) {
        values.2 = quota_summary(codex, antigravity);
    }
    let _ = install_menu(app, &values);
}

fn refresh_quotas(app: AppHandle) {
    if QUOTA_REFRESHING.swap(true, Ordering::AcqRel) {
        return;
    }
    tauri::async_runtime::spawn_blocking(move || {
        let codex = agent::refresh_codex_quota_inner(&app);
        let antigravity = agent::refresh_antigravity_quota_inner(&app);
        if let Err(error) = &codex {
            eprintln!("TokenScope Codex quota refresh warning: {error}");
        }
        if let Err(error) = &antigravity {
            eprintln!("TokenScope Antigravity quota refresh warning: {error}");
        }
        refresh_now_with_quotas(
            &app,
            codex.as_ref().ok().map(|value| value.snapshots.as_slice()),
            antigravity
                .as_ref()
                .ok()
                .map(|value| value.snapshots.as_slice()),
        );
        QUOTA_REFRESHING.store(false, Ordering::Release);
    });
}

pub(crate) fn start_monitor(app: AppHandle) {
    thread::spawn(move || {
        refresh_now(&app);
        let mut last_revision = None;
        let mut last_day = String::new();
        let mut last_config = None;
        loop {
            thread::sleep(Duration::from_secs(30));
            let revision = database_path(&app)
                .ok()
                .and_then(|path| LocalStore::open_readonly(&path).ok())
                .and_then(|store| store.dashboard_revisions().ok());
            let day = chrono::Local::now().date_naive().to_string();
            let config = app
                .path()
                .app_local_data_dir()
                .ok()
                .and_then(|dir| std::fs::metadata(dir.join("budget-alerts-config.json")).ok())
                .and_then(|meta| meta.modified().ok());
            if revision != last_revision || day != last_day || config != last_config {
                refresh_now(&app);
                last_revision = revision;
                last_day = day;
                last_config = config;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_is_truncated_to_one_hundred_twenty_characters() {
        assert_eq!(format_tooltip(&"中".repeat(150)).chars().count(), 120);
        assert_eq!(format_tooltip("short"), "short");
    }

    #[test]
    fn summary_numbers_use_compact_tokens_and_currency() {
        assert_eq!(compact_tokens(1_200_000), "1.2M");
        assert_eq!(compact_tokens(980), "980");
        assert_eq!(money(4_800_000), "$4.80");
        assert_eq!(quota_percent(Some(7_200)), "72%");
    }

    #[test]
    fn quota_transitions_are_detected_without_repeating_same_state() {
        let previous = quota_state("codex", "acct", "pool", "5h", Some(10_000), None, 20);
        let warning = quota_state("codex", "acct", "pool", "5h", Some(1_900), None, 20);
        assert_eq!(quota_transition(&previous, &warning, true), Some("warning"));
        assert_eq!(quota_transition(&warning, &warning, true), None);
        let exhausted = quota_state("codex", "acct", "pool", "5h", Some(0), Some(10_000), 20);
        assert_eq!(
            quota_transition(&warning, &exhausted, true),
            Some("exhausted")
        );
        let recovered = quota_state("codex", "acct", "pool", "5h", Some(8_000), Some(20_000), 20);
        assert_eq!(
            quota_transition(&exhausted, &recovered, true),
            Some("reset")
        );
        assert_eq!(quota_transition(&exhausted, &recovered, false), None);
    }
}
