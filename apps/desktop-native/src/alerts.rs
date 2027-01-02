use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use tokenscope_local_store::DashboardSnapshot;

use crate::data::{BudgetRuleStatus, DataMode, SupplementalData};
use crate::finance::{self, Config};
use crate::preferences::{self, Preferences};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Level {
    Unknown,
    Exhausted,
    Warning,
    Healthy,
}

#[derive(Clone, Debug)]
struct Quota {
    provider: &'static str,
    key: (String, String, String),
    level: Level,
    reset: Option<i64>,
    remaining: Option<u16>,
    observed: i64,
}

impl Quota {
    fn transition(&self, old: &Self, reset: bool) -> Option<(&'static str, String)> {
        let provider = self.provider;
        match (old.level, self.level) {
            (Level::Healthy, Level::Warning) => Some((
                "TokenScope 配额预警",
                format!("{provider} 配额剩余 {}%", self.remaining? / 100),
            )),
            (Level::Healthy | Level::Warning | Level::Unknown, Level::Exhausted) => {
                let countdown = self
                    .reset
                    .map(|time| {
                        let minutes = time.saturating_sub(self.observed).max(0) / 60_000;
                        format!("，预计 {} 小时 {} 分钟后重置", minutes / 60, minutes % 60)
                    })
                    .unwrap_or_default();
                Some((
                    "TokenScope 配额已耗尽",
                    format!("{provider} 配额已耗尽{countdown}"),
                ))
            }
            (Level::Exhausted | Level::Warning, Level::Healthy)
                if reset
                    && (self.remaining.is_some_and(|value| value >= 8_000)
                        || self
                            .reset
                            .zip(old.reset)
                            .is_some_and(|(new, old)| new > old)) =>
            {
                Some(("TokenScope 配额已重置", format!("{provider} 配额已恢复")))
            }
            _ => None,
        }
    }
}

fn level(remaining: Option<u16>, warning: u8) -> Level {
    match remaining {
        None => Level::Unknown,
        Some(0) => Level::Exhausted,
        Some(value) if value < u16::from(warning) * 100 => Level::Warning,
        _ => Level::Healthy,
    }
}

