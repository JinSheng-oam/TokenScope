use crate::{
    agent,
    budgets::{self, BudgetPeriod, QuotaNotificationState},
    lifecycle::{show_or_create_main_window, TRAY_OPEN_MENU_ID, TRAY_QUIT_MENU_ID},
    paths::database_path,
    widgets::{self, WidgetsConfig},
};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, OnceLock,
    },
    thread,
    time::Duration,
};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    AppHandle, Manager,
};
use tokenscope_local_store::{AntigravityQuota, CodexQuota, LocalStore};

static QUOTA_REFRESHING: AtomicBool = AtomicBool::new(false);
static ALERT_REFRESHING: AtomicBool = AtomicBool::new(false);
static COLD_START_PENDING: AtomicBool = AtomicBool::new(true);
static ALERT_RETRY_PENDING: AtomicBool = AtomicBool::new(false);
static LAST_TRAY_VALUES: OnceLock<Mutex<(String, String, String)>> = OnceLock::new();
const TRAY_TASKBAR_WIDGET_ID: &str = "toggle-taskbar-widget";
const TRAY_FLOATING_WIDGET_ID: &str = "toggle-floating-widget";
const TRAY_UNLOCK_CLICK_THROUGH_ID: &str = "unlock-floating-click-through";
const MAX_RETRY_INTERVAL_POLLS: u8 = 16;

struct RetrySchedule {
    polls_until_retry: u8,
    retry_interval_polls: u8,
}

impl Default for RetrySchedule {
    fn default() -> Self {
        Self {
            polls_until_retry: 0,
            retry_interval_polls: 1,
        }
    }
}

