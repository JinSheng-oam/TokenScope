use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use chrono::{Datelike, Days, Duration, Local, LocalResult, Months, NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use tokenscope_local_store::{BudgetUsageTotals, DashboardSnapshot};

use crate::data::{
    BudgetRuleStatus, BudgetStatusSnapshot, CheckSummary, DataMode, DemoSource, OverviewSource,
    RangeSelection, ReadOnlySource, SubscriptionPlan, SupplementalData,
};
use crate::preferences::Preferences;

pub const TOOLS: [&str; 6] = [
    "",
    "codex",
    "claude",
    "antigravity",
    "deepseek-harness",
    "pi",
];
pub const PERIODS: [&str; 3] = ["daily", "weekly", "monthly"];

pub(crate) fn billing_cycle(today: NaiveDate, day: u8) -> Result<(NaiveDate, NaiveDate), String> {
    let month = today.with_day(1).ok_or("账期月份无效")?;
    let anchor = |month: NaiveDate| {
        let last = month.checked_add_months(Months::new(1))?.pred_opt()?;
        month.with_day(u32::from(day.clamp(1, 31)).min(last.day()))
    };
    let active = anchor(month).ok_or("账期起点无效")?;
    let (start, next) = if today >= active {
        (
            active,
            month
                .checked_add_months(Months::new(1))
                .and_then(anchor)
                .ok_or("账期终点无效")?,
        )
    } else {
        (
            month
                .checked_sub_months(Months::new(1))
                .and_then(anchor)
                .ok_or("账期起点无效")?,
            active,
        )
    };
    Ok((
        start,
        next.checked_sub_days(Days::new(1)).ok_or("账期终点无效")?,
    ))
}

pub fn scope(mode: &DataMode) -> String {
    use std::hash::{Hash, Hasher};
    match mode {
        DataMode::Demo => "demo".into(),
        DataMode::Live(_) => "live".into(),
        DataMode::ReadOnly(path) => {
            let mut hash = std::hash::DefaultHasher::new();
            path.hash(&mut hash);
            format!("local-{:016x}", hash.finish())
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: String,
    pub label: String,
    pub tool_id: Option<String>,
    pub period: String,
    pub limit_microusd: i64,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub quota_alerts_enabled: bool,
    pub quota_warning_percent: u8,
    pub quota_reset_notify_enabled: bool,
    pub budget_alerts_enabled: bool,
    pub rules: Vec<Rule>,
    pub plans: Vec<SubscriptionPlan>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            quota_alerts_enabled: true,
            quota_warning_percent: 20,
            quota_reset_notify_enabled: true,
            budget_alerts_enabled: true,
            rules: Vec::new(),
            plans: Vec::new(),
        }
    }
}

fn valid_name(text: &str) -> bool {
    !text.trim().is_empty() && text.chars().count() <= 64 && !text.chars().any(char::is_control)
}

impl Config {
    pub fn get(mode: &DataMode, prefs: &Preferences) -> Self {
        if let Some(config) = prefs.accounts.get(&scope(mode)) {
            return config.clone();
        }
        let mut config = Self::default();
        if matches!(mode, DataMode::Demo) {
            if let Ok(data) = DemoSource::new().load_supplemental(&RangeSelection::today()) {
                config.plans = data.subscription_plans;
                if let Some(status) = data.budget_status {
                    config.rules = status
                        .rules
                        .into_iter()
                        .map(|row| Rule {
                            id: row.rule_id,
                            label: row.label,
                            tool_id: row.tool_id,
                            period: row.period,
                            limit_microusd: row.limit_microusd,
                            enabled: row.enabled,
                        })
                        .collect();
                }
            }
        }
        config
    }

    pub fn validate(&self) -> Result<(), String> {
        if !(5..=50).contains(&self.quota_warning_percent) {
            return Err("额度预警阈值须在 5% 到 50% 之间".into());
        }
        if self.rules.len() > 32 {
            return Err("最多可添加 32 条预算规则".into());
        }
        let mut ids = HashSet::new();
        let valid_tool = |tool: &Option<String>| {
            tool.as_deref()
                .is_none_or(|value| TOOLS[1..].contains(&value))
        };
        for rule in &self.rules {
            if !valid_name(&rule.id)
                || !valid_name(&rule.label)
                || !ids.insert(&rule.id)
                || !valid_tool(&rule.tool_id)
                || !PERIODS.contains(&rule.period.as_str())
                || rule.limit_microusd <= 0
            {
                return Err("请检查预算名称、工具、周期和金额".into());
            }
        }
        ids.clear();
        for plan in &self.plans {
            if !valid_name(&plan.id)
                || !valid_name(&plan.plan_name)
                || !ids.insert(&plan.id)
                || !valid_tool(&plan.tool_id)
                || plan.monthly_price_microusd < 0
                || plan.billing_day.is_some_and(|day| !(1..=31).contains(&day))
            {
                return Err("请检查方案名称、工具、账单日和月费".into());
            }
        }
        Ok(())
    }
}

fn bounds(
    period: &str,
    today: NaiveDate,
    day: u8,
) -> Result<(NaiveDate, NaiveDate, String), String> {
    match period {
        "daily" => Ok((today, today, today.to_string())),
        "weekly" => {
            let start = today - Duration::days(i64::from(today.weekday().num_days_from_monday()));
            Ok((
                start,
                start + Duration::days(6),
                today.format("%G-W%V").to_string(),
            ))
        }
        "monthly" => {
            let (start, end) = billing_cycle(today, day)?;
            let key = if day == 1 {
                start.format("%Y-%m").to_string()
            } else {
                start.to_string()
            };
            Ok((start, end, key))
        }
        _ => Err("无效预算周期".into()),
    }
}

fn start_ms(date: NaiveDate, zone: Tz) -> Result<i64, String> {
    let midnight = date.and_hms_opt(0, 0, 0).ok_or("日期无效")?;
    for minutes in 0..=180 {
        match zone.from_local_datetime(&(midnight + Duration::minutes(minutes))) {
            LocalResult::Single(time) => return Ok(time.timestamp_millis()),
            LocalResult::Ambiguous(early, late) => return Ok(early.min(late).timestamp_millis()),
            LocalResult::None => {}
        }
    }
    Err("无法确定设备时区的日期边界".into())
}

fn calculate(
    config: &Config,
    day: u8,
    zone: Tz,
    now: i64,
    samples: &[BudgetRuleStatus],
    mut read: impl FnMut(NaiveDate, NaiveDate) -> Result<Vec<BudgetUsageTotals>, String>,
) -> Result<BudgetStatusSnapshot, String> {
    config.validate()?;
    let today = zone
        .timestamp_millis_opt(now)
        .single()
        .ok_or("设备时钟无效")?
        .date_naive();
    let mut cache = BTreeMap::new();
    let mut rules = Vec::with_capacity(config.rules.len());
    for rule in &config.rules {
        let (start, end, key) = bounds(&rule.period, today, day)?;
        if let std::collections::btree_map::Entry::Vacant(slot) = cache.entry(start) {
            slot.insert(read(start, today)?);
        }
        let mut spent = 0i64;
        let mut priced = 0u64;
        let mut unpriced = 0u64;
        for usage in &cache[&start] {
            if rule
                .tool_id
                .as_ref()
                .is_some_and(|tool| tool != &usage.tool_id)
            {
                continue;
            }
            spent = spent
                .checked_add(usage.spent_microusd)
                .ok_or("预算金额溢出")?;
            priced = priced
                .checked_add(usage.priced_records)
                .ok_or("已计价记录数溢出")?;
            unpriced = unpriced
                .checked_add(usage.unpriced_records)
                .ok_or("未计价记录数溢出")?;
        }
        // The three seeded scenarios demonstrate normal, warning and exceeded
        // states regardless of calendar date. Custom rules use the record totals.
        if let Some(sample) = samples.iter().find(|sample| {
            sample.rule_id == rule.id
                && sample.period == rule.period
                && sample.tool_id == rule.tool_id
        }) {
            spent = sample.spent_microusd;
            priced = sample.priced_records;
            unpriced = sample.unpriced_records;
        }
        let level = if spent >= rule.limit_microusd {
            "exceeded"
        } else if i128::from(spent) * 5 >= i128::from(rule.limit_microusd) * 4 {
            "warning"
        } else {
            "ok"
        };
        rules.push(BudgetRuleStatus {
            rule_id: rule.id.clone(),
            label: rule.label.clone(),
            period: rule.period.clone(),
            tool_id: rule.tool_id.clone(),
            period_key: key,
            period_start_date: Some(start.to_string()),
            period_end_date: Some(end.to_string()),
            spent_microusd: spent,
            limit_microusd: rule.limit_microusd,
            priced_records: priced,
            unpriced_records: unpriced,
            percent_used: spent as f64 * 100.0 / rule.limit_microusd as f64,
            alert_level: level.to_owned(),
            enabled: rule.enabled,
        });
    }
    Ok(BudgetStatusSnapshot {
        generated_at_ms: now,
        time_zone: zone.name().to_owned(),
        rules,
    })
}

pub(super) fn status(
    mode: &DataMode,
    config: &Config,
    day: u8,
) -> Result<BudgetStatusSnapshot, String> {
    let now = Utc::now().timestamp_millis();
    match mode {
        DataMode::ReadOnly(path) | DataMode::Live(path) => {
            let store = ReadOnlySource::new(path).open()?;
            let identity = store.identity().map_err(|_| "无法读取设备标识")?;
            let zone = identity
                .as_ref()
                .and_then(|record| record.time_zone.parse::<Tz>().ok())
                .or_else(|| iana_time_zone::get_timezone().ok()?.parse::<Tz>().ok())
                .ok_or("无法确定统计时区")?;
            let owner = identity
                .as_ref()
                .map(|record| record.device_id.as_str())
                .unwrap_or_default();
            calculate(config, day, zone, now, &[], |start, today| {
                let until =
                    start_ms(today.succ_opt().ok_or("日期越界")?, zone)?.min(now.saturating_add(1));
                store
                    .budget_usage_by_tool(owner, start_ms(start, zone)?, until)
                    .map_err(|_| "预算用量读取失败".into())
            })
        }
        DataMode::Demo => {
            let zone = iana_time_zone::get_timezone()
                .ok()
                .and_then(|name| name.parse::<Tz>().ok())
                .unwrap_or(chrono_tz::UTC);
            let samples = DemoSource::with_clock(Local::now().date_naive(), now)
                .load_supplemental(&RangeSelection::today())?
                .budget_status
                .map(|status| status.rules)
                .unwrap_or_default();
            calculate(config, day, zone, now, &samples, |start, today| {
                Ok(crate::fixture::budget_usage(
                    (today - start).num_days() as usize + 1,
                ))
            })
        }
    }
}

struct ConfiguredSource {
    base: Box<dyn OverviewSource>,
    mode: DataMode,
    config: Config,
    day: u8,
}

pub fn source(mode: &DataMode, prefs: &Preferences) -> Arc<dyn OverviewSource> {
    let base: Box<dyn OverviewSource> = match mode {
        DataMode::Demo => Box::new(DemoSource::new()),
        DataMode::ReadOnly(path) | DataMode::Live(path) => Box::new(ReadOnlySource::new(path)),
    };
    Arc::new(ConfiguredSource {
        base,
        mode: mode.clone(),
        config: Config::get(mode, prefs),
        day: prefs.display.billing_day,
    })
}

impl OverviewSource for ConfiguredSource {
    fn mode_label(&self) -> &'static str {
        self.mode.label()
    }
    fn load_snapshot(&self, selection: &RangeSelection) -> Result<DashboardSnapshot, String> {
        self.base.load_snapshot(selection)
    }
    fn load_heatmap(&self) -> Result<DashboardSnapshot, String> {
        self.base.load_heatmap()
    }
    fn check(&self) -> Result<CheckSummary, String> {
        self.base.check()
    }
    fn revision(&self) -> Result<Option<(u64, u64)>, String> {
        self.base.revision()
    }
    fn load_supplemental(&self, selection: &RangeSelection) -> Result<SupplementalData, String> {
        let mut data = self.base.load_supplemental(selection)?;
        if let DataMode::Live(db) = &self.mode {
            match crate::local_accounts::read(db) {
                Ok(settings) => data.local_accounts = Some(settings),
                Err(error) => {
                    data.budget_error = Some(error);
                    return Ok(data);
                }
            }
        }
        let (config, day) = data
            .local_accounts
            .as_ref()
            .map_or((&self.config, self.day), |state| (&state.config, state.day));
        data.subscription_plans = config.plans.clone();
        data.availability.subscriptions = true;
        data.availability.budgets = true;
        data.budget_status = match status(&self.mode, config, day) {
            Ok(snapshot) => Some(snapshot),
            Err(error) => {
                data.budget_error = Some(error);
                None
            }
        };
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_follow_local_calendar_across_year_short_month_and_dst() {
        let day = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        let (start, end, key) = bounds("weekly", day, 1).unwrap();
        assert_eq!(
            (
                start.to_string().as_str(),
                end.to_string().as_str(),
                key.as_str()
            ),
            ("2026-12-28", "2027-01-03", "2026-W53")
        );
        let leap = NaiveDate::from_ymd_opt(2024, 2, 29).unwrap();
        assert_eq!(
            bounds("monthly", leap, 31).unwrap().1.to_string(),
            "2024-03-30"
        );
        let zone = chrono_tz::America::New_York;
        let spring = NaiveDate::from_ymd_opt(2026, 3, 8).unwrap();
        assert_eq!(
            start_ms(spring.succ_opt().unwrap(), zone).unwrap() - start_ms(spring, zone).unwrap(),
            23 * 3_600_000
        );
        let autumn = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        assert_eq!(
            start_ms(autumn.succ_opt().unwrap(), zone).unwrap() - start_ms(autumn, zone).unwrap(),
            25 * 3_600_000
        );
    }

    #[test]
    fn demo_rules_recompute_thresholds_and_keep_mixed_record_counts() {
        let mut config = Config::get(&DataMode::Demo, &Preferences::default());
        let snapshot = status(&DataMode::Demo, &config, 1).unwrap();
        assert_eq!(
            snapshot
                .rules
                .iter()
                .map(|r| r.percent_used)
                .collect::<Vec<_>>(),
            [45., 95., 120.]
        );
        config.rules[0].limit_microusd = 5_000_000;
        assert_eq!(
            status(&DataMode::Demo, &config, 1).unwrap().rules[0].alert_level,
            "warning"
        );
        let usage = crate::fixture::budget_usage(287);
        assert!(usage
            .iter()
            .any(|u| u.unpriced_records > 0 && u.priced_records > 0));
    }

    #[test]
    fn scope_limits_and_unpriced_records_are_independent_of_global_spend() {
        let mut config = Config::get(&DataMode::Demo, &Preferences::default());
        for rule in &mut config.rules {
            rule.period = "daily".into();
            rule.limit_microusd = 100;
        }
        let mut reads = 0;
        let results = calculate(
            &config,
            1,
            chrono_tz::UTC,
            1_700_000_000_000,
            &[],
            |_, _| {
                reads += 1;
                Ok(vec![
                    BudgetUsageTotals {
                        tool_id: "codex".into(),
                        spent_microusd: 80,
                        priced_records: 1,
                        unpriced_records: 2,
                    },
                    BudgetUsageTotals {
                        tool_id: "claude".into(),
                        spent_microusd: 20,
                        priced_records: 1,
                        unpriced_records: 4,
                    },
                ])
            },
        )
        .unwrap();
        assert_eq!(reads, 1);
        assert_eq!(results.rules[0].alert_level, "warning");
        assert_eq!(results.rules[1].alert_level, "exceeded");
        assert_eq!(results.rules[1].unpriced_records, 6);
        assert_eq!(results.rules[2].alert_level, "ok");
        config.rules.push(config.rules[0].clone());
        assert!(config.validate().is_err());
    }
}
