use slint::{ComponentHandle, SharedString};
use std::cell::RefCell;
use std::rc::Rc;

use super::analysis::model;
use super::settings::{decimal, fixed_decimal};
use super::{Controller, RuntimeState};
use crate::data::SubscriptionPlan;
use crate::finance::{self, Config, Rule, PERIODS, TOOLS};
use crate::format::{format_cost, format_tool_label, DisplayCurrency};
use crate::preferences;
use crate::{AccountRow, Accounts, AppWindow};

const PERIOD_LABELS: [&str; 3] = ["每日", "每周", "每月"];
const PRESETS: [(&str, &str, i64); 4] = [
    ("Claude Pro", "claude", 20_000_000),
    ("Claude Max", "claude", 100_000_000),
    ("ChatGPT Plus", "codex", 20_000_000),
    ("ChatGPT Pro", "codex", 200_000_000),
];

fn tool_label(tool: Option<&str>) -> SharedString {
    tool.map(format_tool_label).unwrap_or("全局").into()
}

fn tool_index(tool: Option<&str>) -> i32 {
    TOOLS
        .iter()
        .position(|item| *item == tool.unwrap_or_default())
        .unwrap_or_default() as i32
}

fn period_index(period: &str) -> usize {
    PERIODS
        .iter()
        .position(|item| *item == period)
        .unwrap_or_default()
}

fn display_amount(value: i64, currency: DisplayCurrency) -> String {
    let scaled = (i128::from(value) * i128::from(currency.rate_millionths) + 500_000) / 1_000_000;
    decimal(scaled.clamp(0, i128::from(u64::MAX)) as u64, 6)
}

fn parse_amount(text: &str, currency: DisplayCurrency) -> Result<i64, String> {
    let input =
        fixed_decimal(text, 6, i64::MAX as u64).ok_or("请输入有效金额，最多保留六位小数")?;
    let rate = u128::from(currency.rate_millionths);
    let micros = (u128::from(input) * 1_000_000 + rate / 2) / rate;
    i64::try_from(micros.max(u128::from(input != 0))).map_err(|_| "金额超出范围".into())
}

fn reset(ui: &Accounts<'_>) {
    ui.set_editing(false);
    ui.set_error(Default::default());
    ui.set_confirm(Default::default());
    ui.set_key(Default::default());
    ui.set_name(Default::default());
    ui.set_amount(Default::default());
    ui.set_enabled(true);
    ui.set_period(2);
    ui.set_day(0);
    ui.set_tool(0);
}

pub(super) fn install(window: &AppWindow, state: &Rc<RefCell<RuntimeState>>) {
    let ui = window.global::<Accounts>();
    ui.set_tools(model(
        TOOLS
            .iter()
            .map(|item| tool_label((!item.is_empty()).then_some(*item)))
            .collect(),
    ));
    ui.set_days(model(
        (0..=31)
            .map(|day| {
                if day == 0 {
                    "跟随全局账单日".into()
                } else {
                    format!("每月 {day} 日").into()
                }
            })
            .collect(),
    ));
    let shared = Rc::clone(state);
    let weak = window.as_weak();
    ui.on_command(move |action, key, plan| {
        let Some(window) = weak.upgrade() else { return };
        let mut state = shared.borrow_mut();
        if let Err(error) = state.account_action(&window, action.as_str(), key.as_str(), plan) {
            window.global::<Accounts>().set_error(error.into());
        }
    });
    let shared = Rc::clone(state);
    let weak = window.as_weak();
    ui.on_setting(move |key, enabled| {
        let Some(window) = weak.upgrade() else { return };
        let mut state = shared.borrow_mut();
        let ui = window.global::<Accounts>();
        let mut config = state.account_config();
        match key.as_str() {
            "low" => config.quota_alerts_enabled = enabled,
            "reset" => config.quota_reset_notify_enabled = enabled,
            "exceeded" => config.budget_alerts_enabled = enabled,
            "threshold" => {
                config.quota_warning_percent = ui.get_threshold().trim().parse().unwrap_or_default()
            }
            _ => return,
        }
        match state.store_accounts(&window, config, false) {
            Ok(()) if state.account_save.is_some() => {}
            Ok(()) => state.show_toast(&window, "已保存通知设置", 0),
            Err(message) => {
                state.sync_accounts(&window);
                state.show_toast(&window, &message, 2);
            }
        }
    });
    state.borrow().sync_accounts(window);
}