impl RetrySchedule {
    fn should_refresh(&mut self, inputs_changed: bool, retry_pending: bool) -> bool {
        if inputs_changed {
            self.polls_until_retry = 0;
            self.retry_interval_polls = 1;
            return true;
        }
        if !retry_pending {
            self.polls_until_retry = 0;
            self.retry_interval_polls = 1;
            return false;
        }
        if self.polls_until_retry > 0 {
            self.polls_until_retry -= 1;
            return false;
        }
        self.polls_until_retry = self.retry_interval_polls.saturating_sub(1);
        self.retry_interval_polls = self
            .retry_interval_polls
            .saturating_mul(2)
            .min(MAX_RETRY_INTERVAL_POLLS);
        true
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MonitorVersion {
    revision: (u64, u64),
    day: String,
    config_modified: Option<std::time::SystemTime>,
}

struct AlertRefreshGuard;

impl Drop for AlertRefreshGuard {
    fn drop(&mut self) {
        ALERT_REFRESHING.store(false, Ordering::Release);
    }
}

struct QuotaRefreshGuard;

impl Drop for QuotaRefreshGuard {
    fn drop(&mut self) {
        QUOTA_REFRESHING.store(false, Ordering::Release);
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
    let mut text = String::new();
    let mut units = 0;
    let mut truncated = false;
    for character in value.chars() {
        let next_units = character.len_utf16();
        if units + next_units > 120 {
            truncated = true;
            break;
        }
        text.push(character);
        units += next_units;
    }
    if truncated {
        while units + 1 > 120 {
            if let Some(character) = text.pop() {
                units -= character.len_utf16();
            }
        }
        text.push('…');
    }
    text
}

fn retry_pending_evaluation(
    mut try_evaluate: impl FnMut() -> bool,
    mut update_summary: impl FnMut(),
) {
    while !try_evaluate() {
        thread::sleep(Duration::from_millis(10));
    }
    update_summary();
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
    let db_path = match database_path(app) {
        Ok(path) => path,
        Err(error) => {
            eprintln!("TokenScope tray database path warning: {error}");
            return (
                "今日：暂无用量".into(),
                "预算：未配置".into(),
                "额度：暂无快照".into(),
            );
        }
    };
    let store = match LocalStore::open_readonly(&db_path) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("TokenScope tray store open warning: {error}");
            return (
                "今日：暂无用量".into(),
                "预算：未配置".into(),
                "额度：暂无快照".into(),
            );
        }
    };
    let today = match store.dashboard_snapshot_for_range_with_details("today", 0, None, None, false)
    {
        Ok(snapshot) => Some(snapshot),
        Err(error) => {
            eprintln!("TokenScope tray today summary warning: {error}");
            None
        }
    };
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
    let budget_config = match budgets::get_budget_alert_config(app.clone()) {
        Ok(config) => Some(config),
        Err(error) => {
            eprintln!("TokenScope tray budget config warning: {error}");
            None
        }
    };
    let budget_summary = budget_config
        .and_then(|config| {
            let billing_day = config.billing_cycle_day;
            let monthly = config
                .rules
                .into_iter()
                .filter(|rule| rule.enabled)
                .min_by_key(|rule| match rule.period {
                    BudgetPeriod::Monthly => 0,
                    BudgetPeriod::Weekly => 1,
                    BudgetPeriod::Daily => 2,
                })?;
            let snapshot = match budgets::compute_budget_status_for_rule_with_day(
                app,
                &monthly,
                billing_day,
            ) {
                Ok(snapshot) => snapshot,
                Err(error) => {
                    eprintln!("TokenScope tray budget summary warning: {error}");
                    return None;
                }
            };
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
    let codex = match store.codex_quota_snapshots(32) {
        Ok(rows) => rows,
        Err(error) => {
            eprintln!("TokenScope tray Codex quota summary warning: {error}");
            Vec::new()
        }
    };
    let antigravity = match store.antigravity_quota_snapshots(200) {
        Ok(rows) => rows,
        Err(error) => {
            eprintln!("TokenScope tray Antigravity quota summary warning: {error}");
            Vec::new()
        }
    };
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
    let threshold = u16::from(threshold).saturating_mul(100);
    let state = match remaining {
        Some(0) => "exhausted",
        Some(value) if value >= threshold => "healthy",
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

fn apply_quota_observations(
    previous_states: &mut Vec<QuotaNotificationState>,
    current: &[QuotaNotificationState],
    cold_start: bool,
    alerts_enabled: bool,
    reset_notify_enabled: bool,
    now_ms: i64,
    mut send: impl FnMut(&str, &str) -> Result<(), String>,
) -> Vec<String> {
    if cold_start {
        *previous_states = current.to_vec();
        return Vec::new();
    }
    let mut failures = Vec::new();
    for next in current {
        let Some(index) = previous_states.iter().position(|row| {
            row.provider == next.provider
                && row.source_id == next.source_id
                && row.pool_id == next.pool_id
                && row.window_key == next.window_key
        }) else {
            // A key first observed during this process is a quiet baseline.
            previous_states.push(next.clone());
            continue;
        };
        if !alerts_enabled {
            previous_states[index] = next.clone();
            continue;
        }
        let Some(notice) = quota_transition(&previous_states[index], next, reset_notify_enabled)
        else {
            previous_states[index] = next.clone();
            continue;
        };
        let (title, body) = match notice {
            "warning" => (
                "TokenScope 配额预警",
                format!(
                    "{} 配额剩余 {}%",
                    next.provider,
                    next.remaining_basis_points.unwrap_or_default() / 100
                ),
            ),
            "exhausted" => {
                let countdown = next
                    .reset_at_ms
                    .map(|reset| {
                        let minutes = reset.saturating_sub(now_ms).max(0) / 60_000;
                        format!("，预计 {} 小时 {} 分钟后重置", minutes / 60, minutes % 60)
                    })
                    .unwrap_or_default();
                (
                    "TokenScope 配额已耗尽",
                    format!("{} 配额已耗尽{countdown}", next.provider),
                )
            }
            "reset" => (
                "TokenScope 配额已重置",
                format!("{} 配额已恢复", next.provider),
            ),
            _ => continue,
        };
        match send(title, &body) {
            Ok(()) => previous_states[index] = next.clone(),
            Err(error) => failures.push(format!("{} 配额通知发送失败：{error}", next.provider)),
        }
    }
    failures
}

fn evaluate_quota_transitions(
    app: &AppHandle,
    refreshed_codex: Option<&[CodexQuota]>,
    refreshed_antigravity: Option<&[AntigravityQuota]>,
) -> bool {
    if ALERT_REFRESHING.swap(true, Ordering::AcqRel) {
        return false;
    }
    let _guard = AlertRefreshGuard;
    let config = match budgets::get_budget_alert_config(app.clone()) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("TokenScope tray quota config read warning: {error}");
            ALERT_RETRY_PENDING.store(true, Ordering::Release);
            return true;
        }
    };
    let path = match database_path(app) {
        Ok(path) => path,
        Err(error) => {
            eprintln!("TokenScope tray quota database path warning: {error}");
            ALERT_RETRY_PENDING.store(true, Ordering::Release);
            return true;
        }
    };
    let store = match LocalStore::open_readonly(&path) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("TokenScope tray quota store open warning: {error}");
            ALERT_RETRY_PENDING.store(true, Ordering::Release);
            return true;
        }
    };
    let mut state = match budgets::read_budget_alert_state(app) {
        Ok(state) => state,
        Err(error) => {
            eprintln!("TokenScope quota alert state read warning: {error}");
            ALERT_RETRY_PENDING.store(true, Ordering::Release);
            return true;
        }
    };
    let codex_rows = match refreshed_codex {
        Some(rows) => rows.to_vec(),
        None => match store.codex_quota_snapshots(32) {
            Ok(rows) => rows,
            Err(error) => {
                eprintln!("TokenScope Codex quota snapshot read warning: {error}");
                ALERT_RETRY_PENDING.store(true, Ordering::Release);
                return true;
            }
        },
    };
    let antigravity_rows = match refreshed_antigravity {
        Some(rows) => rows.to_vec(),
        None => match store.antigravity_quota_snapshots(200) {
            Ok(rows) => rows,
            Err(error) => {
                eprintln!("TokenScope Antigravity quota snapshot read warning: {error}");
                ALERT_RETRY_PENDING.store(true, Ordering::Release);
                return true;
            }
        },
    };
    let mut current = Vec::new();
    for row in codex_rows {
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
    for row in antigravity_rows {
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
    let cold_start = COLD_START_PENDING.load(Ordering::Acquire);
    let failures = apply_quota_observations(
        &mut state.quotas,
        &current,
        cold_start,
        config.quota_alerts_enabled,
        config.quota_reset_notify_enabled,
        chrono::Utc::now().timestamp_millis(),
        |title, body| budgets::send_notification(app, title, body),
    );
    let mut retry_pending = !failures.is_empty();
    for failure in failures {
        eprintln!("TokenScope {failure}");
    }
    if let Err(error) = budgets::write_budget_alert_state(app, &state) {
        retry_pending = true;
        eprintln!("TokenScope quota alert state write warning: {error}");
    }
    if cold_start {
        COLD_START_PENDING.store(false, Ordering::Release);
    }
    retry_pending |= budgets::evaluate_budget_alerts(app);
    ALERT_RETRY_PENDING.store(retry_pending, Ordering::Release);
    true
}

fn last_tray_values() -> &'static Mutex<(String, String, String)> {
    LAST_TRAY_VALUES.get_or_init(|| {
        Mutex::new((
            "今日：暂无用量".to_string(),
            "预算：未配置".to_string(),
            "额度：暂无快照".to_string(),
        ))
    })
}

fn create_menu(
    app: &AppHandle,
    values: &(String, String, String),
    widget_cfg: &WidgetsConfig,
) -> tauri::Result<Menu<tauri::Wry>> {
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
    if widgets::is_supported_platform() {
        let taskbar_item = CheckMenuItem::with_id(
            app,
            TRAY_TASKBAR_WIDGET_ID,
            "任务栏监控条",
            true,
            widget_cfg.taskbar.enabled,
            None::<&str>,
        )?;
        let floating_item = CheckMenuItem::with_id(
            app,
            TRAY_FLOATING_WIDGET_ID,
            "桌面悬浮面板",
            true,
            widget_cfg.floating.enabled,
            None::<&str>,
        )?;
        if widget_cfg.floating.click_through {
            let unlock_item = MenuItem::with_id(
                app,
                TRAY_UNLOCK_CLICK_THROUGH_ID,
                "解除悬浮窗鼠标穿透",
                true,
                None::<&str>,
            )?;
            Menu::with_items(
                app,
                &[
                    &today,
                    &budget,
                    &quota,
                    &separator,
                    &refresh,
                    &taskbar_item,
                    &floating_item,
                    &unlock_item,
                    &open,
                    &separator2,
                    &quit,
                ],
            )
        } else {
            Menu::with_items(
                app,
                &[
                    &today,
                    &budget,
                    &quota,
                    &separator,
                    &refresh,
                    &taskbar_item,
                    &floating_item,
                    &open,
                    &separator2,
                    &quit,
                ],
            )
        }
    } else {
        Menu::with_items(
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
        )
    }
}

fn install_menu(
    app: &AppHandle,
    values: &(String, String, String),
    widget_cfg: &WidgetsConfig,
) -> tauri::Result<()> {
    let menu = create_menu(app, values, widget_cfg)?;
    if let Some(tray) = app.tray_by_id("main") {
        tray.set_menu(Some(menu))?;
        let tooltip = format_tooltip(&format!("{} · {} · {}", values.0, values.1, values.2));
        tray.set_tooltip(Some(tooltip))?;
    }
    Ok(())
}

pub(crate) fn sync_widget_menu_state(app: &AppHandle, widget_cfg: &WidgetsConfig) {
    let values = last_tray_values()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| {
            (
                "今日：暂无用量".to_string(),
                "预算：未配置".to_string(),
                "额度：暂无快照".to_string(),
            )
        });
    let _ = install_menu(app, &values, widget_cfg);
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
    let widget_cfg = widgets::current_config(app.handle());
    let menu = create_menu(app.handle(), &values, &widget_cfg)?;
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
            TRAY_TASKBAR_WIDGET_ID => {
                let handle = app.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    let current = widgets::current_config(&handle);
                    let _ = widgets::update_config_in_place(&handle, |cfg| {
                        cfg.taskbar.enabled = !current.taskbar.enabled;
                    });
                });
            }
            TRAY_FLOATING_WIDGET_ID => {
                let handle = app.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    let current = widgets::current_config(&handle);
                    let _ = widgets::update_config_in_place(&handle, |cfg| {
                        cfg.floating.enabled = !current.floating.enabled;
                    });
                });
            }
            TRAY_UNLOCK_CLICK_THROUGH_ID => {
                let handle = app.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    let _ = widgets::update_config_in_place(&handle, |cfg| {
                        cfg.floating.click_through = false;
                    });
                });
            }
            TRAY_QUIT_MENU_ID => {
                crate::native_splash::close();
                widgets::shutdown();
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
    if !evaluate_quota_transitions(app, codex, antigravity) {
        let handle = app.clone();
        let codex = codex.map(ToOwned::to_owned);
        let antigravity = antigravity.map(ToOwned::to_owned);
        tauri::async_runtime::spawn_blocking(move || {
            retry_pending_evaluation(
                || evaluate_quota_transitions(&handle, codex.as_deref(), antigravity.as_deref()),
                || update_menu(&handle, codex.as_deref(), antigravity.as_deref()),
            );
        });
        return;
    }
    update_menu(app, codex, antigravity);
}

