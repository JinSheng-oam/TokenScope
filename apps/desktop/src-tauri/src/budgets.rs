use chrono::{Datelike, Duration, TimeZone, Utc};
use chrono_tz::Tz;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    str::FromStr,
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;
use tokenscope_local_store::LocalStore;

const CONFIG_FILE: &str = "budget-alerts-config.json";
const STATE_FILE: &str = "budget-alert-state.json";
const ALLOWED_TOOLS: &[&str] = &["codex", "claude", "antigravity", "deepseek-harness", "pi"];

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
    fn observe(&mut self, percent_used: f64) -> Option<&'static str> {
        if percent_used >= 100.0 && !self.exceeded_sent {
            self.exceeded_sent = true;
            Some("exceeded")
        } else if (80.0..100.0).contains(&percent_used) && !self.warning_sent {
            self.warning_sent = true;
            Some("warning")
        } else {
            None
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

fn validate_text(value: &str) -> bool {
    (1..=64).contains(&value.chars().count()) && !value.chars().any(char::is_control)
}

pub(crate) fn validate_config(config: &BudgetAlertConfig) -> Result<(), String> {
    if !(5..=50).contains(&config.quota_warning_percent) || config.rules.len() > 32 {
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
    let rules = config.rules.clone();
    tauri::async_runtime::spawn_blocking(move || {
        for rule in rules.iter().filter(|rule| rule.enabled) {
            let _ = compute_budget_status_for_rule(&handle, rule);
        }
        crate::tray::refresh_now(&handle);
    });
    Ok(config)
}

pub(crate) fn read_budget_alert_state(app: &AppHandle) -> Result<BudgetAlertState, String> {
    read_local_json(app, STATE_FILE)
}

pub(crate) fn write_budget_alert_state(
    app: &AppHandle,
    state: &BudgetAlertState,
) -> Result<(), String> {
    write_local_json(app, STATE_FILE, state)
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

fn period_start(period: BudgetPeriod, today: chrono::NaiveDate) -> (chrono::NaiveDate, String) {
    match period {
        BudgetPeriod::Daily => (today, today.format("%Y-%m-%d").to_string()),
        BudgetPeriod::Weekly => {
            let start = today - Duration::days(i64::from(today.weekday().num_days_from_monday()));
            let iso = today.iso_week();
            (start, format!("{:04}-W{:02}", iso.year(), iso.week()))
        }
        BudgetPeriod::Monthly => {
            let start = today.with_day(1).unwrap_or(today);
            (start, today.format("%Y-%m").to_string())
        }
    }
}

pub(crate) fn compute_budget_status_for_rule(
    app: &AppHandle,
    rule: &BudgetRule,
) -> Result<BudgetRuleStatus, String> {
    let database = crate::paths::database_path(app)?;
    let store = LocalStore::open_readonly(&database).map_err(|error| error.to_string())?;
    let identity = store.identity().map_err(|error| error.to_string())?;
    let owner = identity
        .as_ref()
        .map(|value| value.device_id.clone())
        .unwrap_or_default();
    let identity_zone = identity.map(|id| id.time_zone);
    let time_zone = identity_zone
        .filter(|value| Tz::from_str(value).is_ok())
        .or_else(|| iana_time_zone::get_timezone().ok())
        .unwrap_or_else(|| "UTC".into());
    let zone = Tz::from_str(&time_zone).map_err(|error| format!("本机时区无效：{error}"))?;
    let generated = Utc::now();
    let generated_at_ms = generated.timestamp_millis();
    let today = generated.with_timezone(&zone).date_naive();
    let (start, period_key) = period_start(rule.period, today);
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
        let identity_zone = LocalStore::open_readonly(&database)
            .map_err(|error| error.to_string())?
            .identity()
            .map_err(|error| error.to_string())?
            .map(|id| id.time_zone);
        let time_zone = identity_zone
            .filter(|value| Tz::from_str(value).is_ok())
            .or_else(|| iana_time_zone::get_timezone().ok())
            .unwrap_or_else(|| "UTC".into());
        Tz::from_str(&time_zone).map_err(|error| format!("本机时区无效：{error}"))?;
        let generated_at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_millis();
        let generated_at_ms = i64::try_from(generated_at_ms).map_err(|error| error.to_string())?;
        let results = config
            .rules
            .iter()
            .map(|rule| compute_budget_status_for_rule(&app, rule))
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

pub(crate) fn send_notification(app: &AppHandle, title: &str, body: &str) -> Result<(), String> {
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .map_err(|error| format!("发送系统通知失败：{error}"))
}

pub(crate) fn evaluate_budget_alerts(app: &AppHandle) {
    let Ok(config) = get_budget_alert_config(app.clone()) else {
        return;
    };
    if !config.budget_alerts_enabled {
        return;
    }
    let Ok(mut state) = read_budget_alert_state(app) else {
        return;
    };
    let mut current_periods = std::collections::HashMap::new();
    let mut pending = Vec::new();
    for rule in config.rules.iter().filter(|rule| rule.enabled) {
        let Ok(status) = compute_budget_status_for_rule(app, rule) else {
            continue;
        };
        current_periods.insert(rule.id.clone(), status.period_key.clone());
        let Some(existing) = state
            .notifications
            .iter_mut()
            .find(|row| row.rule_id == rule.id && row.period_key == status.period_key)
        else {
            let mut first = BudgetNotificationState {
                rule_id: rule.id.clone(),
                period_key: status.period_key.clone(),
                warning_sent: false,
                exceeded_sent: false,
            };
            let notice = first.observe(status.percent_used);
            state.notifications.push(first);
            if let Some(notice) = notice {
                let title = if notice == "exceeded" {
                    "TokenScope 预算已超支"
                } else {
                    "TokenScope 预算预警"
                };
                pending.push((
                    title,
                    format!("{} 已使用 {:.0}%", rule.label, status.percent_used),
                ));
            }
            continue;
        };
        if let Some(notice) = existing.observe(status.percent_used) {
            let title = if notice == "exceeded" {
                "TokenScope 预算已超支"
            } else {
                "TokenScope 预算预警"
            };
            pending.push((
                title,
                format!("{} 已使用 {:.0}%", rule.label, status.percent_used),
            ));
        }
    }
    state.notifications.retain(|row| {
        current_periods
            .get(&row.rule_id)
            .is_some_and(|period| period == &row.period_key)
    });
    if write_budget_alert_state(app, &state).is_err() {
        return;
    }
    for (title, body) in pending {
        let _ = send_notification(app, title, &body);
    }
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
        assert_eq!(state.observe(79.99), None);
        assert_eq!(state.observe(80.0), Some("warning"));
        assert_eq!(state.observe(95.0), None);
        assert_eq!(state.observe(100.0), Some("exceeded"));
        assert_eq!(state.observe(120.0), None);
    }

    #[test]
    fn budget_period_keys_follow_local_calendar_and_iso_week() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
        assert_eq!(period_start(BudgetPeriod::Daily, date).1, "2026-12-07");
        assert_eq!(period_start(BudgetPeriod::Weekly, date).1, "2026-W50");
        assert_eq!(period_start(BudgetPeriod::Monthly, date).1, "2026-12");
        assert_eq!(period_start(BudgetPeriod::Weekly, date).0, date);
    }
}
