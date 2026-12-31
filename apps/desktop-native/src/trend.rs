use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};
use tokenscope_local_store::DailyUsage;

use crate::data::{clamp_heatmap_custom_days, parse_strict_iso_date, HEATMAP_CUSTOM_DAYS_DEFAULT};
use crate::format::{
    format_compact_tokens, format_cost, format_number, format_ratio, DisplayCurrency,
};

pub const CURVE_PAD_LEFT: f64 = 48.0;
pub const CURVE_PAD_RIGHT: f64 = 16.0;
pub const CURVE_PAD_TOP: f64 = 18.0;
pub const CURVE_PAD_BOTTOM: f64 = 24.0;
pub const CURVE_PREFERRED_HEIGHT: f64 = 190.0;

pub const HEATMAP_LABEL_WIDTH: f64 = 24.0;
pub const HEATMAP_HEADER_HEIGHT: f64 = 18.0;
pub const HEATMAP_CELL_SIZE: f64 = 11.0;
pub const HEATMAP_GAP: f64 = 3.0;
pub const HEATMAP_STRIDE: f64 = HEATMAP_CELL_SIZE + HEATMAP_GAP;

pub const DEFAULT_TOOLTIP_FIELDS: [TooltipField; 3] = [
    TooltipField::Total,
    TooltipField::CacheRate,
    TooltipField::Cost,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TooltipField {
    Total,
    CacheRate,
    Cost,
    Input,
    Output,
    CacheRead,
    CacheWrite,
    Unclassified,
}

impl TooltipField {
    pub const ALL: [Self; 8] = [
        Self::Total,
        Self::CacheRate,
        Self::Cost,
        Self::Input,
        Self::Output,
        Self::CacheRead,
        Self::CacheWrite,
        Self::Unclassified,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Total => "total",
            Self::CacheRate => "cacheRate",
            Self::Cost => "cost",
            Self::Input => "input",
            Self::Output => "output",
            Self::CacheRead => "cacheRead",
            Self::CacheWrite => "cacheWrite",
            Self::Unclassified => "unclassified",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Total => "总量",
            Self::CacheRate => "缓存率",
            Self::Cost => "预计费用",
            Self::Input => "输入（未缓存）",
            Self::Output => "输出",
            Self::CacheRead => "缓存读取",
            Self::CacheWrite => "缓存写入",
            Self::Unclassified => "未分类",
        }
    }

    pub fn from_id(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.id() == value)
    }
}

pub fn normalize_tooltip_fields(
    fields: impl IntoIterator<Item = TooltipField>,
) -> Vec<TooltipField> {
    let requested = fields.into_iter().collect::<Vec<_>>();
    let normalized = TooltipField::ALL
        .into_iter()
        .filter(|field| requested.contains(field))
        .collect::<Vec<_>>();
    if normalized.is_empty() {
        DEFAULT_TOOLTIP_FIELDS.to_vec()
    } else {
        normalized
    }
}

pub fn parse_tooltip_fields(values: &[String]) -> Vec<TooltipField> {
    normalize_tooltip_fields(
        values
            .iter()
            .filter_map(|value| TooltipField::from_id(value)),
    )
}