impl RuntimeState {
    fn connected_accounts(&self) -> Option<&crate::local_accounts::Accounts> {
        self.current
            .as_ref()?
            .data
            .supplemental
            .local_accounts
            .as_ref()
    }
    fn account_config(&self) -> Config {
        self.connected_accounts()
            .map(|data| data.config.clone())
            .unwrap_or_else(|| Config::get(&self.mode, &self.preferences))
    }
    pub(super) fn billing_day(&self) -> u8 {
        self.connected_accounts()
            .map_or(self.preferences.display.billing_day, |data| data.day)
    }
    pub(super) fn save_live_day(&mut self, day: u8) -> Result<(), String> {
        self.save_connected(self.account_config(), day)
    }
    fn save_connected(&mut self, config: Config, day: u8) -> Result<(), String> {
        if self.account_save.is_some() {
            return Err("正在保存本机配置".into());
        }
        let crate::data::DataMode::Live(db) = self.mode.clone() else {
            return Err("请先连接本机".into());
        };
        let expected = self
            .connected_accounts()
            .cloned()
            .ok_or("请先加载有效的本机预算与订阅配置")?;
        let next = crate::local_accounts::Accounts { config, day };
        self.account_save = Some(super::jobs::spawn(move || {
            crate::local_accounts::save(&db, &expected, &next)?;
            Ok(next)
        })?);
        Ok(())
    }
    pub(super) fn poll_account_save(&mut self, window: &AppWindow) {
        let Some(result) = super::jobs::receive(&mut self.account_save) else {
            return;
        };
        match result {
            Ok(next) => {
                if let Some(current) = &mut self.current {
                    current.data.supplemental.local_accounts = Some(next);
                }
                self.reset_accounts(window);
                self.sync_settings(window);
                self.reload_accounts(window);
                self.show_toast(window, "已保存本机配置", 0);
            }
            Err(error) => {
                self.sync_settings(window);
                self.sync_accounts(window);
                self.show_toast(window, &error, 2);
            }
        }
    }
    pub(super) fn reset_accounts(&self, window: &AppWindow) {
        reset(&window.global::<Accounts>());
        self.sync_accounts(window);
    }

    pub(super) fn sync_accounts(&self, window: &AppWindow) {
        let ui = window.global::<Accounts>();
        let config = self.account_config();
        let currency = self.settings.display_currency();
        let private = self.preferences.display.privacy;
        let today = chrono::Local::now().date_naive();
        if let Ok((first, last)) = finance::billing_cycle(today, self.billing_day()) {
            ui.set_cycle(
                format!(
                    "当前全局周期 {} ～ {}（余 {} 天）",
                    first.format("%m-%d"),
                    last.format("%m-%d"),
                    (last - today).num_days()
                )
                .into(),
            );
        }
        ui.set_presets(model(
            PRESETS
                .iter()
                .map(|(label, _, amount)| {
                    format!("{label} ({}/月)", format_cost(Some(*amount), currency)).into()
                })
                .collect(),
        ));
        let data = self.current.as_ref().map(|item| &item.data.supplemental);
        let status = data.and_then(|item| item.budget_status.as_ref());
        ui.set_currency(
            if self.settings.currency_cny {
                "CNY"
            } else {
                "USD"
            }
            .into(),
        );
        ui.set_threshold(config.quota_warning_percent.to_string().into());
        ui.set_low(config.quota_alerts_enabled);
        ui.set_reset(config.quota_reset_notify_enabled);
        ui.set_exceeded(config.budget_alerts_enabled);
        ui.set_notice(
            data.and_then(|item| item.budget_error.as_deref())
                .unwrap_or_default()
                .into(),
        );
        ui.set_budgets(model(
            config
                .rules
                .iter()
                .enumerate()
                .map(|(index, rule)| {
                    let row = status.and_then(|value| {
                        value.rules.iter().find(|item| {
                            item.rule_id == rule.id
                                && item.limit_microusd == rule.limit_microusd
                                && item.period == rule.period
                                && item.tool_id == rule.tool_id
                        })
                    });
                    let mut result = AccountRow {
                        name: if private {
                            format!("预算 {}", index + 1).into()
                        } else {
                            rule.label.as_str().into()
                        },
                        key: rule.id.as_str().into(),
                        enabled: rule.enabled,
                        tool: tool_label(rule.tool_id.as_deref()),
                        period: PERIOD_LABELS[period_index(&rule.period)].into(),
                        amount: format!(
                            "上限 {}",
                            format_cost(Some(rule.limit_microusd), currency)
                        )
                        .into(),
                        status: if rule.enabled {
                            "待统计"
                        } else {
                            "已停用"
                        }
                        .into(),
                        ..Default::default()
                    };
                    if let Some(item) = row.filter(|_| rule.enabled) {
                        result.fraction = (item.percent_used / 100.0).clamp(0.0, 1.0) as f32;
                        result.tone = match item.alert_level.as_str() {
                            "warning" => 2,
                            "exceeded" => 3,
                            _ => 1,
                        };
                        result.status = format!(
                            "已用 {} · {:.1}%",
                            format_cost(Some(item.spent_microusd), currency),
                            item.percent_used
                        )
                        .into();
                        result.note = format!(
                            "{} 至 {} · 已计价 {} 条 · 未计价 {} 条",
                            item.period_start_date.as_deref().unwrap_or("—"),
                            item.period_end_date.as_deref().unwrap_or("—"),
                            item.priced_records,
                            item.unpriced_records
                        )
                        .into();
                    }
                    result
                })
                .collect(),
        ));
        ui.set_subscriptions(model(
            config
                .plans
                .iter()
                .enumerate()
                .map(|(index, plan)| AccountRow {
                    key: plan.id.as_str().into(),
                    enabled: plan.enabled,
                    name: if private {
                        format!("订阅 {}", index + 1).into()
                    } else {
                        plan.plan_name.as_str().into()
                    },
                    tool: tool_label(plan.tool_id.as_deref()),
                    period: plan
                        .billing_day
                        .map_or_else(|| "跟随全局".into(), |day| format!("每月 {day} 日").into()),
                    amount: format!(
                        "{} / 月",
                        format_cost(Some(plan.monthly_price_microusd), currency)
                    )
                    .into(),
                    ..Default::default()
                })
                .collect(),
        ));
    }