fn update_menu(
    app: &AppHandle,
    codex: Option<&[CodexQuota]>,
    antigravity: Option<&[AntigravityQuota]>,
) {
    let values = summaries(app);
    let mut values = values;
    if let (Some(codex), Some(antigravity)) = (codex, antigravity) {
        values.2 = quota_summary(codex, antigravity);
    }
    if let Ok(mut guard) = last_tray_values().lock() {
        *guard = values.clone();
    }
    let widget_cfg = widgets::current_config(app);
    if let Err(error) = install_menu(app, &values, &widget_cfg) {
        eprintln!("TokenScope tray menu refresh warning: {error}");
    }
    widgets::notify_data_changed();
}

fn refresh_quotas(app: AppHandle) {
    if QUOTA_REFRESHING.swap(true, Ordering::AcqRel) {
        return;
    }
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = QuotaRefreshGuard;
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
    });
}

pub(crate) fn start_monitor(app: AppHandle) {
    thread::spawn(move || {
        refresh_now(&app);
        let mut last_inputs: Option<MonitorVersion> = None;
        let mut retries = RetrySchedule::default();
        loop {
            thread::sleep(Duration::from_secs(30));
            let revision_result = database_path(&app)
                .and_then(|path| {
                    LocalStore::open_readonly(&path).map_err(|error| error.to_string())
                })
                .and_then(|store| {
                    store
                        .dashboard_revisions()
                        .map_err(|error| error.to_string())
                });
            if let Err(error) = &revision_result {
                eprintln!("TokenScope tray revision watch warning: {error}");
            }
            let revision_failed = revision_result.is_err();
            let revision = revision_result.ok();
            let day = chrono::Local::now().date_naive().to_string();
            let config_result = app
                .path()
                .app_local_data_dir()
                .map_err(|error| error.to_string())
                .and_then(
                    |dir| match std::fs::metadata(dir.join("budget-alerts-config.json")) {
                        Ok(meta) => meta.modified().map(Some).map_err(|error| error.to_string()),
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                        Err(error) => Err(error.to_string()),
                    },
                );
            if let Err(error) = &config_result {
                eprintln!("TokenScope tray config version warning: {error}");
            }
            let config_failed = config_result.is_err();
            let config = config_result.ok();
            let version = revision
                .zip(config)
                .map(|(revision, config_modified)| MonitorVersion {
                    revision,
                    day: day.clone(),
                    config_modified,
                });
            let inputs_changed = version
                .as_ref()
                .is_some_and(|version| last_inputs.as_ref() != Some(version));
            if let Some(version) = version {
                last_inputs = Some(version);
            }
            let polling_failed = revision_failed || config_failed;
            let retry_pending = polling_failed || ALERT_RETRY_PENDING.load(Ordering::Acquire);
            if retries.should_refresh(inputs_changed, retry_pending) {
                refresh_now(&app);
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
        assert!(format_tooltip(&"😀".repeat(100)).encode_utf16().count() <= 120);
        let mixed = format!("{}x{}", "😀".repeat(59), "😀".repeat(10));
        assert!(format_tooltip(&mixed).encode_utf16().count() <= 120);
    }

    #[test]
    fn a_busy_alert_evaluator_retries_and_refreshes_once_available() {
        let mut attempts = 0;
        let mut refreshed = false;
        retry_pending_evaluation(
            || {
                attempts += 1;
                attempts >= 3
            },
            || refreshed = true,
        );
        assert_eq!(attempts, 3);
        assert!(refreshed);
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

    #[test]
    fn restart_uses_persisted_quota_state_only_as_a_quiet_baseline() {
        let persisted = quota_state("codex", "acct", "pool", "5h", Some(10_000), None, 20);
        let after_restart = quota_state("codex", "acct", "pool", "5h", Some(1_900), None, 20);
        let mut states = vec![persisted];
        let mut sends = 0;
        assert!(apply_quota_observations(
            &mut states,
            std::slice::from_ref(&after_restart),
            true,
            true,
            true,
            0,
            |_, _| {
                sends += 1;
                Ok(())
            },
        )
        .is_empty());
        assert_eq!(sends, 0);
        assert_eq!(states, vec![after_restart.clone()]);
        assert!(apply_quota_observations(
            &mut states,
            &[after_restart],
            false,
            true,
            true,
            0,
            |_, _| {
                sends += 1;
                Ok(())
            },
        )
        .is_empty());
        assert_eq!(sends, 0);
    }

    #[test]
    fn failed_quota_notification_keeps_previous_state_for_retry() {
        let healthy = quota_state("codex", "acct", "pool", "5h", Some(10_000), None, 20);
        let warning = quota_state("codex", "acct", "pool", "5h", Some(1_900), None, 20);
        let mut states = vec![healthy.clone()];
        assert_eq!(
            apply_quota_observations(
                &mut states,
                std::slice::from_ref(&warning),
                false,
                true,
                true,
                0,
                |_, _| Err("OS unavailable".into()),
            )
            .len(),
            1
        );
        assert_eq!(states, vec![healthy]);
        let mut sends = 0;
        assert!(apply_quota_observations(
            &mut states,
            std::slice::from_ref(&warning),
            false,
            true,
            true,
            0,
            |_, _| {
                sends += 1;
                Ok(())
            },
        )
        .is_empty());
        assert_eq!(sends, 1);
        assert_eq!(states, vec![warning.clone()]);
        apply_quota_observations(&mut states, &[warning], false, true, true, 0, |_, _| {
            sends += 1;
            Ok(())
        });
        assert_eq!(sends, 1);
    }

    #[test]
    fn budget_notification_failure_retries_on_unchanged_monitor_inputs() {
        let version = MonitorVersion {
            revision: (7, 11),
            day: "2026-12-07".into(),
            config_modified: None,
        };
        let mut last_version = None;
        let mut schedule = RetrySchedule::default();
        let inputs_changed = last_version.as_ref() != Some(&version);
        assert!(schedule.should_refresh(inputs_changed, false));
        last_version = Some(version.clone());

        let status = crate::budgets::BudgetRuleStatus {
            rule_id: "monthly".into(),
            label: "Monthly".into(),
            tool_id: None,
            period: BudgetPeriod::Monthly,
            period_key: "2026-12".into(),
            period_start_date: None,
            period_end_date: None,
            limit_microusd: 100,
            spent_microusd: 85,
            priced_records: 1,
            unpriced_records: 0,
            percent_used: 85.0,
            alert_level: "warning".into(),
            enabled: true,
        };
        let mut state = crate::budgets::BudgetAlertState::default();
        let mut pending = !crate::budgets::apply_budget_observations(
            &mut state,
            std::slice::from_ref(&status),
            |_, _| Err("OS temporarily unavailable".into()),
        )
        .is_empty();
        assert!(pending);
        assert_eq!(last_version.as_ref(), Some(&version));

        let mut sends = 1;
        for _ in 0..MAX_RETRY_INTERVAL_POLLS {
            let inputs_changed = last_version.as_ref() != Some(&version);
            if !schedule.should_refresh(inputs_changed, pending) {
                break;
            }
            pending = !crate::budgets::apply_budget_observations(
                &mut state,
                std::slice::from_ref(&status),
                |_, _| {
                    sends += 1;
                    Ok(())
                },
            )
            .is_empty();
            last_version = Some(version.clone());
        }
        assert!(!pending);
        assert_eq!(sends, 2);
        for _ in 0..3 {
            assert!(!schedule.should_refresh(last_version.as_ref() != Some(&version), pending));
        }
        assert_eq!(sends, 2);
    }

    #[test]
    fn quota_notification_failure_retries_on_unchanged_monitor_inputs() {
        let version = MonitorVersion {
            revision: (19, 23),
            day: "2026-12-07".into(),
            config_modified: Some(std::time::UNIX_EPOCH),
        };
        let mut last_version = None;
        let mut schedule = RetrySchedule::default();
        assert!(schedule.should_refresh(last_version.as_ref() != Some(&version), false));
        last_version = Some(version.clone());

        let healthy = quota_state("codex", "acct", "pool", "5h", Some(10_000), None, 20);
        let warning = quota_state("codex", "acct", "pool", "5h", Some(1_900), None, 20);
        let mut states = vec![healthy];
        let mut pending = !apply_quota_observations(
            &mut states,
            std::slice::from_ref(&warning),
            false,
            true,
            true,
            0,
            |_, _| Err("OS temporarily unavailable".into()),
        )
        .is_empty();
        assert!(pending);
        assert_eq!(last_version.as_ref(), Some(&version));

        let mut sends = 1;
        for _ in 0..MAX_RETRY_INTERVAL_POLLS {
            if !schedule.should_refresh(last_version.as_ref() != Some(&version), pending) {
                break;
            }
            pending = !apply_quota_observations(
                &mut states,
                std::slice::from_ref(&warning),
                false,
                true,
                true,
                0,
                |_, _| {
                    sends += 1;
                    Ok(())
                },
            )
            .is_empty();
            last_version = Some(version.clone());
        }
        assert!(!pending);
        assert_eq!(sends, 2);
        for _ in 0..3 {
            assert!(!schedule.should_refresh(last_version.as_ref() != Some(&version), pending));
        }
        assert_eq!(sends, 2);
    }

    #[test]
    fn retry_schedule_backs_off_to_a_bounded_interval_and_new_inputs_run_immediately() {
        let mut schedule = RetrySchedule::default();
        let mut refresh_polls = Vec::new();
        for poll in 0..100 {
            if schedule.should_refresh(false, true) {
                refresh_polls.push(poll);
            }
        }
        assert!(refresh_polls.len() < 20);
        let gaps: Vec<_> = refresh_polls
            .windows(2)
            .map(|pair| pair[1] - pair[0])
            .collect();
        assert!(gaps.contains(&(MAX_RETRY_INTERVAL_POLLS as usize)));
        assert!(gaps
            .iter()
            .all(|gap| *gap <= MAX_RETRY_INTERVAL_POLLS as usize));
        assert!(schedule.should_refresh(true, true));
        assert_eq!(schedule.retry_interval_polls, 1);
        assert!(!schedule.should_refresh(false, false));
        assert!(schedule.should_refresh(false, true));
    }

    #[test]
    fn temporary_state_write_failure_does_not_repeat_delivered_budget_or_quota_notices() {
        let cache = std::sync::Mutex::new(None);
        let mut schedule = RetrySchedule::default();
        assert!(schedule.should_refresh(true, false));
        let budget = crate::budgets::BudgetRuleStatus {
            rule_id: "monthly".into(),
            label: "Monthly".into(),
            tool_id: None,
            period: BudgetPeriod::Monthly,
            period_key: "2026-12".into(),
            period_start_date: None,
            period_end_date: None,
            limit_microusd: 100,
            spent_microusd: 85,
            priced_records: 1,
            unpriced_records: 0,
            percent_used: 85.0,
            alert_level: "warning".into(),
            enabled: true,
        };
        let healthy = quota_state("codex", "acct", "pool", "5h", Some(10_000), None, 20);
        let warning = quota_state("codex", "acct", "pool", "5h", Some(1_900), None, 20);
        let mut state = crate::budgets::BudgetAlertState {
            notifications: Vec::new(),
            quotas: vec![healthy],
        };
        let mut sends = 0;
        assert!(crate::budgets::apply_budget_observations(
            &mut state,
            std::slice::from_ref(&budget),
            |_, _| {
                sends += 1;
                Ok(())
            },
        )
        .is_empty());
        assert!(apply_quota_observations(
            &mut state.quotas,
            std::slice::from_ref(&warning),
            false,
            true,
            true,
            0,
            |_, _| {
                sends += 1;
                Ok(())
            },
        )
        .is_empty());
        assert_eq!(sends, 2);
        assert!(
            crate::budgets::cache_alert_state_and_write(&cache, &state, |_| {
                Err("disk temporarily unavailable".into())
            })
            .is_err()
        );
        assert!(schedule.should_refresh(false, true));

        let recovered = crate::budgets::load_alert_state(&cache, || {
            panic!("a live process must recover its cached notification watermarks")
        })
        .unwrap();
        let mut state = recovered;
        assert!(crate::budgets::apply_budget_observations(
            &mut state,
            std::slice::from_ref(&budget),
            |_, _| {
                sends += 1;
                Ok(())
            },
        )
        .is_empty());
        assert!(apply_quota_observations(
            &mut state.quotas,
            std::slice::from_ref(&warning),
            false,
            true,
            true,
            0,
            |_, _| {
                sends += 1;
                Ok(())
            },
        )
        .is_empty());
        assert!(crate::budgets::cache_alert_state_and_write(&cache, &state, |_| Ok(())).is_ok());
        assert!(!schedule.should_refresh(false, false));
        assert_eq!(sends, 2);
    }

    #[test]
    fn quota_classification_preserves_basis_point_precision() {
        assert_eq!(
            quota_state("c", "s", "p", "w", Some(0), None, 20).state,
            "exhausted"
        );
        for value in [1, 99, 100, 1_999] {
            assert_eq!(
                quota_state("c", "s", "p", "w", Some(value), None, 20).state,
                "warning"
            );
        }
        assert_eq!(
            quota_state("c", "s", "p", "w", Some(2_000), None, 20).state,
            "healthy"
        );
    }
}