pub fn toggle_tooltip_field(
    current: &[TooltipField],
    field: TooltipField,
    enabled: bool,
) -> Result<Vec<TooltipField>, String> {
    let normalized = normalize_tooltip_fields(current.iter().copied());
    let mut next = normalized
        .iter()
        .copied()
        .filter(|existing| *existing != field)
        .collect::<Vec<_>>();
    if enabled {
        next.push(field);
    } else if next.is_empty() {
        return Err("悬浮数据至少保留一项".to_owned());
    }
    Ok(normalize_tooltip_fields(next))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TooltipRow {
    pub field: TooltipField,
    pub label: &'static str,
    pub value: String,
}

pub fn daily_cache_rate(day: &DailyUsage) -> Option<f64> {
    let denominator = u128::from(day.input_tokens)
        + u128::from(day.cache_read_tokens)
        + u128::from(day.cache_write_tokens);
    (denominator > 0).then(|| day.cache_read_tokens as f64 / denominator as f64)
}

pub fn tooltip_value(day: &DailyUsage, field: TooltipField, currency: DisplayCurrency) -> String {
    match field {
        TooltipField::Total => format_number(day.total_tokens),
        TooltipField::CacheRate => format_ratio(daily_cache_rate(day)),
        TooltipField::Cost => {
            if day.record_count == 0 {
                "—".to_owned()
            } else if day.priced_records == 0 || day.estimated_cost_microusd.is_none() {
                "暂无价格数据".to_owned()
            } else {
                format_cost(day.estimated_cost_microusd, currency)
            }
        }
        TooltipField::Input => format_number(day.input_tokens),
        TooltipField::Output => format_number(day.output_tokens),
        TooltipField::CacheRead => format_number(day.cache_read_tokens),
        TooltipField::CacheWrite => format_number(day.cache_write_tokens),
        TooltipField::Unclassified => format_number(day.unclassified_tokens),
    }
}

pub fn tooltip_rows(
    day: &DailyUsage,
    fields: &[TooltipField],
    currency: DisplayCurrency,
) -> Vec<TooltipRow> {
    let fields = normalize_tooltip_fields(fields.iter().copied());
    TooltipField::ALL
        .into_iter()
        .filter(|field| fields.contains(field))
        .map(|field| TooltipRow {
            field,
            label: field.label(),
            value: tooltip_value(day, field, currency),
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeatmapRangeMode {
    All,
    #[serde(rename = "12w")]
    Weeks12,
    #[serde(rename = "26w")]
    Weeks26,
    #[serde(rename = "52w")]
    Weeks52,
    Custom,
}

impl HeatmapRangeMode {
    pub fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Weeks12 => "12w",
            Self::Weeks26 => "26w",
            Self::Weeks52 => "52w",
            Self::Custom => "custom",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Weeks12 => "近 12 周",
            Self::Weeks26 => "近半年",
            Self::Weeks52 => "近 1 年",
            Self::Custom => "自定义",
        }
    }

    pub fn from_id(value: &str) -> Option<Self> {
        match value {
            "all" => Some(Self::All),
            "12w" => Some(Self::Weeks12),
            "26w" => Some(Self::Weeks26),
            "52w" => Some(Self::Weeks52),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }
}

impl Default for HeatmapRangeMode {
    fn default() -> Self {
        Self::All
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeatmapThresholdMode {
    Auto,
    Custom,
}

impl Default for HeatmapThresholdMode {
    fn default() -> Self {
        Self::Auto
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeatmapColorScheme {
    Emerald,
    Indigo,
    Amber,
    Rose,
    Cyan,
    Custom,
}

impl HeatmapColorScheme {
    pub const PRESETS: [Self; 5] = [
        Self::Emerald,
        Self::Indigo,
        Self::Amber,
        Self::Rose,
        Self::Cyan,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Emerald => "emerald",
            Self::Indigo => "indigo",
            Self::Amber => "amber",
            Self::Rose => "rose",
            Self::Cyan => "cyan",
            Self::Custom => "custom",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Emerald => "翠绿",
            Self::Indigo => "靛蓝",
            Self::Amber => "琥珀",
            Self::Rose => "玫瑰",
            Self::Cyan => "青空",
            Self::Custom => "自定义",
        }
    }

    pub fn from_id(value: &str) -> Option<Self> {
        match value {
            "emerald" => Some(Self::Emerald),
            "indigo" => Some(Self::Indigo),
            "amber" => Some(Self::Amber),
            "rose" => Some(Self::Rose),
            "cyan" => Some(Self::Cyan),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }

    pub fn base_hex(self, custom_color: u32) -> u32 {
        match self {
            Self::Emerald => 0x10b981,
            Self::Indigo => 0x6366f1,
            Self::Amber => 0xf59e0b,
            Self::Rose => 0xf43f5e,
            Self::Cyan => 0x06b6d4,
            Self::Custom => custom_color,
        }
    }
}

impl Default for HeatmapColorScheme {
    fn default() -> Self {
        Self::Emerald
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HeatmapConfig {
    pub range: HeatmapRangeMode,
    pub custom_days: i64,
    pub threshold_mode: HeatmapThresholdMode,
    /// Absolute daily Token thresholds for levels 2, 3 and 4.
    pub custom_thresholds_tokens: [u64; 3],
    pub color_scheme: HeatmapColorScheme,
    pub custom_color: String,
}

impl Default for HeatmapConfig {
    fn default() -> Self {
        Self {
            range: HeatmapRangeMode::All,
            custom_days: HEATMAP_CUSTOM_DAYS_DEFAULT,
            threshold_mode: HeatmapThresholdMode::Auto,
            custom_thresholds_tokens: [5_000_000, 20_000_000, 60_000_000],
            color_scheme: HeatmapColorScheme::Emerald,
            custom_color: "#10b981".to_owned(),
        }
    }
}

pub fn parse_hex_color(value: &str) -> Option<u32> {
    let value = value.trim();
    let digits = value.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok()
}

pub fn normalize_heatmap_config(mut config: HeatmapConfig) -> HeatmapConfig {
    config.custom_days = clamp_heatmap_custom_days(config.custom_days);
    config.custom_thresholds_tokens = [
        config.custom_thresholds_tokens[0].max(1),
        config.custom_thresholds_tokens[1].max(1),
        config.custom_thresholds_tokens[2].max(1),
    ];
    config.custom_thresholds_tokens.sort_unstable();
    config.custom_color = parse_hex_color(&config.custom_color)
        .map(format_hex_color)
        .unwrap_or_else(|| HeatmapConfig::default().custom_color);
    config
}

pub fn format_hex_color(value: u32) -> String {
    format!("#{:06x}", value & 0x00ff_ffff)
}

pub fn parse_millions_to_tokens(value: &str) -> Result<u64, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("阈值不能为空".to_owned());
    }
    if value.starts_with('-') {
        return Err("阈值必须大于 0".to_owned());
    }
    let value = value.strip_prefix('+').unwrap_or(value);
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if whole.is_empty() && fraction.is_empty() {
        return Err("阈值格式无效".to_owned());
    }
    if !whole.bytes().all(|byte| byte.is_ascii_digit())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err("阈值必须是非负数字".to_owned());
    }
    let whole = if whole.is_empty() {
        0_u128
    } else {
        whole
            .parse::<u128>()
            .map_err(|_| "阈值超出范围".to_owned())?
    };
    let mut fraction_text = fraction.chars().take(6).collect::<String>();
    while fraction_text.len() < 6 {
        fraction_text.push('0');
    }
    let fraction = if fraction_text.is_empty() {
        0_u128
    } else {
        fraction_text
            .parse::<u128>()
            .map_err(|_| "阈值格式无效".to_owned())?
    };
    let tokens = whole
        .checked_mul(1_000_000)
        .and_then(|value| value.checked_add(fraction))
        .ok_or_else(|| "阈值超出范围".to_owned())?;
    if tokens == 0 {
        return Err("阈值必须大于 0".to_owned());
    }
    u64::try_from(tokens).map_err(|_| "阈值超出范围".to_owned())
}

pub fn format_tokens_as_millions(tokens: u64) -> String {
    let whole = tokens / 1_000_000;
    let fraction = tokens % 1_000_000;
    if fraction == 0 {
        return whole.to_string();
    }
    let fraction = format!("{fraction:06}");
    let fraction = fraction.trim_end_matches('0');
    format!("{whole}.{fraction}")
}

pub fn heatmap_palette_hex(config: &HeatmapConfig, background_hex: u32) -> [u32; 5] {
    let normalized = normalize_heatmap_config(config.clone());
    let custom = parse_hex_color(&normalized.custom_color).unwrap_or(0x10b981);
    let base = normalized.color_scheme.base_hex(custom);
    [
        background_hex,
        mix_rgb(background_hex, base, 24),
        mix_rgb(background_hex, base, 48),
        mix_rgb(background_hex, base, 74),
        base,
    ]
}

fn mix_rgb(background: u32, foreground: u32, foreground_percent: u32) -> u32 {
    let channel = |shift: u32| {
        let bg = (background >> shift) & 0xff;
        let fg = (foreground >> shift) & 0xff;
        (bg * (100 - foreground_percent) + fg * foreground_percent + 50) / 100
    };
    (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeatmapCellState {
    Padding,
    NoData,
    Zero,
    Active,
}

#[derive(Clone, Debug)]
pub struct HeatmapCell {
    pub col_index: usize,
    pub row_index: usize,
    pub date: NaiveDate,
    pub state: HeatmapCellState,
    pub level: u8,
    pub is_today: bool,
    pub usage: Option<DailyUsage>,
}

impl HeatmapCell {
    pub fn is_interactive(&self) -> bool {
        self.state != HeatmapCellState::Padding
    }

    pub fn is_actionable(&self) -> bool {
        self.usage
            .as_ref()
            .is_some_and(|day| day.total_tokens > 0 || day.record_count > 0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeatmapMonthHeader {
    pub col_index: usize,
    pub label: String,
    pub align_end: bool,
}

#[derive(Clone, Debug)]
pub struct HeatmapCalendar {
    pub week_count: usize,
    /// Column-major: `cells[col_index * 7 + row_index]`.
    pub cells: Vec<HeatmapCell>,
    pub month_headers: Vec<HeatmapMonthHeader>,
    pub active_days: usize,
    pub peak_date: Option<NaiveDate>,
    pub peak_tokens: u64,
    pub thresholds: [u64; 3],
    pub range_start: NaiveDate,
    pub range_end: NaiveDate,
}

pub fn weekday_label(date: NaiveDate) -> &'static str {
    match date.weekday() {
        Weekday::Mon => "周一",
        Weekday::Tue => "周二",
        Weekday::Wed => "周三",
        Weekday::Thu => "周四",
        Weekday::Fri => "周五",
        Weekday::Sat => "周六",
        Weekday::Sun => "周日",
    }
}

fn monday_of(date: NaiveDate) -> NaiveDate {
    date - Duration::days(i64::from(date.weekday().num_days_from_monday()))
}

fn round_share(value: u64, percent: u64) -> u64 {
    let rounded = (u128::from(value) * u128::from(percent) + 50) / 100;
    u64::try_from(rounded).unwrap_or(u64::MAX).max(1)
}

pub fn build_heatmap_calendar(
    daily: &[DailyUsage],
    anchor: NaiveDate,
    config: &HeatmapConfig,
) -> HeatmapCalendar {
    let config = normalize_heatmap_config(config.clone());
    let mut by_date = HashMap::<NaiveDate, DailyUsage>::new();
    for day in daily {
        let Ok(date) = parse_strict_iso_date(&day.date) else {
            continue;
        };
        if date <= anchor {
            by_date.insert(date, day.clone());
        }
    }

    let current_monday = monday_of(anchor);
    let (start_monday, week_count, range_start, range_end) = match config.range {
        HeatmapRangeMode::Weeks12 | HeatmapRangeMode::Weeks26 | HeatmapRangeMode::Weeks52 => {
            let weeks = match config.range {
                HeatmapRangeMode::Weeks12 => 12_usize,
                HeatmapRangeMode::Weeks26 => 26_usize,
                HeatmapRangeMode::Weeks52 => 52_usize,
                _ => unreachable!(),
            };
            let start = current_monday - Duration::days(((weeks - 1) * 7) as i64);
            (start, weeks, start, anchor)
        }
        HeatmapRangeMode::Custom => {
            let days = clamp_heatmap_custom_days(config.custom_days);
            let raw_start = anchor - Duration::days(days - 1);
            let start = monday_of(raw_start);
            let weeks = ((current_monday - start).num_days() / 7 + 1) as usize;
            (start, weeks, raw_start, anchor)
        }
        HeatmapRangeMode::All => {
            let earliest = by_date
                .keys()
                .copied()
                .min()
                .unwrap_or(current_monday - Duration::days(11 * 7));
            let start = monday_of(earliest);
            let weeks = ((current_monday - start).num_days() / 7 + 1) as usize;
            (start, weeks, earliest, anchor)
        }
    };

    let mut active_totals = Vec::<u64>::new();
    let mut peak_date = None;
    let mut peak_tokens = 0_u64;
    let mut month_candidates = Vec::<HeatmapMonthHeader>::new();
    let mut previous_month = None::<u32>;
    let mut dates = Vec::<(
        usize,
        usize,
        NaiveDate,
        HeatmapCellState,
        Option<&DailyUsage>,
    )>::new();

    for col in 0..week_count {
        let monday = start_monday + Duration::days((col * 7) as i64);
        if previous_month != Some(monday.month()) {
            month_candidates.push(HeatmapMonthHeader {
                col_index: col,
                label: format!("{}月", monday.month()),
                align_end: week_count >= 4 && col > week_count - 4,
            });
            previous_month = Some(monday.month());
        }
        for row in 0..7 {
            let date = monday + Duration::days(row as i64);
            let state = if date < range_start || date > range_end {
                HeatmapCellState::Padding
            } else if let Some(day) = by_date.get(&date) {
                if day.total_tokens > 0 {
                    active_totals.push(day.total_tokens);
                    if day.total_tokens > peak_tokens {
                        peak_tokens = day.total_tokens;
                        peak_date = Some(date);
                    }
                    HeatmapCellState::Active
                } else if day.record_count > 0 {
                    HeatmapCellState::Zero
                } else {
                    HeatmapCellState::NoData
                }
            } else {
                HeatmapCellState::NoData
            };
            dates.push((col, row, date, state, by_date.get(&date)));
        }
    }

    let thresholds = if config.threshold_mode == HeatmapThresholdMode::Custom {
        config.custom_thresholds_tokens
    } else {
        let reference = if active_totals.len() >= 5 {
            active_totals.sort_unstable();
            active_totals[(active_totals.len() - 1) * 9 / 10].max(1)
        } else {
            peak_tokens.max(1)
        };
        [
            round_share(reference, 12),
            round_share(reference, 35),
            round_share(reference, 65),
        ]
    };

    let cells = dates
        .into_iter()
        .map(|(col, row, date, state, entry)| {
            let total = entry.map_or(0, |day| day.total_tokens);
            let level = if state == HeatmapCellState::Active {
                if total >= thresholds[2] {
                    4
                } else if total >= thresholds[1] {
                    3
                } else if total >= thresholds[0] {
                    2
                } else {
                    1
                }
            } else {
                0
            };
            HeatmapCell {
                col_index: col,
                row_index: row,
                date,
                state,
                level,
                is_today: date == anchor,
                usage: entry.cloned(),
            }
        })
        .collect();

    let month_headers = month_candidates
        .iter()
        .enumerate()
        .filter(|(index, header)| {
            let next = month_candidates.get(index + 1);
            !(*index == 0
                && next.is_some_and(|next| next.col_index.saturating_sub(header.col_index) < 3))
        })
        .map(|(_, header)| header.clone())
        .collect();

    HeatmapCalendar {
        week_count,
        cells,
        month_headers,
        active_days: active_totals.len(),
        peak_date,
        peak_tokens,
        thresholds,
        range_start,
        range_end,
    }
}

pub fn heatmap_grid_size(week_count: usize) -> (f64, f64) {
    (
        HEATMAP_LABEL_WIDTH + week_count as f64 * HEATMAP_STRIDE,
        HEATMAP_HEADER_HEIGHT + 7.0 * HEATMAP_STRIDE,
    )
}

pub fn heatmap_cell_from_point(x: f64, y: f64, week_count: usize) -> Option<(usize, usize)> {
    if !x.is_finite()
        || !y.is_finite()
        || x < HEATMAP_LABEL_WIDTH
        || y < HEATMAP_HEADER_HEIGHT
        || week_count == 0
    {
        return None;
    }
    let relative_x = x - HEATMAP_LABEL_WIDTH;
    let relative_y = y - HEATMAP_HEADER_HEIGHT;
    let col = (relative_x / HEATMAP_STRIDE).floor() as usize;
    let row = (relative_y / HEATMAP_STRIDE).floor() as usize;
    if col >= week_count || row >= 7 {
        return None;
    }
    if relative_x - col as f64 * HEATMAP_STRIDE >= HEATMAP_CELL_SIZE
        || relative_y - row as f64 * HEATMAP_STRIDE >= HEATMAP_CELL_SIZE
    {
        return None;
    }
    Some((col, row))
}

pub fn heatmap_cell_center(col: usize, row: usize) -> (f64, f64) {
    (
        HEATMAP_LABEL_WIDTH + col as f64 * HEATMAP_STRIDE + HEATMAP_CELL_SIZE / 2.0,
        HEATMAP_HEADER_HEIGHT + row as f64 * HEATMAP_STRIDE + HEATMAP_CELL_SIZE / 2.0,
    )
}

pub fn ensure_heatmap_column_visible(
    content_width: f64,
    viewport_width: f64,
    scroll_x: f64,
    cell_center_x: f64,
) -> f64 {
    let viewport_width = viewport_width.max(1.0);
    let max_scroll = (content_width - viewport_width).max(0.0);
    let mut next = scroll_x.clamp(-max_scroll, 0.0);
    let visible_left = -next;
    let visible_right = visible_left + viewport_width;
    if cell_center_x < visible_left + 10.0 {
        next = -((cell_center_x - 10.0).max(0.0));
    } else if cell_center_x > visible_right - 10.0 {
        next = -(cell_center_x - viewport_width + 10.0);
    }
    next.clamp(-max_scroll, 0.0)
}

pub fn heatmap_keyboard_target(
    current: Option<usize>,
    length: usize,
    is_interactive: impl Fn(usize) -> bool,
    key: &str,
) -> Option<usize> {
    match key {
        "home" => (0..length).find(|index| is_interactive(*index)),
        "end" => (0..length).rev().find(|index| is_interactive(*index)),
        _ => {
            let current = current?;
            if current >= length {
                return None;
            }
            let target = match key {
                "left" => current.checked_sub(7)?,
                "right" => current.checked_add(7).filter(|index| *index < length)?,
                "up" => current.checked_sub(1)?,
                "down" => current.checked_add(1).filter(|index| *index < length)?,
                _ => return None,
            };
            is_interactive(target).then_some(target)
        }
    }
}

pub fn heatmap_cell_at(calendar: &HeatmapCalendar, col: usize, row: usize) -> Option<&HeatmapCell> {
    calendar.cells.get(col.checked_mul(7)?.checked_add(row)?)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurvePlot {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
    pub width: f64,
    pub height: f64,
}

pub fn curve_plot(width: f64, height: f64) -> CurvePlot {
    let width = if width.is_finite() {
        width.max(1.0)
    } else {
        1.0
    };
    let height = if height.is_finite() {
        height.max(1.0)
    } else {
        1.0
    };
    let left = CURVE_PAD_LEFT.min(width * 0.25);
    let right_pad = CURVE_PAD_RIGHT.min(width * 0.08);
    let top = CURVE_PAD_TOP.min(height * 0.2);
    let bottom_pad = CURVE_PAD_BOTTOM.min(height * 0.2);
    let right = (width - right_pad).max(left + 1.0).min(width);
    let bottom = (height - bottom_pad).max(top + 1.0).min(height);
    CurvePlot {
        left,
        right,
        top,
        bottom,
        width: (right - left).max(1.0),
        height: (bottom - top).max(1.0),
    }
}

pub fn nice_axis_max(raw_max: u64) -> u64 {
    if raw_max == 0 {
        return 100;
    }
    let raw = raw_max as f64;
    let exponent = raw.log10().floor();
    let power = 10_f64.powf(exponent);
    let normalized = raw / power;
    let step = if normalized <= 1.0 {
        1.0
    } else if normalized <= 1.2 {
        1.2
    } else if normalized <= 1.5 {
        1.5
    } else if normalized <= 2.0 {
        2.0
    } else if normalized <= 2.5 {
        2.5
    } else if normalized <= 3.0 {
        3.0
    } else if normalized <= 4.0 {
        4.0
    } else if normalized <= 5.0 {
        5.0
    } else if normalized <= 6.0 {
        6.0
    } else if normalized <= 8.0 {
        8.0
    } else {
        10.0
    };
    ((step * power).round() as u64).max(raw_max.max(1))
}

pub fn axis_label(value: u64) -> String {
    format_compact_tokens(value)
        .replace(".0K", "K")
        .replace(".0M", "M")
        .replace(".0B", "B")
        .replace(".0T", "T")
}

pub fn curve_x_position(index: usize, length: usize, plot: CurvePlot) -> f64 {
    if length <= 1 {
        return (plot.left + plot.right) / 2.0;
    }
    plot.left + index.min(length - 1) as f64 / (length - 1) as f64 * plot.width
}

pub fn curve_y_position(tokens: u64, axis_max: u64, plot: CurvePlot) -> f64 {
    let ratio = if axis_max == 0 {
        0.0
    } else {
        (tokens as f64 / axis_max as f64).clamp(0.0, 1.0)
    };
    plot.bottom - ratio * plot.height
}

pub fn resolve_curve_index_from_x(
    local_x: f64,
    plot_left: f64,
    plot_width: f64,
    length: usize,
) -> Option<usize> {
    if length == 0 {
        return None;
    }
    if length == 1 || plot_width <= 0.0 || !plot_width.is_finite() {
        return Some(0);
    }
    let ratio = ((local_x - plot_left) / plot_width).clamp(0.0, 1.0);
    Some(((ratio * (length - 1) as f64).round() as usize).min(length - 1))
}

pub fn resolve_curve_index_at(
    local_x: f64,
    width: f64,
    height: f64,
    length: usize,
) -> Option<usize> {
    let plot = curve_plot(width, height);
    resolve_curve_index_from_x(local_x, plot.left, plot.width, length)
}

pub fn next_chart_index(current: Option<usize>, direction: &str, length: usize) -> Option<usize> {
    if length == 0 {
        return None;
    }
    match direction {
        "home" => Some(0),
        "end" => Some(length - 1),
        "prev" | "left" => Some(current.unwrap_or(0).saturating_sub(1).min(length - 1)),
        "next" | "right" => Some(
            current
                .unwrap_or(0)
                .saturating_add(1)
                .min(length.saturating_sub(1)),
        ),
        _ => current.map(|value| value.min(length - 1)).or(Some(0)),
    }
}

pub fn build_axis_tick_indices(count: usize, plot_width: f64) -> Vec<usize> {
    if count == 0 {
        return Vec::new();
    }
    if count == 1 {
        return vec![0];
    }
    let by_width = (plot_width / 86.0).floor().max(1.0) as usize;
    let max_ticks = (if count <= 7 { count } else { 6 }).min(by_width).max(2);
    if count <= max_ticks {
        return (0..count).collect();
    }
    let mut indices = Vec::with_capacity(max_ticks);
    for tick in 0..max_ticks {
        let index = ((tick as f64 / (max_ticks - 1) as f64) * (count - 1) as f64).round() as usize;
        if indices.last().copied() != Some(index) {
            indices.push(index);
        }
    }
    indices
}

#[derive(Clone, Debug, PartialEq)]
pub struct CurveRenderPoint {
    pub raw_index: usize,
    pub x: f64,
    pub y: f64,
}

pub fn project_curve_points(
    daily: &[DailyUsage],
    axis_max: u64,
    plot: CurvePlot,
) -> Vec<CurveRenderPoint> {
    daily
        .iter()
        .enumerate()
        .map(|(index, day)| CurveRenderPoint {
            raw_index: index,
            x: curve_x_position(index, daily.len(), plot),
            y: curve_y_position(day.total_tokens, axis_max, plot),
        })
        .collect()
}

pub fn aggregate_curve_points(
    daily: &[DailyUsage],
    axis_max: u64,
    plot: CurvePlot,
) -> Vec<CurveRenderPoint> {
    let projected = project_curve_points(daily, axis_max, plot);
    let bins = plot.width.floor().max(2.0) as usize;
    if projected.len() <= bins {
        return projected;
    }

    let mut selected = Vec::with_capacity(bins + 2);
    let mut current_bin = 0_usize;
    let mut best = 0_usize;
    for (index, point) in projected.iter().enumerate() {
        let fraction = index as f64 / (projected.len() - 1).max(1) as f64;
        let bin = ((fraction * bins as f64).floor() as usize).min(bins - 1);
        if bin != current_bin {
            selected.push(projected[best].clone());
            current_bin = bin;
            best = index;
        } else if daily[point.raw_index].total_tokens > daily[best].total_tokens {
            best = index;
        }
    }
    selected.push(projected[best].clone());

    let first = projected.first().cloned();
    let last = projected.last().cloned();
    if first
        .as_ref()
        .is_some_and(|point| selected.first().map(|item| item.raw_index) != Some(point.raw_index))
    {
        selected.insert(0, first.expect("checked"));
    }
    if last
        .as_ref()
        .is_some_and(|point| selected.last().map(|item| item.raw_index) != Some(point.raw_index))
    {
        selected.push(last.expect("checked"));
    }
    selected.sort_by_key(|point| point.raw_index);
    selected.dedup_by_key(|point| point.raw_index);
    selected
}

pub fn build_monotone_cubic_path(points: &[CurveRenderPoint]) -> String {
    if points.is_empty() {
        return String::new();
    }
    if points.len() == 1 {
        return format!("M {:.1} {:.1}", points[0].x, points[0].y);
    }
    if points.len() == 2 {
        return format!(
            "M {:.1} {:.1} L {:.1} {:.1}",
            points[0].x, points[0].y, points[1].x, points[1].y
        );
    }

    let mut slopes = Vec::with_capacity(points.len() - 1);
    for pair in points.windows(2) {
        let dx = (pair[1].x - pair[0].x).max(0.001);
        slopes.push((pair[1].y - pair[0].y) / dx);
    }
    let mut tangents = vec![0.0; points.len()];
    tangents[0] = slopes[0];
    tangents[points.len() - 1] = slopes[slopes.len() - 1];
    for index in 1..points.len() - 1 {
        if slopes[index - 1] * slopes[index] <= 0.0 {
            tangents[index] = 0.0;
        } else {
            tangents[index] = (slopes[index - 1] + slopes[index]) / 2.0;
        }
    }
    for index in 0..slopes.len() {
        if slopes[index] == 0.0 {
            tangents[index] = 0.0;
            tangents[index + 1] = 0.0;
            continue;
        }
        let left = tangents[index] / slopes[index];
        let right = tangents[index + 1] / slopes[index];
        let squared = left * left + right * right;
        if squared > 9.0 {
            let scale = 3.0 / squared.sqrt();
            tangents[index] = scale * left * slopes[index];
            tangents[index + 1] = scale * right * slopes[index];
        }
    }

    let mut path = format!("M {:.1} {:.1}", points[0].x, points[0].y);
    for index in 0..points.len() - 1 {
        let dx = (points[index + 1].x - points[index].x).max(0.001);
        let third = dx / 3.0;
        let control_1_x = points[index].x + third;
        let control_1_y = (points[index].y + tangents[index] * third).clamp(0.0, 10_000.0);
        let control_2_x = points[index + 1].x - third;
        let control_2_y = (points[index + 1].y - tangents[index + 1] * third).clamp(0.0, 10_000.0);
        path.push_str(&format!(
            " C {:.1} {:.1}, {:.1} {:.1}, {:.1} {:.1}",
            control_1_x,
            control_1_y,
            control_2_x,
            control_2_y,
            points[index + 1].x,
            points[index + 1].y
        ));
    }
    path
}

pub fn close_curve_area_path(
    line_path: &str,
    points: &[CurveRenderPoint],
    baseline: f64,
) -> String {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return String::new();
    };
    if points.len() < 2 {
        return String::new();
    }
    format!(
        "{line_path} L {:.1} {:.1} L {:.1} {:.1} Z",
        last.x, baseline, first.x, baseline
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TooltipPosition {
    pub left: f64,
    pub top: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TooltipAnchor {
    pub x: f64,
    pub y: f64,
    pub half_width: f64,
    pub half_height: f64,
}

fn clamp_tooltip_axis(value: f64, available: f64, tooltip_size: f64) -> f64 {
    value
        .max(4.0)
        .min((available - tooltip_size - 4.0).max(4.0))
}

pub fn position_chart_tooltip(
    anchor_x: f64,
    anchor_y: f64,
    width: f64,
    height: f64,
    tooltip_width: f64,
    tooltip_height: f64,
) -> TooltipPosition {
    let gap = 10.0;
    let horizontal = clamp_tooltip_axis(anchor_x - tooltip_width / 2.0, width, tooltip_width);
    let below = anchor_y + gap;
    if below + tooltip_height <= height - 4.0 {
        return TooltipPosition {
            left: horizontal,
            top: below,
        };
    }
    let above = anchor_y - tooltip_height - gap;
    if above >= 4.0 {
        return TooltipPosition {
            left: horizontal,
            top: above,
        };
    }
    let centered_top = clamp_tooltip_axis(anchor_y - tooltip_height / 2.0, height, tooltip_height);
    let right = anchor_x + gap;
    if right + tooltip_width <= width - 4.0 {
        return TooltipPosition {
            left: right,
            top: centered_top,
        };
    }
    let left = anchor_x - gap - tooltip_width;
    if left >= 4.0 {
        return TooltipPosition {
            left,
            top: centered_top,
        };
    }
    TooltipPosition {
        left: horizontal,
        top: centered_top,
    }
}

pub fn position_heatmap_tooltip(
    anchor: TooltipAnchor,
    width: f64,
    height: f64,
    tooltip_width: f64,
    tooltip_height: f64,
) -> TooltipPosition {
    let TooltipAnchor {
        x: anchor_x,
        y: anchor_y,
        half_width: cell_half_width,
        half_height: cell_half_height,
    } = anchor;
    if width <= 0.0 || height <= 0.0 {
        return TooltipPosition {
            left: 4.0,
            top: 4.0,
        };
    }
    let gap = 14.0;
    let half_width = cell_half_width.max(4.0);
    let half_height = cell_half_height.max(4.0);
    let clamp_x = |value: f64| clamp_tooltip_axis(value, width, tooltip_width);
    let clamp_y = |value: f64| clamp_tooltip_axis(value, height, tooltip_height);

    let right_left = anchor_x + half_width + gap;
    let left_left = anchor_x - half_width - gap - tooltip_width;
    let right_fits = right_left + tooltip_width <= width - 4.0;
    let left_fits = left_left >= 4.0;
    let prefer_left = anchor_x > width / 2.0;
    if prefer_left && left_fits {
        return TooltipPosition {
            left: left_left,
            top: clamp_y(anchor_y - tooltip_height / 2.0),
        };
    }
    if !prefer_left && right_fits {
        return TooltipPosition {
            left: right_left,
            top: clamp_y(anchor_y - tooltip_height / 2.0),
        };
    }
    if right_fits {
        return TooltipPosition {
            left: right_left,
            top: clamp_y(anchor_y - tooltip_height / 2.0),
        };
    }
    if left_fits {
        return TooltipPosition {
            left: left_left,
            top: clamp_y(anchor_y - tooltip_height / 2.0),
        };
    }

    let below_top = anchor_y + half_height + gap;
    let above_top = anchor_y - half_height - gap - tooltip_height;
    let below_fits = below_top + tooltip_height <= height - 4.0;
    let above_fits = above_top >= 4.0;
    let horizontal = clamp_x(anchor_x - tooltip_width / 2.0);
    if anchor_y < height / 2.0 {
        if below_fits {
            return TooltipPosition {
                left: horizontal,
                top: below_top,
            };
        }
        if above_fits {
            return TooltipPosition {
                left: horizontal,
                top: above_top,
            };
        }
        TooltipPosition {
            left: horizontal,
            top: clamp_y(below_top),
        }
    } else {
        if above_fits {
            return TooltipPosition {
                left: horizontal,
                top: above_top,
            };
        }
        if below_fits {
            return TooltipPosition {
                left: horizontal,
                top: below_top,
            };
        }
        TooltipPosition {
            left: horizontal,
            top: clamp_y(above_top),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::DisplayCurrency;

    fn date(value: &str) -> NaiveDate {
        parse_strict_iso_date(value).unwrap()
    }

    fn day(value: &str, tokens: u64, records: u64) -> DailyUsage {
        DailyUsage {
            date: value.to_owned(),
            total_tokens: tokens,
            input_tokens: tokens / 2,
            output_tokens: tokens / 4,
            cache_read_tokens: tokens / 8,
            cache_write_tokens: tokens / 16,
            unclassified_tokens: 5,
            record_count: records,
            priced_records: records,
            unpriced_records: 0,
            estimated_cost_microusd: (records > 0).then_some(123),
        }
    }

    #[test]
    fn tooltip_fields_are_deduplicated_stable_and_never_empty() {
        let fields = normalize_tooltip_fields([
            TooltipField::Cost,
            TooltipField::Total,
            TooltipField::Cost,
            TooltipField::CacheRead,
        ]);
        assert_eq!(
            fields,
            vec![
                TooltipField::Total,
                TooltipField::Cost,
                TooltipField::CacheRead
            ]
        );
        assert_eq!(
            normalize_tooltip_fields([TooltipField::Output, TooltipField::Output]),
            vec![TooltipField::Output]
        );
        assert_eq!(
            normalize_tooltip_fields([]),
            DEFAULT_TOOLTIP_FIELDS.to_vec()
        );
        assert!(toggle_tooltip_field(&[TooltipField::Total], TooltipField::Total, false).is_err());
        assert_eq!(
            toggle_tooltip_field(
                &[TooltipField::Total, TooltipField::Output],
                TooltipField::Output,
                false
            )
            .unwrap(),
            vec![TooltipField::Total]
        );
    }

    #[test]
    fn tooltip_rows_keep_stable_order_and_expected_formatting() {
        let sample = day("2024-02-29", 1_250, 1);
        let rows = tooltip_rows(
            &sample,
            &[TooltipField::Cost, TooltipField::Input, TooltipField::Total],
            DisplayCurrency::USD,
        );
        assert_eq!(
            rows.iter().map(|row| row.field).collect::<Vec<_>>(),
            vec![TooltipField::Total, TooltipField::Cost, TooltipField::Input]
        );
        assert_eq!(rows[0].value, "1,250");
        assert_eq!(rows[1].value, "< $0.01");
        assert_eq!(rows[2].value, "625");
        assert!(rows
            .iter()
            .all(|row| !row.value.contains("已分类") && !row.value.contains("部分计价")));
    }

    #[test]
    fn tooltip_handles_zero_and_missing_cost_differently() {
        let mut zero = day("2026-01-01", 0, 1);
        zero.estimated_cost_microusd = Some(0);
        assert_eq!(
            tooltip_value(&zero, TooltipField::Cost, DisplayCurrency::USD),
            "$0.00"
        );
        let mut unpriced = day("2026-01-02", 100, 1);
        unpriced.priced_records = 0;
        unpriced.estimated_cost_microusd = None;
        assert_eq!(
            tooltip_value(&unpriced, TooltipField::Cost, DisplayCurrency::USD),
            "暂无价格数据"
        );
        let empty = day("2026-01-03", 0, 0);
        assert_eq!(
            tooltip_value(&empty, TooltipField::Cost, DisplayCurrency::USD),
            "—"
        );
        assert_eq!(
            tooltip_value(&empty, TooltipField::CacheRate, DisplayCurrency::USD),
            "—"
        );
    }

    #[test]
    fn curve_hit_testing_round_trips_cross_year_leap_and_long_history() {
        for (length, start) in [
            (1, date("2024-02-29")),
            (366, date("2024-01-01")),
            (1461, date("2020-02-29")),
        ] {
            let width = 640.0;
            let height = CURVE_PREFERRED_HEIGHT;
            let plot = curve_plot(width, height);
            for index in 0..length {
                let x = curve_x_position(index, length, plot);
                assert_eq!(
                    resolve_curve_index_at(x, width, height, length),
                    Some(index)
                );
                assert!(x >= plot.left - 1e-6 && x <= plot.right + 1e-6);
            }
            let first_day = start.format("%Y-%m-%d").to_string();
            assert_eq!(parse_strict_iso_date(&first_day).unwrap(), start);
        }
    }

    #[test]
    fn curve_edges_clamp_to_first_and_last_points_and_narrow_plots_stay_in_bounds() {
        assert_eq!(resolve_curve_index_at(-50.0, 900.0, 190.0, 10), Some(0));
        assert_eq!(resolve_curve_index_at(5000.0, 900.0, 190.0, 10), Some(9));
        let plot = curve_plot(24.0, 50.0);
        assert!(plot.left >= 0.0 && plot.right <= 24.0);
        assert!(plot.top >= 0.0 && plot.bottom <= 50.0);
        assert!(plot.width >= 1.0 && plot.height >= 1.0);
        let point = (plot.left + plot.right) / 2.0;
        assert_eq!(resolve_curve_index_at(point, 24.0, 50.0, 1), Some(0));
    }

    #[test]
    fn dense_curve_aggregation_reduces_points_and_preserves_spike() {
        let mut days = (0..1000)
            .map(|index| {
                day(
                    &format!("2024-01-{:03}", index % 28 + 1),
                    10 + index as u64,
                    1,
                )
            })
            .collect::<Vec<_>>();
        days[517].total_tokens = 9_999_999;
        let plot = curve_plot(180.0, 190.0);
        let aggregated = aggregate_curve_points(&days, 10_000_000, plot);
        assert!(aggregated.len() <= 182);
        assert!(aggregated.iter().any(|point| point.raw_index == 517));
        assert_eq!(aggregated[0].raw_index, 0);
        assert_eq!(aggregated.last().unwrap().raw_index, 999);
        let raw = resolve_curve_index_at(
            curve_x_position(517, days.len(), plot),
            180.0,
            190.0,
            days.len(),
        );
        assert_eq!(raw, Some(517));
    }

    #[test]
    fn axis_ticks_and_monotone_path_cover_empty_single_zero_and_extreme_values() {
        assert_eq!(nice_axis_max(0), 100);
        assert_eq!(nice_axis_max(u64::MAX), u64::MAX);
        assert_eq!(axis_label(26_037_356_148), "26B");
        assert_eq!(build_axis_tick_indices(0, 400.0), Vec::<usize>::new());
        assert_eq!(build_axis_tick_indices(1, 400.0), vec![0]);
        assert!(build_axis_tick_indices(365, 100.0).len() <= 2);
        assert!(build_monotone_cubic_path(&[]).is_empty());
        let plot = curve_plot(800.0, 190.0);
        let single = project_curve_points(&[day("2026-01-01", 0, 1)], 100, plot);
        assert_eq!(single.len(), 1);
        assert!(build_monotone_cubic_path(&single).starts_with('M'));
        let pair = project_curve_points(
            &[
                day("2026-01-01", u64::MAX, 1),
                day("2026-01-02", u64::MAX, 1),
            ],
            nice_axis_max(u64::MAX),
            plot,
        );
        let path = build_monotone_cubic_path(&pair);
        assert!(path.contains(" L "));
        assert!(close_curve_area_path(&path, &pair, plot.bottom).ends_with(" Z"));
    }

    #[test]
    fn heatmap_uses_monday_columns_month_headers_and_distinct_cell_states() {
        let daily = vec![
            day("2024-02-26", 0, 0),
            day("2024-02-27", 0, 2),
            day("2024-02-28", 10, 1),
            day("2024-02-29", 20, 1),
            day("2024-03-01", 30, 1),
            day("2024-03-02", 40, 1),
            day("2024-03-03", 50, 1),
            day("2024-03-04", 60, 1),
        ];
        let config = HeatmapConfig {
            range: HeatmapRangeMode::Custom,
            custom_days: 7,
            ..Default::default()
        };
        let calendar = build_heatmap_calendar(&daily, date("2024-03-04"), &config);
        assert_eq!(calendar.week_count, 2);
        assert_eq!(calendar.cells.len(), 14);
        let monday = heatmap_cell_at(&calendar, 1, 0).unwrap();
        assert_eq!(monday.date, date("2024-03-04"));
        assert_eq!(monday.weekday_label_for_test(), "周一");
        let padding_before = heatmap_cell_at(&calendar, 0, 0).unwrap();
        assert_eq!(padding_before.state, HeatmapCellState::Padding);
        assert!(!padding_before.is_interactive());
        let zero = heatmap_cell_at(&calendar, 0, 1).unwrap();
        assert_eq!(zero.state, HeatmapCellState::Zero);
        assert!(zero.is_actionable());
        let missing = heatmap_cell_at(&calendar, 0, 0);
        assert!(missing.is_some());
        assert!(calendar
            .month_headers
            .iter()
            .any(|header| header.label.ends_with("月")));
    }

    trait CellTestExt {
        fn weekday_label_for_test(&self) -> &'static str;
    }

    impl CellTestExt for HeatmapCell {
        fn weekday_label_for_test(&self) -> &'static str {
            weekday_label(self.date)
        }
    }

    #[test]
    fn heatmap_auto_threshold_uses_p90_and_manual_thresholds_are_sorted() {
        let mut daily = Vec::new();
        for index in 1..=10 {
            daily.push(day(
                &format!("2026-01-{index:02}"),
                index as u64 * 1_000_000,
                1,
            ));
        }
        let calendar = build_heatmap_calendar(
            &daily,
            date("2026-01-10"),
            &HeatmapConfig {
                range: HeatmapRangeMode::All,
                ..Default::default()
            },
        );
        // P90 index = floor((10 - 1) * 0.9) = 8 -> the ninth item, 9M.
        assert_eq!(
            calendar.thresholds,
            [round_share(9_000_000, 12), 3_150_000, 5_850_000]
        );
        let manual = build_heatmap_calendar(
            &daily,
            date("2026-01-10"),
            &HeatmapConfig {
                threshold_mode: HeatmapThresholdMode::Custom,
                custom_thresholds_tokens: [60_000_000, 5_000_000, 20_000_000],
                ..Default::default()
            },
        );
        assert_eq!(manual.thresholds, [5_000_000, 20_000_000, 60_000_000]);
    }

    #[test]
    fn heatmap_ranges_are_independent_and_support_long_custom_windows() {
        let daily = vec![day("2024-01-01", 1_000, 1), day("2025-12-31", 2_000, 1)];
        for (mode, expected_min, expected_max) in [
            (HeatmapRangeMode::Weeks12, 12, 12),
            (HeatmapRangeMode::Weeks26, 26, 26),
            (HeatmapRangeMode::Weeks52, 52, 52),
            (HeatmapRangeMode::Custom, 104, 106),
        ] {
            let config = HeatmapConfig {
                range: mode,
                custom_days: 730,
                ..Default::default()
            };
            let calendar = build_heatmap_calendar(&daily, date("2026-01-01"), &config);
            assert!(
                calendar.week_count >= expected_min && calendar.week_count <= expected_max,
                "{mode:?}: {}",
                calendar.week_count
            );
            assert!(calendar.week_count <= 106);
        }
    }

    #[test]
    fn heatmap_cell_hit_testing_uses_grid_geometry_and_padding_is_excluded() {
        let calendar = build_heatmap_calendar(&[], date("2026-01-01"), &HeatmapConfig::default());
        let (x, y) = heatmap_cell_center(3, 4);
        assert_eq!(
            heatmap_cell_from_point(x, y, calendar.week_count),
            Some((3, 4))
        );
        let (_, _) = heatmap_grid_size(calendar.week_count);
        assert_eq!(
            heatmap_cell_from_point(HEATMAP_LABEL_WIDTH - 1.0, y, calendar.week_count),
            None
        );
        assert_eq!(
            heatmap_cell_from_point(
                HEATMAP_LABEL_WIDTH + HEATMAP_CELL_SIZE + 0.5,
                y,
                calendar.week_count
            ),
            None
        );
    }

    #[test]
    fn heatmap_keyboard_navigation_keeps_week_geometry_and_skips_disabled_cells() {
        let valid = [1, 2, 3, 4, 6, 7, 8, 9, 10, 13, 14, 15, 16, 20];
        let is_interactive = |index: usize| valid.contains(&index);
        assert_eq!(
            heatmap_keyboard_target(None, 21, is_interactive, "home"),
            Some(1)
        );
        assert_eq!(
            heatmap_keyboard_target(None, 21, is_interactive, "end"),
            Some(20)
        );
        assert_eq!(
            heatmap_keyboard_target(Some(8), 21, is_interactive, "left"),
            Some(1)
        );
        assert_eq!(
            heatmap_keyboard_target(Some(8), 21, is_interactive, "right"),
            Some(15)
        );
        assert_eq!(
            heatmap_keyboard_target(Some(7), 21, is_interactive, "up"),
            Some(6)
        );
        assert_eq!(
            heatmap_keyboard_target(Some(6), 21, is_interactive, "down"),
            Some(7)
        );
        assert_eq!(
            heatmap_keyboard_target(Some(20), 21, is_interactive, "right"),
            None
        );
        assert_eq!(
            heatmap_keyboard_target(Some(4), 21, is_interactive, "right"),
            None
        );
    }

    #[test]
    fn heatmap_keyboard_scroll_keeps_target_column_inside_viewport() {
        let scrolled_left = ensure_heatmap_column_visible(1000.0, 300.0, 0.0, 800.0);
        assert_eq!(scrolled_left, -510.0);
        assert_eq!(-scrolled_left + 300.0, 800.0 + 10.0);
        assert_eq!(
            ensure_heatmap_column_visible(1000.0, 300.0, -700.0, 100.0),
            -90.0
        );
        assert_eq!(
            ensure_heatmap_column_visible(1000.0, 300.0, -100.0, 200.0),
            -100.0
        );
        assert_eq!(
            ensure_heatmap_column_visible(1000.0, 300.0, 0.0, 2000.0),
            -700.0
        );
        assert_eq!(
            ensure_heatmap_column_visible(220.0, 600.0, -40.0, 180.0),
            0.0
        );
    }

    #[test]
    fn threshold_parser_and_palette_normalization_are_lossless_and_validated() {
        assert_eq!(parse_millions_to_tokens("5").unwrap(), 5_000_000);
        assert_eq!(parse_millions_to_tokens("0.12").unwrap(), 120_000);
        assert_eq!(parse_millions_to_tokens("12.345678").unwrap(), 12_345_678);
        assert_eq!(format_tokens_as_millions(12_345_678), "12.345678");
        assert!(parse_millions_to_tokens("0").is_err());
        assert!(parse_millions_to_tokens("-1").is_err());
        assert!(parse_millions_to_tokens("abc").is_err());
        let normalized = normalize_heatmap_config(HeatmapConfig {
            custom_days: 10_000,
            custom_thresholds_tokens: [0, 80_000_000, 20_000_000],
            custom_color: "not-a-color".to_owned(),
            ..Default::default()
        });
        assert_eq!(normalized.custom_days, 730);
        assert_eq!(
            normalized.custom_thresholds_tokens,
            [1, 20_000_000, 80_000_000]
        );
        assert_eq!(normalized.custom_color, "#10b981");
        let palette = heatmap_palette_hex(&normalized, 0x24293b);
        assert_eq!(palette[0], 0x24293b);
        assert_eq!(palette[4], 0x10b981);
    }

    #[test]
    fn tooltip_position_flips_at_chart_corners_and_stays_within_canvas() {
        let width = 320.0;
        let height = 180.0;
        let tooltip_width = 196.0;
        let tooltip_height = 112.0;
        for (x, y) in [
            (4.0, 4.0),
            (316.0, 4.0),
            (4.0, 176.0),
            (316.0, 176.0),
            (160.0, 90.0),
        ] {
            let position = position_heatmap_tooltip(
                TooltipAnchor {
                    x,
                    y,
                    half_width: 7.0,
                    half_height: 7.0,
                },
                width,
                height,
                tooltip_width,
                tooltip_height,
            );
            assert!(position.left >= 4.0);
            assert!(position.top >= 4.0);
            assert!(position.left + tooltip_width <= width - 4.0 + 1e-6);
            assert!(position.top + tooltip_height <= height - 4.0 + 1e-6);
        }
        let chart = position_chart_tooltip(100.0, 5.0, width, height, 180.0, 90.0);
        assert!(chart.top >= 4.0 && chart.top + 90.0 <= height - 4.0 + 1e-6);

        let tall = position_chart_tooltip(320.0, 100.0, 640.0, 204.0, 196.0, 194.0);
        assert!(tall.left >= 330.0);
        assert!(tall.left + 196.0 <= 636.0);
        assert!(tall.top + 194.0 <= 200.0);
    }
}