fn quotas(snapshot: &DashboardSnapshot, warning: u8) -> Vec<Quota> {
    let mut items = Vec::new();
    for item in crate::optional_cards::latest_codex_quotas(&snapshot.codex_quota) {
        items.push(Quota {
            provider: "Codex",
            key: (
                item.source_id.clone(),
                item.pool_id.clone(),
                item.window_duration_minutes.to_string(),
            ),
            level: level(item.remaining_basis_points, warning),
            reset: item.reset_at_ms,
            remaining: item.remaining_basis_points,
            observed: item.observed_at_ms,
        });
    }
    for item in crate::optional_cards::active_antigravity_quotas(&snapshot.antigravity_quota) {
        items.push(Quota {
            provider: "Antigravity",
            key: (
                item.source_id.clone(),
                item.pool_id.clone(),
                item.window_id.clone(),
            ),
            level: level(item.remaining_basis_points, warning),
            reset: item.reset_at_ms,
            remaining: item.remaining_basis_points,
            observed: item.observed_at_ms,
        });
    }
    items
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Mark {
    period: String,
    warning: bool,
    exceeded: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct QuotaMark {
    level: u8, // 0=unknown, 1=exhausted, 2=warning, 3=healthy
    reset: Option<i64>,
    remaining: Option<u16>,
    observed: i64,
}

#[derive(Default)]
pub(super) struct Alerts {
    path: Option<PathBuf>,
    budgets: BTreeMap<String, Mark>,
    quotas: HashMap<(&'static str, String, String, String), Quota>,
    dirty: bool,
    quotas_dirty: bool,
    retry_after: Option<std::time::Instant>,
}

fn level_to_u8(lvl: Level) -> u8 {
    match lvl {
        Level::Unknown => 0,
        Level::Exhausted => 1,
        Level::Warning => 2,
        Level::Healthy => 3,
    }
}

fn u8_to_level(v: u8) -> Level {
    match v {
        1 => Level::Exhausted,
        2 => Level::Warning,
        3 => Level::Healthy,
        _ => Level::Unknown,
    }
}

impl Alerts {
    fn budgets(
        &mut self,
        config: &Config,
        rules: &[BudgetRuleStatus],
        private: bool,
        mut send: impl FnMut(&str, &str) -> bool,
    ) {
        if !config.budget_alerts_enabled {
            return;
        }
        let previous = self.budgets.len();
        self.budgets
            .retain(|id, _| config.rules.iter().any(|item| item.id == *id));
        self.dirty |= previous != self.budgets.len();
        for rule in rules.iter().filter(|item| item.enabled) {
            let state = self.budgets.entry(rule.rule_id.clone()).or_default();
            if state.period != rule.period_key {
                *state = Mark {
                    period: rule.period_key.clone(),
                    ..Default::default()
                };
                self.dirty = true;
            }
            let (sent, title) = match rule.alert_level.as_str() {
                "exceeded" => (&mut state.exceeded, "TokenScope 预算已超支"),
                "warning" => (&mut state.warning, "TokenScope 预算预警"),
                _ => continue,
            };
            let label = if private {
                "本机预算"
            } else {
                rule.label.as_str()
            };
            if !*sent && send(title, &format!("{label} 已使用 {:.0}%", rule.percent_used)) {
                *sent = true;
                self.dirty = true;
            }
        }
    }

    fn quota(
        &mut self,
        config: &Config,
        items: Vec<Quota>,
        mut send: impl FnMut(&str, &str) -> bool,
    ) {
        for item in items {
            let key = (
                item.provider,
                item.key.0.clone(),
                item.key.1.clone(),
                item.key.2.clone(),
            );
            if let Some(old) = self.quotas.get(&key) {
                if old.observed > item.observed {
                    continue;
                }
                if config.quota_alerts_enabled {
                    if let Some((title, body)) =
                        item.transition(old, config.quota_reset_notify_enabled)
                    {
                        if !send(title, &body) {
                            continue;
                        }
                    }
                }
            }
            self.quotas.insert(key, item);
            self.quotas_dirty = true;
        }
    }

    pub(super) fn evaluate(
        &mut self,
        mode: &DataMode,
        prefs: &Preferences,
        snapshot: &DashboardSnapshot,
        extra: &SupplementalData,
    ) -> Result<(), String> {
        if matches!(mode, DataMode::Demo) {
            return Ok(());
        }
        if self
            .retry_after
            .is_some_and(|at| std::time::Instant::now() < at)
        {
            return Ok(());
        }
        let scope = finance::scope(mode);
        let Some(config) = extra
            .local_accounts
            .as_ref()
            .map(|settings| &settings.config)
            .or_else(|| prefs.accounts.get(&scope))
        else {
            return Ok(());
        };
        config.validate()?;
        let path = preferences::default_path()?.with_file_name(format!("alerts-{scope}.json"));
        let quota_path =
            preferences::default_path()?.with_file_name(format!("alerts-{scope}-quotas.json"));
        if self.path.as_ref() != Some(&path) {
            *self = Self::load(&path, &quota_path)?;
        }
        let mut failed = false;
        let mut notify = |title: &str, body: &str| {
            let ok = send_notification(title, body).is_ok();
            failed |= !ok;
            ok
        };
        if let Some(status) = &extra.budget_status {
            self.budgets(config, &status.rules, prefs.display.privacy, &mut notify);
        }
        self.quota(
            config,
            quotas(snapshot, config.quota_warning_percent),
            notify,
        );
        if self.dirty {
            preferences::save_json(&path, &self.budgets)?;
            self.dirty = false;
        }
        if self.quotas_dirty {
            let serialized: BTreeMap<String, QuotaMark> = self
                .quotas
                .iter()
                .map(|((p, s, pool, win), q)| {
                    (
                        format!("{p}\t{s}\t{pool}\t{win}"),
                        QuotaMark {
                            level: level_to_u8(q.level),
                            reset: q.reset,
                            remaining: q.remaining,
                            observed: q.observed,
                        },
                    )
                })
                .collect();
            preferences::save_json(&quota_path, &serialized)?;
            self.quotas_dirty = false;
        }
        if failed {
            self.retry_after = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
            Err("桌面通知发送失败，60 秒后重试".into())
        } else {
            self.retry_after = None;
            Ok(())
        }
    }

    fn load(path: &Path, quota_path: &Path) -> Result<Self, String> {
        let budgets = match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| "通知状态文件无效")?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(_) => return Err("无法读取通知状态".into()),
        };
        let mut quotas_map = HashMap::new();
        if let Ok(bytes) = std::fs::read(quota_path) {
            if let Ok(raw) = serde_json::from_slice::<BTreeMap<String, QuotaMark>>(&bytes) {
                for (k, m) in raw {
                    let parts: Vec<&str> = k.splitn(4, '\t').collect();
                    if parts.len() == 4 {
                        let provider: &'static str = match parts[0] {
                            "Codex" => "Codex",
                            "Antigravity" => "Antigravity",
                            _ => continue,
                        };
                        quotas_map.insert(
                            (
                                provider,
                                parts[1].to_owned(),
                                parts[2].to_owned(),
                                parts[3].to_owned(),
                            ),
                            Quota {
                                provider,
                                key: (
                                    parts[1].to_owned(),
                                    parts[2].to_owned(),
                                    parts[3].to_owned(),
                                ),
                                level: u8_to_level(m.level),
                                reset: m.reset,
                                remaining: m.remaining,
                                observed: m.observed,
                            },
                        );
                    }
                }
            }
        }
        Ok(Self {
            path: Some(path.into()),
            budgets,
            quotas: quotas_map,
            ..Default::default()
        })
    }
}

