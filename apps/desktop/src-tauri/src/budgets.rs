use chrono::{Datelike, Duration, TimeZone, Utc};
use chrono_tz::Tz;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    str::FromStr,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager};
#[cfg(not(windows))]
use tauri_plugin_notification::NotificationExt;
use tokenscope_local_store::LocalStore;

const CONFIG_FILE: &str = "budget-alerts-config.json";
const STATE_FILE: &str = "budget-alert-state.json";
const ALLOWED_TOOLS: &[&str] = &["codex", "claude", "antigravity", "deepseek-harness", "pi"];
static ALERT_STATE_CACHE: Mutex<Option<BudgetAlertState>> = Mutex::new(None);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum BudgetPeriod {
    Daily,
    Weekly,
    Monthly,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BudgetRule {
    pub id: String,
    pub label: String,
    pub tool_id: Option<String>,
    pub period: BudgetPeriod,
    pub limit_microusd: i64,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BudgetAlertConfig {
    #[serde(default = "default_true")]
    pub quota_alerts_enabled: bool,
    #[serde(default = "default_warning_percent")]
    pub quota_warning_percent: u8,
    #[serde(default = "default_true")]
    pub quota_reset_notify_enabled: bool,
    #[serde(default = "default_true")]
    pub budget_alerts_enabled: bool,
    #[serde(default = "default_billing_day")]
    pub billing_cycle_day: u8,
    #[serde(default)]
    pub rules: Vec<BudgetRule>,
}

impl Default for BudgetAlertConfig {
    fn default() -> Self {
        Self {
            quota_alerts_enabled: true,
            quota_warning_percent: default_warning_percent(),
            quota_reset_notify_enabled: true,
            budget_alerts_enabled: true,
            billing_cycle_day: default_billing_day(),
            rules: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BudgetAlertState {
    pub notifications: Vec<BudgetNotificationState>,
    #[serde(default)]
    pub quotas: Vec<QuotaNotificationState>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BudgetNotificationState {
    pub rule_id: String,
    pub period_key: String,
    pub warning_sent: bool,
    pub exceeded_sent: bool,
}

impl BudgetNotificationState {
    fn due(&self, percent_used: f64) -> Option<&'static str> {
        if percent_used >= 100.0 && !self.exceeded_sent {
            Some("exceeded")
        } else if (80.0..100.0).contains(&percent_used) && !self.warning_sent {
            Some("warning")
        } else {
            None
        }
    }

    fn mark_sent(&mut self, notice: &str) {
        match notice {
            "warning" => self.warning_sent = true,
            "exceeded" => self.exceeded_sent = true,
            _ => {}
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct QuotaNotificationState {
    pub provider: String,
    pub source_id: String,
    pub pool_id: String,
    pub window_key: String,
    pub state: String,
    pub remaining_basis_points: Option<u16>,
    pub reset_at_ms: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BudgetRuleStatus {
    pub rule_id: String,
    pub label: String,
    pub tool_id: Option<String>,
    pub period: BudgetPeriod,
    pub period_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period_start_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period_end_date: Option<String>,
    pub limit_microusd: i64,
    pub spent_microusd: i64,
    pub priced_records: u64,
    pub unpriced_records: u64,
    pub percent_used: f64,
    pub alert_level: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BudgetStatusSnapshot {
    pub generated_at_ms: i64,
    pub time_zone: String,
    pub rules: Vec<BudgetRuleStatus>,
}

fn default_true() -> bool {
    true
}
fn default_warning_percent() -> u8 {
    20
}
fn default_billing_day() -> u8 {
    1
}

fn validate_text(value: &str) -> bool {
    (1..=64).contains(&value.chars().count()) && !value.chars().any(char::is_control)
}

pub(crate) fn validate_config(config: &BudgetAlertConfig) -> Result<(), String> {
    if !(5..=50).contains(&config.quota_warning_percent)
        || !(1..=31).contains(&config.billing_cycle_day)
        || config.rules.len() > 32
    {
        return Err("预算告警配置范围无效".into());
    }
    let mut ids = std::collections::HashSet::new();
    for rule in &config.rules {
        if !validate_text(&rule.id)
            || !validate_text(&rule.label)
            || rule.limit_microusd <= 0
            || !ids.insert(&rule.id)
            || rule
                .tool_id
                .as_deref()
                .is_some_and(|tool| !ALLOWED_TOOLS.contains(&tool))
        {
            return Err("预算规则内容无效".into());
        }
    }
    Ok(())
}

fn config_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map_err(|error| format!("无法获取应用本地数据目录：{error}"))
}

fn read_local_json<T: DeserializeOwned + Default>(
    app: &AppHandle,
    name: &str,
) -> Result<T, String> {
    let path = config_dir(app)?.join(name);
    match fs::read(path) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).map_err(|error| format!("本地配置格式无效：{error}"))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(format!("读取本地配置失败：{error}")),
    }
}

fn write_local_json<T: Serialize>(app: &AppHandle, name: &str, value: &T) -> Result<(), String> {
    let dir = config_dir(app)?;
    fs::create_dir_all(&dir).map_err(|error| format!("创建本地配置目录失败：{error}"))?;
    let bytes =
        serde_json::to_vec_pretty(value).map_err(|error| format!("编码本地配置失败：{error}"))?;
    let mut temp = tempfile::NamedTempFile::new_in(&dir)
        .map_err(|error| format!("创建配置临时文件失败：{error}"))?;
    temp.write_all(&bytes)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|error| format!("写入本地配置失败：{error}"))?;
    temp.persist(dir.join(name))
        .map_err(|error| format!("原子替换本地配置失败：{}", error.error))?;
    Ok(())
}

#[tauri::command]
pub(crate) fn get_budget_alert_config(app: AppHandle) -> Result<BudgetAlertConfig, String> {
    read_local_json(&app, CONFIG_FILE)
}

#[tauri::command]
pub(crate) fn save_budget_alert_config(
    app: AppHandle,
    config: BudgetAlertConfig,
) -> Result<BudgetAlertConfig, String> {
    validate_config(&config)?;
    write_local_json(&app, CONFIG_FILE, &config)?;
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::tray::refresh_now(&handle);
    });
    Ok(config)
}

pub(crate) fn read_budget_alert_state(app: &AppHandle) -> Result<BudgetAlertState, String> {
    load_alert_state(&ALERT_STATE_CACHE, || read_local_json(app, STATE_FILE))
}

pub(crate) fn write_budget_alert_state(
    app: &AppHandle,
    state: &BudgetAlertState,
) -> Result<(), String> {
    cache_alert_state_and_write(&ALERT_STATE_CACHE, state, |state| {
        write_local_json(app, STATE_FILE, state)
    })
}

pub(crate) fn load_alert_state(
    cache: &Mutex<Option<BudgetAlertState>>,
    read: impl FnOnce() -> Result<BudgetAlertState, String>,
) -> Result<BudgetAlertState, String> {
    if let Some(state) = cache
        .lock()
        .map_err(|_| "预算告警状态缓存锁中毒".to_string())?
        .as_ref()
        .cloned()
    {
        return Ok(state);
    }
    let loaded = read()?;
    let mut cached = cache
        .lock()
        .map_err(|_| "预算告警状态缓存锁中毒".to_string())?;
    Ok(cached.get_or_insert(loaded).clone())
}

pub(crate) fn cache_alert_state_and_write(
    cache: &Mutex<Option<BudgetAlertState>>,
    state: &BudgetAlertState,
    write: impl FnOnce(&BudgetAlertState) -> Result<(), String>,
) -> Result<(), String> {
    *cache
        .lock()
        .map_err(|_| "预算告警状态缓存锁中毒".to_string())? = Some(state.clone());
    write(state)
}

fn local_midnight(date: chrono::NaiveDate, zone: Tz) -> Result<i64, String> {
    let midnight = date.and_hms_opt(0, 0, 0).ok_or("日期无效")?;
    for minute in 0..=180 {
        let candidate = midnight + Duration::minutes(minute);
        match zone.from_local_datetime(&candidate) {
            chrono::LocalResult::Single(value) => return Ok(value.timestamp_millis()),
            chrono::LocalResult::Ambiguous(a, b) => return Ok(a.min(b).timestamp_millis()),
            chrono::LocalResult::None => {}
        }
    }
    Err("无法解析本地日期边界".into())
}

fn resolve_timezone(
    identity_zone: Option<&str>,
    detected_zone: Result<String, String>,
) -> Result<(String, Tz), String> {
    if let Some(name) = identity_zone {
        if let Ok(zone) = Tz::from_str(name) {
            return Ok((name.to_owned(), zone));
        }
    }
    let name = detected_zone.map_err(|error| format!("无法检测本机 IANA 时区：{error}"))?;
    let zone = Tz::from_str(&name).map_err(|error| format!("本机 IANA 时区无效：{error}"))?;
    Ok((name, zone))
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let (next_year, next_month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let first_of_next =
        chrono::NaiveDate::from_ymd_opt(next_year, next_month, 1).expect("valid month");
    (first_of_next - Duration::days(1)).day()
}

fn shift_month_anchor(
    year: i32,
    month: u32,
    delta_months: i32,
    billing_day: u8,
) -> chrono::NaiveDate {
    let total_months = year * 12 + (month as i32 - 1) + delta_months;
    let target_year = total_months.div_euclid(12);
    let target_month = (total_months.rem_euclid(12) + 1) as u32;
    let clamped_day =
        u32::from(billing_day.clamp(1, 31)).min(days_in_month(target_year, target_month));
    chrono::NaiveDate::from_ymd_opt(target_year, target_month, clamped_day)
        .expect("valid clamped anchor date")
}

pub(crate) fn billing_cycle_bounds(
    today: chrono::NaiveDate,
    billing_day: u8,
) -> (chrono::NaiveDate, chrono::NaiveDate) {
    let day = billing_day.clamp(1, 31);
    let anchor = shift_month_anchor(today.year(), today.month(), 0, day);
    if today >= anchor {
        let next_anchor = shift_month_anchor(today.year(), today.month(), 1, day);
        (anchor, next_anchor - Duration::days(1))
    } else {
        let prev_anchor = shift_month_anchor(today.year(), today.month(), -1, day);
        (prev_anchor, anchor - Duration::days(1))
    }
}

fn period_bounds(
    period: BudgetPeriod,
    today: chrono::NaiveDate,
    billing_cycle_day: u8,
) -> (chrono::NaiveDate, chrono::NaiveDate, String) {
    match period {
        BudgetPeriod::Daily => (today, today, today.format("%Y-%m-%d").to_string()),
        BudgetPeriod::Weekly => {
            let start = today - Duration::days(i64::from(today.weekday().num_days_from_monday()));
            let iso = today.iso_week();
            (
                start,
                start + Duration::days(6),
                format!("{:04}-W{:02}", iso.year(), iso.week()),
            )
        }
        BudgetPeriod::Monthly => {
            let day = billing_cycle_day.clamp(1, 31);
            let (start, end) = billing_cycle_bounds(today, day);
            let period_key = if day == 1 {
                today.format("%Y-%m").to_string()
            } else {
                start.format("%Y-%m-%d").to_string()
            };
            (start, end, period_key)
        }
    }
}

#[cfg(test)]
fn period_start(period: BudgetPeriod, today: chrono::NaiveDate) -> (chrono::NaiveDate, String) {
    let (start, _, key) = period_bounds(period, today, 1);
    (start, key)
}

pub(crate) fn compute_budget_status_for_rule_with_day(
    app: &AppHandle,
    rule: &BudgetRule,
    billing_cycle_day: u8,
) -> Result<BudgetRuleStatus, String> {
    let database = crate::paths::database_path(app)?;
    let store = LocalStore::open_readonly(&database).map_err(|error| error.to_string())?;
    let identity = store.identity().map_err(|error| error.to_string())?;
    let owner = identity
        .as_ref()
        .map(|value| value.device_id.clone())
        .unwrap_or_default();
    let (_, zone) = resolve_timezone(
        identity.as_ref().map(|id| id.time_zone.as_str()),
        iana_time_zone::get_timezone().map_err(|error| error.to_string()),
    )?;
    let generated = Utc::now();
    let generated_at_ms = generated.timestamp_millis();
    let today = generated.with_timezone(&zone).date_naive();
    let (start, end, period_key) = period_bounds(rule.period, today, billing_cycle_day);
    let from_ms = local_midnight(start, zone)?;
    let to_ms =
        local_midnight(today + Duration::days(1), zone)?.min(generated_at_ms.saturating_add(1));
    let rows = store
        .budget_usage_by_tool(&owner, from_ms, to_ms)
        .map_err(|error| error.to_string())?;
    let selected = rows.iter().filter(|row| {
        rule.tool_id
            .as_ref()
            .is_none_or(|tool| tool == &row.tool_id)
    });
    let mut spent_microusd = 0_i64;
    let mut priced_records = 0_u64;
    let mut unpriced_records = 0_u64;
    for row in selected {
        spent_microusd = spent_microusd
            .checked_add(row.spent_microusd)
            .ok_or("预算统计金额溢出")?;
        priced_records = priced_records
            .checked_add(row.priced_records)
            .ok_or("预算计价记录数溢出")?;
        unpriced_records = unpriced_records
            .checked_add(row.unpriced_records)
            .ok_or("预算未计价记录数溢出")?;
    }
    let percent_used = spent_microusd as f64 * 100.0 / rule.limit_microusd as f64;
    let alert_level = if percent_used >= 100.0 {
        "exceeded"
    } else if percent_used >= 80.0 {
        "warning"
    } else {
        "ok"
    };
    Ok(BudgetRuleStatus {
        rule_id: rule.id.clone(),
        label: rule.label.clone(),
        tool_id: rule.tool_id.clone(),
        period: rule.period,
        period_key,
        period_start_date: Some(start.format("%Y-%m-%d").to_string()),
        period_end_date: Some(end.format("%Y-%m-%d").to_string()),
        limit_microusd: rule.limit_microusd,
        spent_microusd,
        priced_records,
        unpriced_records,
        percent_used,
        alert_level: alert_level.into(),
        enabled: rule.enabled,
    })
}

#[tauri::command]
pub(crate) async fn get_budget_status(app: AppHandle) -> Result<BudgetStatusSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let config: BudgetAlertConfig = read_local_json(&app, CONFIG_FILE)?;
        validate_config(&config)?;
        let database = crate::paths::database_path(&app)?;
        let identity = LocalStore::open_readonly(&database)
            .map_err(|error| error.to_string())?
            .identity()
            .map_err(|error| error.to_string())?;
        let (time_zone, _) = resolve_timezone(
            identity.as_ref().map(|id| id.time_zone.as_str()),
            iana_time_zone::get_timezone().map_err(|error| error.to_string()),
        )?;
        let generated_at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_millis();
        let generated_at_ms = i64::try_from(generated_at_ms).map_err(|error| error.to_string())?;
        let results = config
            .rules
            .iter()
            .map(|rule| {
                compute_budget_status_for_rule_with_day(&app, rule, config.billing_cycle_day)
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(BudgetStatusSnapshot {
            generated_at_ms,
            time_zone,
            rules: results,
        })
    })
    .await
    .map_err(|error| format!("预算状态查询任务失败：{error}"))?
}

#[tauri::command]
pub(crate) fn send_test_notification(app: AppHandle) -> Result<(), String> {
    send_notification(&app, "TokenScope 通知测试", "通知功能已就绪。")
}

#[cfg(windows)]
fn ensure_windows_app_user_model_id(
    app: &AppHandle,
    identifier: &str,
    display_name: &str,
) -> Result<(), String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};

    static REGISTERED: AtomicBool = AtomicBool::new(false);
    if REGISTERED.load(Ordering::Acquire) {
        return Ok(());
    }
    let dir = app
        .path()
        .app_local_data_dir()
        .map_err(|error| format!("获取应用数据目录失败：{error}"))?;
    fs::create_dir_all(&dir).map_err(|error| format!("创建应用数据目录失败：{error}"))?;
    let icon_path = dir.join("tokenscope-toast.png");
    const ICON_BYTES: &[u8] = include_bytes!("../icons/tokenscope-v1/128x128.png");
    let needs_icon = fs::read(&icon_path)
        .map(|existing| existing != ICON_BYTES)
        .unwrap_or(true);
    if needs_icon {
        fs::write(&icon_path, ICON_BYTES)
            .map_err(|error| format!("写入通知图标失败：{error}"))?;
    }
    let key_path = format!(r"SOFTWARE\Classes\AppUserModelId\{identifier}");
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(&key_path)
        .map_err(|error| format!("注册通知应用标识失败：{error}"))?;
    key.set_value("DisplayName", &display_name)
        .map_err(|error| format!("设置通知应用名称失败：{error}"))?;
    key.set_value("IconUri", &icon_path.to_string_lossy().as_ref())
        .map_err(|error| format!("设置通知应用图标失败：{error}"))?;
    key.set_value("IconBackgroundColor", &"0")
        .map_err(|error| format!("设置通知图标背景失败：{error}"))?;
    REGISTERED.store(true, Ordering::Release);
    Ok(())
}

pub(crate) fn send_notification(app: &AppHandle, title: &str, body: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        let identifier = app.config().identifier.as_str();
        let display_name = app.config().product_name.as_deref().unwrap_or("TokenScope");
        // tauri-plugin-notification skips app_id in target/debug and target/release,
        // causing notify-rust to fall back to Windows PowerShell's AUMID.
        ensure_windows_app_user_model_id(app, identifier, display_name)?;
        tauri_winrt_notification::Toast::new(identifier)
            .title(title)
            .text1(body)
            .duration(tauri_winrt_notification::Duration::Short)
            .show()
            .map_err(|error| format!("发送系统通知失败：{error}"))
    }
    #[cfg(not(windows))]
    {
        app.notification()
            .builder()
            .title(title)
            .body(body)
            .show()
            .map_err(|error| format!("发送系统通知失败：{error}"))
    }
}

pub(crate) fn apply_budget_observations(
    state: &mut BudgetAlertState,
    statuses: &[BudgetRuleStatus],
    mut send: impl FnMut(&str, &str) -> Result<(), String>,
) -> Vec<String> {
    let mut failures = Vec::new();
    for status in statuses.iter().filter(|status| status.enabled) {
        let index = state
            .notifications
            .iter()
            .position(|row| row.rule_id == status.rule_id && row.period_key == status.period_key);
        let index = index.unwrap_or_else(|| {
            state.notifications.push(BudgetNotificationState {
                rule_id: status.rule_id.clone(),
                period_key: status.period_key.clone(),
                warning_sent: false,
                exceeded_sent: false,
            });
            state.notifications.len() - 1
        });
        let Some(notice) = state.notifications[index].due(status.percent_used) else {
            continue;
        };
        let title = if notice == "exceeded" {
            "TokenScope 预算已超支"
        } else {
            "TokenScope 预算预警"
        };
        let body = format!("{} 已使用 {:.0}%", status.label, status.percent_used);
        match send(title, &body) {
            Ok(()) => state.notifications[index].mark_sent(notice),
            Err(error) => failures.push(format!("{} 通知发送失败：{error}", status.rule_id)),
        }
    }
    // Drop old periods only after their rule was queried successfully; disabled
    // rules and temporary database failures keep their watermarks intact.
    state.notifications.retain(|row| {
        !statuses.iter().any(|status| {
            status.enabled && status.rule_id == row.rule_id && status.period_key != row.period_key
        })
    });
    failures
}

pub(crate) fn evaluate_budget_alerts(app: &AppHandle) -> bool {
    let config = match get_budget_alert_config(app.clone()) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("TokenScope budget config evaluation warning: {error}");
            return true;
        }
    };
    if !config.budget_alerts_enabled {
        return false;
    }
    let mut statuses = Vec::new();
    let mut retry_pending = false;
    for rule in config.rules.iter().filter(|rule| rule.enabled) {
        match compute_budget_status_for_rule_with_day(app, rule, config.billing_cycle_day) {
            Ok(status) => statuses.push(status),
            Err(error) => {
                retry_pending = true;
                eprintln!(
                    "TokenScope budget status evaluation warning for {}: {error}",
                    rule.id
                );
            }
        }
    }
    let mut state = match read_budget_alert_state(app) {
        Ok(state) => state,
        Err(error) => {
            eprintln!("TokenScope budget alert state read warning: {error}");
            return true;
        }
    };
    let failures = apply_budget_observations(&mut state, &statuses, |title, body| {
        send_notification(app, title, body)
    });
    state
        .notifications
        .retain(|row| config.rules.iter().any(|rule| rule.id == row.rule_id));
    for failure in failures {
        retry_pending = true;
        eprintln!("TokenScope {failure}");
    }
    if let Err(error) = write_budget_alert_state(app, &state) {
        retry_pending = true;
        eprintln!("TokenScope budget alert state write warning: {error}");
    }
    retry_pending
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_budget_validation_are_bounded() {
        let config = BudgetAlertConfig::default();
        assert!(config.quota_alerts_enabled);
        assert_eq!(config.quota_warning_percent, 20);
        assert!(validate_config(&config).is_ok());
        assert_eq!(
            serde_json::from_str::<BudgetAlertConfig>("{}").unwrap(),
            config
        );
        assert_eq!(
            serde_json::to_string(&BudgetPeriod::Daily).unwrap(),
            "\"daily\""
        );
        assert!(serde_json::to_value(&config)
            .unwrap()
            .get("quotaAlertsEnabled")
            .is_some());
        let mut invalid = config;
        invalid.quota_warning_percent = 4;
        assert!(validate_config(&invalid).is_err());
    }

    #[test]
    fn rejects_duplicate_ids_unknown_tools_and_nonpositive_limits() {
        let rule = BudgetRule {
            id: "daily".into(),
            label: "Daily".into(),
            tool_id: None,
            period: BudgetPeriod::Daily,
            limit_microusd: 10,
            enabled: true,
        };
        let mut config = BudgetAlertConfig {
            rules: vec![rule.clone(), rule],
            ..BudgetAlertConfig::default()
        };
        assert!(validate_config(&config).is_err());
        config.rules[1].id = "other".into();
        config.rules[1].tool_id = Some("unknown".into());
        assert!(validate_config(&config).is_err());
        config.rules[1].tool_id = None;
        config.rules[1].limit_microusd = 0;
        assert!(validate_config(&config).is_err());
    }

    #[test]
    fn budget_notifications_fire_once_per_level_and_period() {
        let mut state = BudgetNotificationState {
            rule_id: "monthly".into(),
            period_key: "2026-12".into(),
            warning_sent: false,
            exceeded_sent: false,
        };
        assert_eq!(state.due(79.99), None);
        assert_eq!(state.due(80.0), Some("warning"));
        state.mark_sent("warning");
        assert_eq!(state.due(95.0), None);
        assert_eq!(state.due(100.0), Some("exceeded"));
        state.mark_sent("exceeded");
        assert_eq!(state.due(120.0), None);
    }

    fn status(percent_used: f64, enabled: bool, period_key: &str) -> BudgetRuleStatus {
        BudgetRuleStatus {
            rule_id: "monthly".into(),
            label: "Monthly".into(),
            tool_id: None,
            period: BudgetPeriod::Monthly,
            period_key: period_key.into(),
            period_start_date: None,
            period_end_date: None,
            limit_microusd: 100,
            spent_microusd: percent_used as i64,
            priced_records: 1,
            unpriced_records: 0,
            percent_used,
            alert_level: if percent_used >= 100.0 {
                "exceeded"
            } else {
                "warning"
            }
            .into(),
            enabled,
        }
    }

    #[test]
    fn failed_budget_notification_remains_retryable_without_duplicate_success() {
        let mut state = BudgetAlertState::default();
        let current = status(85.0, true, "2026-12");
        let failures =
            apply_budget_observations(&mut state, std::slice::from_ref(&current), |_, _| {
                Err("OS unavailable".into())
            });
        assert_eq!(failures.len(), 1);
        assert!(!state.notifications[0].warning_sent);

        let mut sent = 0;
        assert!(
            apply_budget_observations(&mut state, std::slice::from_ref(&current), |_, _| {
                sent += 1;
                Ok(())
            })
            .is_empty()
        );
        assert_eq!(sent, 1);
        assert!(state.notifications[0].warning_sent);
        apply_budget_observations(&mut state, &[current], |_, _| {
            sent += 1;
            Ok(())
        });
        assert_eq!(sent, 1);
    }

    #[test]
    fn disabled_rules_and_failed_queries_keep_budget_notification_watermarks() {
        let mut state = BudgetAlertState {
            notifications: vec![BudgetNotificationState {
                rule_id: "monthly".into(),
                period_key: "2026-12".into(),
                warning_sent: true,
                exceeded_sent: false,
            }],
            quotas: Vec::new(),
        };
        apply_budget_observations(&mut state, &[], |_, _| {
            panic!("no status should not notify")
        });
        assert!(state.notifications[0].warning_sent);
        let disabled = status(90.0, false, "2026-12");
        apply_budget_observations(&mut state, &[disabled], |_, _| {
            panic!("disabled rule should not notify")
        });
        assert!(state.notifications[0].warning_sent);
        let reenabled = status(90.0, true, "2026-12");
        apply_budget_observations(&mut state, &[reenabled], |_, _| {
            panic!("sent watermark should suppress repeat")
        });
        assert!(state.notifications[0].warning_sent);
    }

    #[test]
    fn state_cache_keeps_successful_watermark_after_temporary_write_failure() {
        let cache = Mutex::new(None);
        let state = BudgetAlertState {
            notifications: vec![BudgetNotificationState {
                rule_id: "monthly".into(),
                period_key: "2026-12".into(),
                warning_sent: true,
                exceeded_sent: false,
            }],
            quotas: Vec::new(),
        };
        assert!(cache_alert_state_and_write(&cache, &state, |_| {
            Err("disk temporarily unavailable".into())
        })
        .is_err());
        let recovered = load_alert_state(&cache, || {
            panic!("the same process must use its in-memory state before reading disk")
        })
        .unwrap();
        assert_eq!(recovered, state);
        assert_eq!(recovered.notifications[0].due(85.0), None);
    }

    #[test]
    fn budget_period_keys_follow_local_calendar_and_iso_week() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
        assert_eq!(period_start(BudgetPeriod::Daily, date).1, "2026-12-07");
        assert_eq!(period_start(BudgetPeriod::Weekly, date).1, "2026-W50");
        assert_eq!(period_start(BudgetPeriod::Monthly, date).1, "2026-12");
        assert_eq!(period_start(BudgetPeriod::Weekly, date).0, date);
        let year_boundary = chrono::NaiveDate::from_ymd_opt(2021, 1, 1).unwrap();
        assert_eq!(
            period_start(BudgetPeriod::Weekly, year_boundary).1,
            "2020-W53"
        );
        assert_eq!(
            period_start(BudgetPeriod::Weekly, year_boundary).0,
            chrono::NaiveDate::from_ymd_opt(2020, 12, 28).unwrap()
        );
        assert_eq!(
            period_start(BudgetPeriod::Monthly, year_boundary).0,
            year_boundary
        );

        let mid = chrono::NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
        let (s15, e15, k15) = period_bounds(BudgetPeriod::Monthly, mid, 15);
        assert_eq!(s15, chrono::NaiveDate::from_ymd_opt(2026, 12, 15).unwrap());
        assert_eq!(e15, chrono::NaiveDate::from_ymd_opt(2027, 1, 14).unwrap());
        assert_eq!(k15, "2026-12-15");

        let (s25, e25, k25) = period_bounds(BudgetPeriod::Monthly, mid, 25);
        assert_eq!(s25, chrono::NaiveDate::from_ymd_opt(2026, 11, 25).unwrap());
        assert_eq!(e25, chrono::NaiveDate::from_ymd_opt(2026, 12, 24).unwrap());
        assert_eq!(k25, "2026-11-25");

        let mar10 = chrono::NaiveDate::from_ymd_opt(2026, 3, 10).unwrap();
        let (s31, e31, _) = period_bounds(BudgetPeriod::Monthly, mar10, 31);
        assert_eq!(s31, chrono::NaiveDate::from_ymd_opt(2026, 2, 28).unwrap());
        assert_eq!(e31, chrono::NaiveDate::from_ymd_opt(2026, 3, 30).unwrap());
    }

    #[test]
    fn budget_time_zone_requires_a_valid_iana_source_and_resolves_dst_days() {
        let (name, zone) =
            resolve_timezone(Some("America/New_York"), Err("unused".into())).unwrap();
        assert_eq!(name, "America/New_York");
        let spring = chrono::NaiveDate::from_ymd_opt(2026, 3, 8).unwrap();
        let spring_hours = (local_midnight(spring + Duration::days(1), zone).unwrap()
            - local_midnight(spring, zone).unwrap())
            / 3_600_000;
        assert_eq!(spring_hours, 23);
        let fall = chrono::NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        let fall_hours = (local_midnight(fall + Duration::days(1), zone).unwrap()
            - local_midnight(fall, zone).unwrap())
            / 3_600_000;
        assert_eq!(fall_hours, 25);
        assert!(resolve_timezone(None, Err("timezone unavailable".into())).is_err());
        assert!(resolve_timezone(None, Ok("Not/A_Zone".into())).is_err());
    }
}
