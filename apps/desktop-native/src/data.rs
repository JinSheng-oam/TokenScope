use std::fmt;
use std::path::{Path, PathBuf};

use chrono::{Local, NaiveDate};
use serde::{Deserialize, Serialize};
use tokenscope_local_store::{DashboardSnapshot, LocalStore};

use crate::fixture;

pub const HEATMAP_CUSTOM_DAYS_MIN: i64 = 7;
pub const HEATMAP_CUSTOM_DAYS_MAX: i64 = 730;
pub const HEATMAP_CUSTOM_DAYS_DEFAULT: i64 = 90;

pub fn clamp_heatmap_custom_days(days: i64) -> i64 {
    days.clamp(HEATMAP_CUSTOM_DAYS_MIN, HEATMAP_CUSTOM_DAYS_MAX)
}

pub fn heatmap_custom_window(today: NaiveDate, requested_days: i64) -> (NaiveDate, NaiveDate) {
    let days = clamp_heatmap_custom_days(requested_days);
    (today - chrono::Duration::days(days - 1), today)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RangePreset {
    Today,
    SevenDays,
    ThirtyDays,
    All,
    Custom,
}

impl RangePreset {
    pub fn as_api_str(self) -> &'static str {
        match self {
            Self::Today => "today",
            Self::SevenDays => "7d",
            Self::ThirtyDays => "30d",
            Self::All => "all",
            Self::Custom => "custom",
        }
    }

    pub fn from_api_str(value: &str) -> Result<Self, String> {
        match value {
            "today" => Ok(Self::Today),
            "7d" => Ok(Self::SevenDays),
            "30d" => Ok(Self::ThirtyDays),
            "all" => Ok(Self::All),
            "custom" => Ok(Self::Custom),
            other => Err(format!("不支持的统计范围：{other}")),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Today => "今天",
            Self::SevenDays => "7 天",
            Self::ThirtyDays => "30 天",
            Self::All => "全部",
            Self::Custom => "自定义",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RangeSelection {
    pub preset: RangePreset,
    pub start_date: Option<NaiveDate>,
    pub end_date: Option<NaiveDate>,
}

impl RangeSelection {
    pub fn today() -> Self {
        Self::preset(RangePreset::Today)
    }

    pub fn preset(preset: RangePreset) -> Self {
        Self {
            preset,
            start_date: None,
            end_date: None,
        }
    }

    pub fn custom(start_date: NaiveDate, end_date: NaiveDate) -> Result<Self, String> {
        let selection = Self {
            preset: RangePreset::Custom,
            start_date: Some(start_date),
            end_date: Some(end_date),
        };
        selection.validate()?;
        Ok(selection)
    }

    pub fn from_ui(range: &str, custom_start: &str, custom_end: &str) -> Result<Self, String> {
        let preset = RangePreset::from_api_str(range)?;
        if preset != RangePreset::Custom {
            return Ok(Self::preset(preset));
        }
        let start = parse_strict_iso_date(custom_start)?;
        let end = parse_strict_iso_date(custom_end)?;
        Self::custom(start, end)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.preset != RangePreset::Custom {
            if self.start_date.is_some() || self.end_date.is_some() {
                return Err("预设范围不接受自定义日期".to_owned());
            }
            return Ok(());
        }
        let start = self
            .start_date
            .ok_or_else(|| "自定义范围缺少开始日期".to_owned())?;
        let end = self
            .end_date
            .ok_or_else(|| "自定义范围缺少结束日期".to_owned())?;
        if end < start {
            return Err("开始日期不能晚于结束日期".to_owned());
        }
        let days = (end - start).num_days() + 1;
        if !(1..=93).contains(&days) {
            return Err("自定义范围必须包含 1 到 93 个自然日".to_owned());
        }
        Ok(())
    }

    pub fn api_range(&self) -> &'static str {
        self.preset.as_api_str()
    }

    pub fn custom_strings(&self) -> (Option<String>, Option<String>) {
        if self.preset != RangePreset::Custom {
            return (None, None);
        }
        (
            self.start_date
                .map(|date| date.format("%Y-%m-%d").to_string()),
            self.end_date
                .map(|date| date.format("%Y-%m-%d").to_string()),
        )
    }

    pub fn request_key(&self) -> String {
        let (start, end) = self.custom_strings();
        format!(
            "{}|{}|{}|0",
            self.preset.as_api_str(),
            start.unwrap_or_default(),
            end.unwrap_or_default()
        )
    }

    pub fn window(&self, today: NaiveDate) -> Result<(NaiveDate, NaiveDate), String> {
        self.validate()?;
        let start = match self.preset {
            RangePreset::Today => today,
            RangePreset::SevenDays => today - chrono::Duration::days(6),
            RangePreset::ThirtyDays => today - chrono::Duration::days(29),
            RangePreset::All => today - chrono::Duration::days(39),
            RangePreset::Custom => self.start_date.expect("validated custom start"),
        };
        let end = match self.preset {
            RangePreset::Custom => self.end_date.expect("validated custom end"),
            _ => today,
        };
        Ok((start, end))
    }

    pub fn label(&self) -> String {
        match self.preset {
            RangePreset::Custom => match (self.start_date, self.end_date) {
                (Some(start), Some(end)) => {
                    format!("{} 至 {}", start.format("%Y-%m-%d"), end.format("%Y-%m-%d"))
                }
                _ => "自定义".to_owned(),
            },
            other => other.label().to_owned(),
        }
    }
}

pub fn parse_strict_iso_date(value: &str) -> Result<NaiveDate, String> {
    let bytes = value.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes
            .iter()
            .enumerate()
            .any(|(index, byte)| index != 4 && index != 7 && !byte.is_ascii_digit())
    {
        return Err(format!("日期必须为 YYYY-MM-DD：{value}"));
    }
    let date =
        NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| format!("无效日期：{value}"))?;
    if date.format("%Y-%m-%d").to_string() != value {
        return Err(format!("无效日期：{value}"));
    }
    Ok(date)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BudgetRuleStatus {
    pub rule_id: String,
    pub label: String,
    pub tool_id: Option<String>,
    pub period: String,
    pub period_key: String,
    pub period_start_date: Option<String>,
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
pub struct BudgetStatusSnapshot {
    pub generated_at_ms: i64,
    pub time_zone: String,
    pub rules: Vec<BudgetRuleStatus>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionPlan {
    pub id: String,
    #[serde(alias = "tool_id")]
    pub tool_id: Option<String>,
    #[serde(alias = "plan_name")]
    pub plan_name: String,
    #[serde(alias = "monthly_price_microusd")]
    pub monthly_price_microusd: i64,
    #[serde(alias = "billing_day")]
    pub billing_day: Option<u32>,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActivityState {
    Generating,
    Recent,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutputSpeedView {
    pub output_tokens: u64,
    pub generation_ms: u64,
    pub completed_at_ms: i64,
    pub kind: String,
    pub request_count: Option<u32>,
    pub ttft_ms: Option<u64>,
}

impl OutputSpeedView {
    pub fn tokens_per_second(&self) -> Option<f64> {
        (self.generation_ms > 0)
            .then(|| self.output_tokens as f64 / (self.generation_ms as f64 / 1000.0))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionActivityView {
    pub tool_id: String,
    pub session_id: String,
    pub state: ActivityState,
    pub observed_at_ms: i64,
    pub display_name: Option<String>,
    pub model_id: Option<String>,
    pub output_speed: Option<OutputSpeedView>,
}

#[derive(Clone, Debug, Default)]
pub struct SupplementalAvailability {
    pub session_activity: bool,
    pub budgets: bool,
    pub subscriptions: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SupplementalData {
    pub(crate) local_accounts: Option<crate::local_accounts::Accounts>,
    pub availability: SupplementalAvailability,
    pub session_activity: Vec<SessionActivityView>,
    pub budget_status: Option<BudgetStatusSnapshot>,
    pub budget_error: Option<String>,
    pub subscription_plans: Vec<SubscriptionPlan>,
}

impl SupplementalData {
    pub fn with_speed_mode(&self, include_wait: bool) -> std::borrow::Cow<'_, Self> {
        if !include_wait {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut data = self.clone();
        for speed in data
            .session_activity
            .iter_mut()
            .filter_map(|item| item.output_speed.as_mut())
        {
            if !matches!(speed.kind.as_str(), "live_turn_est" | "request_est")
                && speed.generation_ms > 0
            {
                speed.generation_ms = speed
                    .generation_ms
                    .saturating_add(speed.ttft_ms.unwrap_or_default());
            }
        }
        std::borrow::Cow::Owned(data)
    }
}

#[derive(Clone, Debug)]
pub struct OverviewBundle {
    pub snapshot: DashboardSnapshot,
    pub heatmap_snapshot: DashboardSnapshot,
    pub supplemental: SupplementalData,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckSummary {
    pub mode: &'static str,
    pub rows: u64,
    pub checksum: &'static str,
}

pub trait OverviewSource: Send + Sync {
    fn mode_label(&self) -> &'static str;
    fn load_snapshot(&self, selection: &RangeSelection) -> Result<DashboardSnapshot, String>;
    fn load_heatmap(&self) -> Result<DashboardSnapshot, String>;
    fn load_supplemental(&self, selection: &RangeSelection) -> Result<SupplementalData, String>;
    fn revision(&self) -> Result<Option<(u64, u64)>, String> {
        Ok(None)
    }
    fn load(&self, selection: &RangeSelection) -> Result<OverviewBundle, String> {
        selection.validate()?;
        let snapshot = self.load_snapshot(selection)?;
        let heatmap_snapshot = self.load_heatmap()?;
        let supplemental = self.load_supplemental(selection)?;
        Ok(OverviewBundle {
            snapshot,
            heatmap_snapshot,
            supplemental,
        })
    }
    fn check(&self) -> Result<CheckSummary, String>;
}

#[derive(Clone, Debug)]
pub struct DemoSource {
    today: NaiveDate,
    now_ms: i64,
}

impl DemoSource {
    pub fn new() -> Self {
        let now = Local::now();
        Self {
            today: now.date_naive(),
            now_ms: now.timestamp_millis(),
        }
    }

    pub fn with_clock(today: NaiveDate, now_ms: i64) -> Self {
        Self { today, now_ms }
    }

    pub fn build_bundle(&self, selection: &RangeSelection) -> Result<OverviewBundle, String> {
        selection.validate()?;
        let snapshot = fixture::build_snapshot(selection, self.today, self.now_ms)?;
        let heatmap_snapshot = if selection.preset == RangePreset::All {
            snapshot.clone()
        } else {
            let all = RangeSelection::preset(RangePreset::All);
            fixture::build_snapshot(&all, self.today, self.now_ms)?
        };
        Ok(OverviewBundle {
            snapshot,
            heatmap_snapshot,
            supplemental: fixture::build_supplemental(selection, self.today, self.now_ms)?,
        })
    }
}

impl Default for DemoSource {
    fn default() -> Self {
        Self::new()
    }
}

impl OverviewSource for DemoSource {
    fn mode_label(&self) -> &'static str {
        "demo"
    }

    fn load_snapshot(&self, selection: &RangeSelection) -> Result<DashboardSnapshot, String> {
        selection.validate()?;
        fixture::build_snapshot(selection, self.today, self.now_ms)
    }

    fn load_heatmap(&self) -> Result<DashboardSnapshot, String> {
        let all = RangeSelection::preset(RangePreset::All);
        fixture::build_snapshot(&all, self.today, self.now_ms)
    }

    fn load_supplemental(&self, selection: &RangeSelection) -> Result<SupplementalData, String> {
        fixture::build_supplemental(selection, self.today, self.now_ms)
    }

    fn revision(&self) -> Result<Option<(u64, u64)>, String> {
        Ok(Some((42, 7)))
    }

    fn check(&self) -> Result<CheckSummary, String> {
        let all = RangeSelection::preset(RangePreset::All);
        let bundle = self.build_bundle(&all)?;
        validate_snapshot(&bundle.snapshot, &all)?;
        Ok(CheckSummary {
            mode: self.mode_label(),
            rows: snapshot_row_count(&bundle.snapshot),
            checksum: "ok",
        })
    }
}

#[derive(Clone, Debug)]
pub struct ReadOnlySource {
    path: PathBuf,
}

impl ReadOnlySource {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn open(&self) -> Result<LocalStore, String> {
        if !self.path.is_file() {
            return Err("指定的数据库文件不存在或不是普通文件".to_owned());
        }
        LocalStore::open_readonly(&self.path)
            .map_err(|error| format!("无法以只读方式打开数据库：{error}"))
    }

    fn query(store: &LocalStore, selection: &RangeSelection) -> Result<DashboardSnapshot, String> {
        let (start, end) = selection.custom_strings();
        store
            .dashboard_snapshot_for_range_with_details(
                selection.api_range(),
                0,
                start.as_deref(),
                end.as_deref(),
                false,
            )
            .map_err(|error| format!("查询总览快照失败：{error}"))
    }
}

impl OverviewSource for ReadOnlySource {
    fn mode_label(&self) -> &'static str {
        "read-only"
    }

    fn load_snapshot(&self, selection: &RangeSelection) -> Result<DashboardSnapshot, String> {
        selection.validate()?;
        let store = self.open()?;
        let snapshot = Self::query(&store, selection)?;
        validate_snapshot(&snapshot, selection)?;
        Ok(snapshot)
    }

    fn load_heatmap(&self) -> Result<DashboardSnapshot, String> {
        let all = RangeSelection::preset(RangePreset::All);
        let store = self.open()?;
        let snapshot = Self::query(&store, &all)?;
        validate_snapshot(&snapshot, &all)?;
        Ok(snapshot)
    }

    fn load_supplemental(&self, selection: &RangeSelection) -> Result<SupplementalData, String> {
        selection.validate()?;
        Ok(SupplementalData::default())
    }

    fn revision(&self) -> Result<Option<(u64, u64)>, String> {
        let store = self.open()?;
        store
            .dashboard_revisions()
            .map(Some)
            .map_err(|error| format!("探查数据版本失败：{error}"))
    }

    fn check(&self) -> Result<CheckSummary, String> {
        let all = RangeSelection::preset(RangePreset::All);
        let store = self.open()?;
        let snapshot = Self::query(&store, &all)?;
        validate_snapshot(&snapshot, &all)?;
        Ok(CheckSummary {
            mode: self.mode_label(),
            rows: snapshot_row_count(&snapshot),
            checksum: "ok",
        })
    }
}

pub fn snapshot_row_count(snapshot: &DashboardSnapshot) -> u64 {
    snapshot
        .local
        .record_count
        .saturating_add(snapshot.remote.record_count)
}

fn validate_totals(
    totals: &tokenscope_local_store::UsageTotals,
    label: &str,
) -> Result<(), String> {
    let parts = [
        totals.input_tokens,
        totals.cache_read_tokens,
        totals.cache_write_tokens,
        totals.output_tokens,
        totals.unclassified_tokens,
    ]
    .into_iter()
    .try_fold(0_u64, |sum, value| sum.checked_add(value))
    .ok_or_else(|| format!("{label} 的 Token 分项超出范围"))?;
    if parts != totals.total_tokens {
        return Err(format!("{label} 的总量与分项不一致"));
    }
    if totals.reasoning_tokens > totals.output_tokens {
        return Err(format!("{label} 的推理量大于输出量"));
    }
    let precision = totals
        .exact_records
        .checked_add(totals.aggregate_records)
        .and_then(|value| value.checked_add(totals.estimated_records))
        .and_then(|value| value.checked_add(totals.unknown_precision_records))
        .ok_or_else(|| format!("{label} 的精度记录数超出范围"))?;
    if precision != totals.record_count {
        return Err(format!("{label} 的精度记录数与记录总数不一致"));
    }
    let pricing = totals
        .priced_records
        .checked_add(totals.unpriced_records)
        .ok_or_else(|| format!("{label} 的计价记录数超出范围"))?;
    if pricing != totals.record_count {
        return Err(format!("{label} 的计价记录数与记录总数不一致"));
    }
    if totals.priced_records > 0 && totals.estimated_cost_microusd.is_none() {
        return Err(format!("{label} 缺少已计价记录的费用"));
    }
    if totals.priced_records == 0
        && totals.unpriced_records > 0
        && totals.estimated_cost_microusd.is_some()
    {
        return Err(format!("{label} 把未计价记录显示为零费用"));
    }
    Ok(())
}

fn validate_daily(day: &tokenscope_local_store::DailyUsage, label: &str) -> Result<(), String> {
    let parts = [
        day.input_tokens,
        day.cache_read_tokens,
        day.cache_write_tokens,
        day.output_tokens,
        day.unclassified_tokens,
    ]
    .into_iter()
    .try_fold(0_u64, |sum, value| sum.checked_add(value))
    .ok_or_else(|| format!("{label} 的日 Token 分项超出范围"))?;
    if parts != day.total_tokens {
        return Err(format!("{label} 的日总量与分项不一致"));
    }
    if day.priced_records.saturating_add(day.unpriced_records) != day.record_count {
        return Err(format!("{label} 的日计价记录数不一致"));
    }
    if day.priced_records > 0 && day.estimated_cost_microusd.is_none() {
        return Err(format!("{label} 的日费用缺失"));
    }
    Ok(())
}

pub fn validate_snapshot(
    snapshot: &DashboardSnapshot,
    selection: &RangeSelection,
) -> Result<(), String> {
    if snapshot.range != selection.api_range() {
        return Err("返回的统计范围与请求不一致".to_owned());
    }
    validate_totals(&snapshot.local, "本机汇总")?;
    let remote_as_usage = tokenscope_local_store::UsageTotals {
        total_tokens: snapshot.remote.total_tokens,
        input_tokens: snapshot.remote.input_tokens,
        cache_read_tokens: snapshot.remote.cache_read_tokens,
        cache_write_tokens: snapshot.remote.cache_write_tokens,
        output_tokens: snapshot.remote.output_tokens,
        unclassified_tokens: snapshot.remote.unclassified_tokens,
        reasoning_tokens: snapshot.remote.reasoning_tokens,
        reasoning_known_records: snapshot.remote.reasoning_known_records,
        record_count: snapshot.remote.record_count,
        estimated_cost_microusd: snapshot.remote.estimated_cost_microusd,
        estimated_cache_savings_microusd: snapshot.remote.estimated_cache_savings_microusd,
        priced_records: snapshot.remote.priced_records,
        unpriced_records: snapshot.remote.unpriced_records,
        exact_records: snapshot.remote.exact_records,
        aggregate_records: snapshot.remote.aggregate_records,
        estimated_records: snapshot.remote.estimated_records,
        unknown_precision_records: snapshot.remote.unknown_precision_records,
    };
    validate_totals(&remote_as_usage, "远端汇总")?;
    validate_totals(&snapshot.unassigned, "未归属汇总")?;
    validate_totals(&snapshot.account_global, "账号汇总")?;

    let mut remote_total = 0_u64;
    for device in &snapshot.remote_by_device {
        validate_totals(
            &tokenscope_local_store::UsageTotals {
                total_tokens: device.usage.total_tokens,
                input_tokens: device.usage.input_tokens,
                cache_read_tokens: device.usage.cache_read_tokens,
                cache_write_tokens: device.usage.cache_write_tokens,
                output_tokens: device.usage.output_tokens,
                unclassified_tokens: device.usage.unclassified_tokens,
                reasoning_tokens: device.usage.reasoning_tokens,
                reasoning_known_records: device.usage.reasoning_known_records,
                record_count: device.usage.record_count,
                estimated_cost_microusd: device.usage.estimated_cost_microusd,
                estimated_cache_savings_microusd: device.usage.estimated_cache_savings_microusd,
                priced_records: device.usage.priced_records,
                unpriced_records: device.usage.unpriced_records,
                exact_records: device.usage.exact_records,
                aggregate_records: device.usage.aggregate_records,
                estimated_records: device.usage.estimated_records,
                unknown_precision_records: device.usage.unknown_precision_records,
            },
            "远端设备汇总",
        )?;
        remote_total = remote_total
            .checked_add(device.usage.total_tokens)
            .ok_or_else(|| "远端设备总量超出范围".to_owned())?;
    }
    if remote_total != snapshot.remote.total_tokens {
        return Err("远端设备汇总与远端总量不一致".to_owned());
    }

    for day in &snapshot.daily {
        validate_daily(day, "本机日趋势")?;
    }
    for day in &snapshot.remote_daily {
        validate_daily(&day.usage, "远端日趋势")?;
    }
    Ok(())
}

pub fn check_source(mode: &DataMode) -> Result<CheckSummary, String> {
    match mode {
        DataMode::Demo => DemoSource::new().check(),
        DataMode::ReadOnly(path) => ReadOnlySource::new(path).check(),
        DataMode::Live(path) => ReadOnlySource::new(path)
            .check()
            .map(|summary| CheckSummary {
                mode: "live",
                ..summary
            }),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataMode {
    Demo,
    ReadOnly(PathBuf),
    Live(PathBuf),
}
impl DataMode {
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::Demo => "离线样例",
            Self::ReadOnly(_) => "只读数据",
            Self::Live(_) => "本机数据",
        }
    }
}

impl fmt::Display for DataMode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Demo => formatter.write_str("demo"),
            Self::Live(_) => formatter.write_str("live"),
            Self::ReadOnly(_) => formatter.write_str("read-only"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_custom_dates_cover_leap_day_and_reject_invalid_values() {
        assert!(parse_strict_iso_date("2024-02-29").is_ok());
        assert!(parse_strict_iso_date("2023-02-29").is_err());
        assert!(parse_strict_iso_date("2026-1-01").is_err());
        assert!(parse_strict_iso_date("2026/01/01").is_err());
        assert!(parse_strict_iso_date("2026-13-01").is_err());
    }

    #[test]
    fn custom_range_is_inclusive_and_limited_to_93_days() {
        let start = parse_strict_iso_date("2026-01-01").unwrap();
        let end_93 = parse_strict_iso_date("2026-04-03").unwrap();
        assert!(RangeSelection::custom(start, end_93).is_ok());
        let end_94 = parse_strict_iso_date("2026-04-04").unwrap();
        assert!(RangeSelection::custom(start, end_94).is_err());
        assert!(RangeSelection::custom(end_93, start).is_err());
    }

    #[test]
    fn heatmap_window_is_independent_and_clamps_to_730_days() {
        let today = parse_strict_iso_date("2026-12-31").unwrap();
        let (start, end) = heatmap_custom_window(today, 365);
        assert_eq!((end - start).num_days() + 1, 365);
        assert_eq!(end, today);
        assert_eq!(clamp_heatmap_custom_days(1), 7);
        assert_eq!(clamp_heatmap_custom_days(999), 730);
    }
}