pub(super) fn send_test_notification() -> Result<(), String> {
    send_notification("TokenScope 测试通知", "桌面通知功能已就绪。")
}

#[cfg(windows)]
fn send_notification(title: &str, body: &str) -> Result<(), String> {
    use tauri_winrt_notification::{Duration, Toast};
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    const ID: &str = "dev.tokenscope.desktop.native";
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(format!(r"Software\Classes\AppUserModelId\{ID}"))
        .map_err(|_| "无法注册系统通知")?;
    key.set_value("DisplayName", &"TokenScope")
        .map_err(|_| "通知名称设置失败")?;
    Toast::new(ID)
        .title(title)
        .text1(body)
        .duration(Duration::Short)
        .show()
        .map_err(|_| "通知发送失败".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{DemoSource, OverviewSource, RangeSelection};

    #[test]
    fn budget_marks_retry_failed_notifications_and_advance_with_periods() {
        let mut state = Alerts::default();
        let config = Config::get(&DataMode::Demo, &Preferences::default());
        let mut data = DemoSource::new()
            .load_supplemental(&RangeSelection::today())
            .unwrap()
            .budget_status
            .unwrap();
        let mut sent = Vec::new();
        state.budgets(&config, &data.rules, true, |_, _| false);
        for _ in 0..2 {
            state.budgets(&config, &data.rules, true, |_, body| {
                sent.push(body.to_owned());
                true
            });
        }
        assert_eq!(sent.len(), 2);
        assert!(sent.iter().all(|body| body.starts_with("本机预算")));
        data.rules[1].period_key = "next".into();
        state.budgets(&config, &data.rules, true, |_, body| {
            sent.push(body.to_owned());
            true
        });
        assert_eq!(sent.len(), 3);
    }

    #[test]
    fn initial_quota_is_silent_missing_differs_from_zero_and_old_values_do_not_overwrite() {
        let mut alerts = Alerts::default();
        let mut sent = Vec::new();
        for (stamp, value) in [
            (1, Some(4100)),
            (2, Some(1000)),
            (3, None),
            (4, Some(0)),
            (2, Some(9900)),
            (5, Some(8200)),
        ] {
            alerts.quota(
                &Config::default(),
                vec![Quota {
                    provider: "Codex",
                    key: ("local".into(), "default".into(), "300".into()),
                    level: level(value, 20),
                    observed: stamp,
                    remaining: value,
                    reset: None,
                }],
                |title, _| {
                    sent.push(title.to_owned());
                    true
                },
            );
        }
        assert_eq!(
            sent,
            vec![
                "TokenScope 配额预警",
                "TokenScope 配额已耗尽",
                "TokenScope 配额已重置"
            ]
        );
    }
}