    fn store_accounts(
        &mut self,
        window: &AppWindow,
        config: Config,
        reload: bool,
    ) -> Result<(), String> {
        config.validate()?;
        if matches!(self.mode, crate::data::DataMode::Live(_)) {
            return self.save_connected(config, self.billing_day());
        }
        let mut updated = self.preferences.clone();
        updated.accounts.insert(finance::scope(&self.mode), config);
        let path = self.preferences_path.as_ref().ok_or("未找到原生偏好目录")?;
        preferences::save_to_path(path, &updated)?;
        self.preferences = updated;
        if reload {
            self.reload_accounts(window);
        }
        self.sync_accounts(window);
        Ok(())
    }

    pub(super) fn reload_accounts(&mut self, window: &AppWindow) {
        self.controller = Controller::new(finance::source(&self.mode, &self.preferences));
        window.set_refreshing(false);
        self.refresh(window);
    }

    fn account_action(
        &mut self,
        window: &AppWindow,
        action: &str,
        key: &str,
        plan: bool,
    ) -> Result<(), String> {
        let ui = window.global::<Accounts>();
        if self.account_save.is_some() {
            return Err("正在保存本机配置".into());
        }
        let mut config = self.account_config();
        let currency = self.settings.display_currency();
        let existing_plan = config.plans.iter().position(|row| row.id == key);
        if action == "preset" {
            let index = key.parse::<usize>().map_err(|_| "未知预设")?;
            let (name, tool, amount) = PRESETS.get(index).ok_or("未知预设")?;
            reset(&ui);
            ui.set_plan(true);
            ui.set_editing(true);
            ui.set_name((*name).into());
            ui.set_tool(tool_index(Some(tool)));
            ui.set_amount(display_amount(*amount, currency).into());
            return Ok(());
        }
        let existing_rule = config.rules.iter().position(|row| row.id == key);
        if action == "cancel" {
            reset(&ui);
            return Ok(());
        }
        if !key.is_empty() && (if plan { existing_plan } else { existing_rule }).is_none() {
            return Err("当前记录已变更，请重新加载".into());
        }
        if action == "save" && (!ui.get_editing() || ui.get_key() != key || ui.get_plan() != plan) {
            return Err("请重新打开编辑表单".into());
        }
        if action == "delete"
            && (key.is_empty() || ui.get_confirm() != key || ui.get_plan() != plan)
        {
            return Err("请先确认删除".into());
        }
        ui.set_plan(plan);
        match action {
            "edit" => {
                reset(&ui);
                if self.preferences.display.privacy && !key.is_empty() {
                    return Err("请退出隐私模式后再编辑名称".into());
                }
                ui.set_editing(true);
                ui.set_key(key.into());
                if plan {
                    if let Some(index) = existing_plan {
                        let row = &config.plans[index];
                        ui.set_name(row.plan_name.as_str().into());
                        ui.set_tool(tool_index(row.tool_id.as_deref()));
                        ui.set_day(row.billing_day.unwrap_or_default() as i32);
                        ui.set_amount(display_amount(row.monthly_price_microusd, currency).into());
                        ui.set_enabled(row.enabled);
                    }
                } else if let Some(index) = existing_rule {
                    let row = &config.rules[index];
                    ui.set_name(row.label.as_str().into());
                    ui.set_tool(tool_index(row.tool_id.as_deref()));
                    ui.set_period(period_index(&row.period) as i32);
                    ui.set_amount(display_amount(row.limit_microusd, currency).into());
                    ui.set_enabled(row.enabled);
                }
                return Ok(());
            }
            "confirm" => {
                reset(&ui);
                ui.set_confirm(key.into());
                return Ok(());
            }
            "toggle" | "delete" => {
                if plan {
                    let index = existing_plan.ok_or("订阅方案不存在")?;
                    if action == "toggle" {
                        config.plans[index].enabled = !config.plans[index].enabled;
                    } else {
                        config.plans.remove(index);
                    }
                } else {
                    let index = existing_rule.ok_or("预算规则不存在")?;
                    if action == "toggle" {
                        config.rules[index].enabled = !config.rules[index].enabled;
                    } else {
                        config.rules.remove(index);
                    }
                }
            }
            "save" => {
                let name = ui.get_name().trim().to_owned();
                if name.is_empty() || name.chars().count() > 64 {
                    return Err("请输入 1 到 64 个字符的名称".into());
                }
                let amount = parse_amount(&ui.get_amount(), currency)?;
                let enabled = ui.get_enabled();
                let tool = TOOLS.get(ui.get_tool() as usize).ok_or("请选择工具")?;
                let tool_id = (!tool.is_empty()).then(|| tool.to_string());
                let id = if key.is_empty() {
                    format!(
                        "{}-{}",
                        if plan { "plan" } else { "rule" },
                        chrono::Utc::now().timestamp_micros()
                    )
                } else {
                    key.to_owned()
                };
                if plan {
                    let day = ui.get_day();
                    if !(0..=31).contains(&day) {
                        return Err("账单日须在 1 至 31 日之间".into());
                    }
                    let row = SubscriptionPlan {
                        id,
                        plan_name: name,
                        tool_id,
                        enabled,
                        monthly_price_microusd: amount,
                        billing_day: (day > 0).then_some(day as u32),
                    };
                    if let Some(index) = existing_plan {
                        config.plans[index] = row;
                    } else {
                        config.plans.push(row);
                    }
                } else {
                    if amount == 0 {
                        return Err("请输入大于零的预算金额".into());
                    }
                    let period = PERIODS
                        .get(ui.get_period() as usize)
                        .ok_or("请选择预算周期")?
                        .to_string();
                    let row = Rule {
                        id,
                        label: name,
                        enabled,
                        tool_id,
                        period,
                        limit_microusd: amount,
                    };
                    if let Some(index) = existing_rule {
                        config.rules[index] = row;
                    } else {
                        config.rules.push(row);
                    }
                }
            }
            _ => return Err("无效操作".into()),
        }
        self.store_accounts(window, config, true)?;
        if self.account_save.is_some() {
            return Ok(());
        }
        reset(&ui);
        self.show_toast(
            window,
            if plan {
                "已更新订阅方案"
            } else {
                "已更新预算规则"
            },
            0,
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn money_round_trip_preserves_microdollars_and_does_not_parse_nan() {
        let currency = DisplayCurrency {
            code: crate::format::CurrencyCode::Cny,
            rate_millionths: 7_250_000,
            decimal_places: 0,
        };
        for amount in [0, 1, 49_999_991, 20_000_000, 1_234_567_890] {
            assert_eq!(
                parse_amount(&display_amount(amount, currency), currency),
                Ok(amount)
            );
        }
        assert_eq!(parse_amount("14.5", currency), Ok(2_000_000));
        assert!(parse_amount("-1", currency).is_err());
    }
}
