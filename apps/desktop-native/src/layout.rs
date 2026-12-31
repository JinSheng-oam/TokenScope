use std::collections::{HashMap, HashSet};
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub const CARD_GRID_COLS: u8 = 24;
pub const CARD_MIN_COLS: u8 = 6;
pub const CARD_MIN_FRAC: f64 = 0.2;
pub const ROW_EPS: f64 = 0.005;
pub const CARD_ROWS_MIN: i32 = 1;
pub const CARD_ROWS_MAX: i32 = 30;
pub const DEFAULT_CARD_ROWS: i32 = 5;
pub const DEFAULT_CARD_GAP: i32 = 14;
pub const CARD_GAP_OPTIONS: [i32; 3] = [8, 14, 22];
pub const RESIZE_SNAP_TARGETS: [f64; 6] = [0.25, 1.0 / 3.0, 0.5, 2.0 / 3.0, 0.75, 1.0];
pub const RESIZE_SNAP_THRESHOLD: f64 = 0.015;
pub const DRAG_MOVE_THRESHOLD: f64 = 6.0;

const COLUMN_UNIT_SCALE: u32 = 1000;
const TOTAL_COLUMN_UNITS: u32 = CARD_GRID_COLS as u32 * COLUMN_UNIT_SCALE;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CardId {
    Metrics,
    Integrity,
    Trend,
    Tools,
    Models,
    Sessions,
    Sources,
    Projects,
    Quotas,
    Cost,
    Efficiency,
    Devices,
    Activity,
    Resets,
    Budget,
    SubscriptionRoi,
    Unknown,
}

impl CardId {
    pub const ALL: [Self; 16] = [
        Self::Metrics,
        Self::Integrity,
        Self::Trend,
        Self::Tools,
        Self::Models,
        Self::Sessions,
        Self::Sources,
        Self::Projects,
        Self::Quotas,
        Self::Cost,
        Self::Efficiency,
        Self::Devices,
        Self::Activity,
        Self::Resets,
        Self::Budget,
        Self::SubscriptionRoi,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Metrics => "metrics",
            Self::Integrity => "integrity",
            Self::Trend => "trend",
            Self::Tools => "tools",
            Self::Models => "models",
            Self::Sessions => "sessions",
            Self::Sources => "sources",
            Self::Projects => "projects",
            Self::Quotas => "quotas",
            Self::Cost => "cost",
            Self::Efficiency => "efficiency",
            Self::Devices => "devices",
            Self::Activity => "activity",
            Self::Resets => "resets",
            Self::Budget => "budget",
            Self::SubscriptionRoi => "subscription_roi",
            Self::Unknown => "unknown",
        }
    }

    pub fn from_id(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|id| id.id() == value)
    }

    pub const fn is_known(self) -> bool {
        !matches!(self, Self::Unknown)
    }

    pub const fn meta(self) -> CardMeta {
        match self {
            Self::Metrics => CardMeta {
                title: "核心用量指标",
                description: "总 Token、输入、输出、缓存及估算费用核心指标卡",
                default_width: DefaultWidth::Full,
                can_resize: false,
                can_set_rows: false,
            },
            Self::Integrity => CardMeta {
                title: "数据精度与时间校验",
                description: "精确、聚合、估算、未知精度及时间戳有效性",
                default_width: DefaultWidth::Full,
                can_resize: false,
                can_set_rows: false,
            },
            Self::Trend => CardMeta {
                title: "Token 使用趋势",
                description: "每日消耗曲线图与热力图，支持悬浮设置",
                default_width: DefaultWidth::TwoThirds,
                can_resize: true,
                can_set_rows: false,
            },
            Self::Tools => CardMeta {
                title: "工具用量分布",
                description: "各开发工具消耗排行与占比",
                default_width: DefaultWidth::OneThird,
                can_resize: true,
                can_set_rows: true,
            },
            Self::Models => CardMeta {
                title: "模型用量分布",
                description: "模型消耗排行、费用与占比",
                default_width: DefaultWidth::OneThird,
                can_resize: true,
                can_set_rows: true,
            },
            Self::Sessions => CardMeta {
                title: "最近会话动态",
                description: "会话活动状态、Token 消耗与输出速率",
                default_width: DefaultWidth::Half,
                can_resize: true,
                can_set_rows: true,
            },
            Self::Sources => CardMeta {
                title: "采集源状态",
                description: "本机各采集工具检查点扫描状态与健康度",
                default_width: DefaultWidth::OneThird,
                can_resize: true,
                can_set_rows: true,
            },
            Self::Projects => CardMeta {
                title: "项目用量分布",
                description: "工作区项目消耗分布与排行榜",
                default_width: DefaultWidth::OneThird,
                can_resize: true,
                can_set_rows: true,
            },
            Self::Quotas => CardMeta {
                title: "额度与限额监控",
                description: "Codex 与 Antigravity 剩余额度、预警与重置时间",
                default_width: DefaultWidth::OneThird,
                can_resize: true,
                can_set_rows: true,
            },
            Self::Cost => CardMeta {
                title: "费用估算分析",
                description: "总预估费用、计价覆盖率及模型费用排行",
                default_width: DefaultWidth::OneThird,
                can_resize: true,
                can_set_rows: true,
            },
            Self::Efficiency => CardMeta {
                title: "Token 构成与效率",
                description: "输入、输出、推理、缓存结构及安全分母",
                default_width: DefaultWidth::OneThird,
                can_resize: true,
                can_set_rows: false,
            },
            Self::Devices => CardMeta {
                title: "多设备与同步",
                description: "本机与远端设备用量及真实同步状态",
                default_width: DefaultWidth::OneThird,
                can_resize: true,
                can_set_rows: true,
            },
            Self::Activity => CardMeta {
                title: "日均与峰值统计",
                description: "活跃天数、单日峰值、连续活跃天数与近期走势",
                default_width: DefaultWidth::OneThird,
                can_resize: true,
                can_set_rows: false,
            },
            Self::Resets => CardMeta {
                title: "额度重置倒计时",
                description: "按时间排序的额度池重置状态与倒计时",
                default_width: DefaultWidth::OneThird,
                can_resize: true,
                can_set_rows: false,
            },
            Self::Budget => CardMeta {
                title: "预算监控",
                description: "日、周、月预算进度、预警与超额状态",
                default_width: DefaultWidth::OneThird,
                can_resize: true,
                can_set_rows: true,
            },
            Self::SubscriptionRoi => CardMeta {
                title: "订阅月费 ROI",
                description: "订阅月费与等效 API 估算成本的对比",
                default_width: DefaultWidth::OneThird,
                can_resize: true,
                can_set_rows: false,
            },
            Self::Unknown => CardMeta {
                title: "未知卡片",
                description: "",
                default_width: DefaultWidth::Full,
                can_resize: false,
                can_set_rows: false,
            },
        }
    }

    pub const fn kind(self) -> i32 {
        match self {
            Self::Metrics => 0,
            Self::Integrity => 1,
            Self::Trend => 2,
            Self::Tools => 3,
            Self::Models => 4,
            Self::Sessions => 5,
            Self::Sources => 6,
            Self::Projects => 7,
            Self::Quotas => 8,
            Self::Cost => 9,
            Self::Efficiency => 10,
            Self::Devices => 11,
            Self::Activity => 12,
            Self::Resets => 13,
            Self::Budget => 14,
            Self::SubscriptionRoi => 15,
            Self::Unknown => -1,
        }
    }
}

impl fmt::Display for CardId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.id())
    }
}

impl Serialize for CardId {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.id())
    }
}

impl<'de> Deserialize<'de> for CardId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(Self::from_id(&value).unwrap_or(Self::Unknown))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefaultWidth {
    OneThird,
    Half,
    TwoThirds,
    Full,
}

impl DefaultWidth {
    pub fn card_width(self) -> CardWidth {
        CardWidth(match self {
            Self::OneThird => "1/3".to_owned(),
            Self::Half => "1/2".to_owned(),
            Self::TwoThirds => "2/3".to_owned(),
            Self::Full => "full".to_owned(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardMeta {
    pub title: &'static str,
    pub description: &'static str,
    pub default_width: DefaultWidth,
    pub can_resize: bool,
    pub can_set_rows: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CardWidth(String);

impl Default for CardWidth {
    fn default() -> Self {
        DefaultWidth::Full.card_width()
    }
}

impl CardWidth {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "1/3" | "1/2" | "2/3" | "full" => Some(Self(value.to_owned())),
            _ if value.ends_with("/24") => {
                let columns = value.strip_suffix("/24")?;
                if columns.is_empty() || !columns.bytes().all(|byte| byte.is_ascii_digit()) {
                    return None;
                }
                let columns = columns.parse::<u16>().ok()?;
                (u16::from(CARD_MIN_COLS)..=u16::from(CARD_GRID_COLS))
                    .contains(&columns)
                    .then(|| Self(format!("{columns}/24")))
            }
            _ if value.ends_with('%') => {
                let tenths = parse_percent_tenths(value)?;
                (200..=1000)
                    .contains(&tenths)
                    .then(|| format_percent_tenths(tenths))
            }
            _ => None,
        }
    }

    pub fn from_fraction(fraction: f64) -> Self {
        if !fraction.is_finite() {
            return Self::default();
        }
        let clamped = fraction.clamp(CARD_MIN_FRAC, 1.0);
        if (clamped - 1.0 / 3.0).abs() < 0.0015 {
            return Self("1/3".to_owned());
        }
        if (clamped - 0.5).abs() < 0.0015 {
            return Self("1/2".to_owned());
        }
        if (clamped - 2.0 / 3.0).abs() < 0.0015 {
            return Self("2/3".to_owned());
        }
        if (clamped - 1.0).abs() < 0.0015 {
            return Self("full".to_owned());
        }
        format_percent_tenths((clamped * 1000.0).round() as u16)
    }

    pub fn from_span(span: i32) -> Self {
        let clamped = span.clamp(i32::from(CARD_MIN_COLS), i32::from(CARD_GRID_COLS)) as u8;
        match clamped {
            8 => Self("1/3".to_owned()),
            12 => Self("1/2".to_owned()),
            16 => Self("2/3".to_owned()),
            CARD_GRID_COLS => Self("full".to_owned()),
            other => Self(format!("{other}/24")),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_valid(&self) -> bool {
        Self::parse(&self.0).is_some_and(|parsed| parsed.0 == self.0)
    }

    pub fn fraction(&self) -> f64 {
        match self.0.as_str() {
            "1/3" => 1.0 / 3.0,
            "1/2" => 0.5,
            "2/3" => 2.0 / 3.0,
            "full" => 1.0,
            value => value
                .strip_suffix("/24")
                .and_then(|columns| columns.parse::<f64>().ok())
                .map(|columns| (columns / f64::from(CARD_GRID_COLS)).clamp(CARD_MIN_FRAC, 1.0))
                .or_else(|| {
                    parse_percent_tenths(value)
                        .map(|tenths| (f64::from(tenths) / 1000.0).clamp(CARD_MIN_FRAC, 1.0))
                })
                .unwrap_or(1.0),
        }
    }

    pub fn column_span(&self) -> i32 {
        (self.fraction() * f64::from(CARD_GRID_COLS))
            .round()
            .clamp(f64::from(CARD_MIN_COLS), f64::from(CARD_GRID_COLS)) as i32
    }

    pub fn percent_label(&self) -> String {
        format!("{}%", (self.fraction() * 100.0).round() as i32)
    }
}

impl fmt::Display for CardWidth {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

fn parse_percent_tenths(value: &str) -> Option<u16> {
    let number = value.strip_suffix('%')?;
    let (whole, fraction) = match number.split_once('.') {
        Some((whole, fraction)) => {
            if fraction.is_empty()
                || fraction.len() != 1
                || !fraction.bytes().all(|byte| byte.is_ascii_digit())
            {
                return None;
            }
            (whole, fraction.parse::<u16>().ok()?)
        }
        None => (number, 0),
    };
    if whole.is_empty() || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    whole
        .parse::<u16>()
        .ok()?
        .checked_mul(10)?
        .checked_add(fraction)
}

fn format_percent_tenths(tenths: u16) -> CardWidth {
    CardWidth(if tenths.is_multiple_of(10) {
        format!("{}%", tenths / 10)
    } else {
        format!("{}.{}%", tenths / 10, tenths % 10)
    })
}

pub fn width_px_to_card_span(width_px: f64, grid_width_px: f64, gap_px: f64) -> u8 {
    if !width_px.is_finite() || !grid_width_px.is_finite() || grid_width_px <= 0.0 {
        return CARD_GRID_COLS;
    }
    let safe_gap = if gap_px.is_finite() && gap_px > 0.0 {
        gap_px
    } else {
        0.0
    };
    let column_pitch = (grid_width_px + safe_gap) / f64::from(CARD_GRID_COLS);
    if column_pitch <= 0.0 {
        return CARD_GRID_COLS;
    }
    ((width_px + safe_gap) / column_pitch)
        .round()
        .clamp(f64::from(CARD_MIN_COLS), f64::from(CARD_GRID_COLS)) as u8
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CardConfig {
    pub id: CardId,
    pub visible: bool,
    pub width: CardWidth,
    pub rows: Option<i32>,
}

impl Default for CardConfig {
    fn default() -> Self {
        Self {
            id: CardId::Metrics,
            visible: false,
            width: CardWidth::default(),
            rows: None,
        }
    }
}

impl CardConfig {
    fn new(id: CardId, visible: bool, width: CardWidth) -> Self {
        Self {
            id,
            visible,
            width,
            rows: None,
        }
    }
}

pub fn default_cards() -> Vec<CardConfig> {
    vec![
        CardConfig::new(CardId::Metrics, true, DefaultWidth::Full.card_width()),
        CardConfig::new(CardId::Trend, true, CardWidth::from_fraction(0.583)),
        CardConfig::new(CardId::Models, true, CardWidth::from_fraction(0.417)),
        CardConfig::new(CardId::Sessions, true, CardWidth::from_fraction(0.583)),
        CardConfig::new(CardId::Sources, false, DefaultWidth::OneThird.card_width()),
        CardConfig::new(CardId::Budget, false, DefaultWidth::OneThird.card_width()),
        CardConfig::new(CardId::Integrity, false, DefaultWidth::Full.card_width()),
        CardConfig::new(CardId::Tools, false, DefaultWidth::OneThird.card_width()),
        CardConfig::new(CardId::Projects, true, CardWidth::from_fraction(0.417)),
        CardConfig::new(CardId::Quotas, false, DefaultWidth::OneThird.card_width()),
        CardConfig::new(CardId::Cost, false, DefaultWidth::OneThird.card_width()),
        CardConfig::new(
            CardId::Efficiency,
            false,
            DefaultWidth::OneThird.card_width(),
        ),
        CardConfig::new(CardId::Devices, false, DefaultWidth::OneThird.card_width()),
        CardConfig::new(CardId::Activity, false, DefaultWidth::OneThird.card_width()),
        CardConfig::new(CardId::Resets, false, DefaultWidth::OneThird.card_width()),
        CardConfig::new(
            CardId::SubscriptionRoi,
            false,
            DefaultWidth::OneThird.card_width(),
        ),
    ]
}

pub fn default_card_width(id: CardId) -> CardWidth {
    default_cards()
        .into_iter()
        .find(|card| card.id == id)
        .map(|card| card.width)
        .unwrap_or_else(|| id.meta().default_width.card_width())
}

pub fn clamp_card_rows(rows: i32) -> i32 {
    rows.clamp(CARD_ROWS_MIN, CARD_ROWS_MAX)
}

fn valid_card_rows(rows: i32) -> Option<i32> {
    (CARD_ROWS_MIN..=CARD_ROWS_MAX)
        .contains(&rows)
        .then_some(rows)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LayoutPreferences {
    pub cards: Vec<CardConfig>,
    pub gap: i32,
    pub default_rows: i32,
}

impl Default for LayoutPreferences {
    fn default() -> Self {
        Self {
            cards: default_cards(),
            gap: DEFAULT_CARD_GAP,
            default_rows: DEFAULT_CARD_ROWS,
        }
    }
}

impl LayoutPreferences {
    pub fn normalized(self) -> Self {
        let defaults = Self::default();
        let mut seen = HashSet::new();
        let mut cards = Vec::with_capacity(defaults.cards.len());
        for mut card in self.cards {
            if !card.id.is_known() || !seen.insert(card.id) {
                continue;
            }
            let meta = card.id.meta();
            let default_card = defaults
                .cards
                .iter()
                .find(|candidate| candidate.id == card.id)
                .cloned()
                .unwrap_or_default();
            if !meta.can_resize || !card.width.is_valid() {
                card.width = default_card.width;
            }
            if !meta.can_set_rows {
                card.rows = None;
            } else {
                card.rows = card.rows.and_then(valid_card_rows);
            }
            cards.push(card);
        }
        for default_card in defaults.cards {
            if seen.insert(default_card.id) {
                cards.push(default_card);
            }
        }
        Self {
            cards,
            gap: if CARD_GAP_OPTIONS.contains(&self.gap) {
                self.gap
            } else {
                DEFAULT_CARD_GAP
            },
            default_rows: valid_card_rows(self.default_rows).unwrap_or(DEFAULT_CARD_ROWS),
        }
    }

    pub fn card(&self, id: CardId) -> Option<&CardConfig> {
        self.cards.iter().find(|card| card.id == id)
    }

    pub fn card_mut(&mut self, id: CardId) -> Option<&mut CardConfig> {
        self.cards.iter_mut().find(|card| card.id == id)
    }

    pub fn visible_cards(&self) -> Vec<&CardConfig> {
        self.cards.iter().filter(|card| card.visible).collect()
    }

    pub fn effective_rows(&self, card: &CardConfig) -> i32 {
        if card.id.meta().can_set_rows {
            card.rows.unwrap_or(self.default_rows)
        } else {
            self.default_rows
        }
    }

    pub fn set_card_width(&mut self, id: CardId, width: &CardWidth) -> bool {
        let meta = id.meta();
        if !id.is_known() || !meta.can_resize || !width.is_valid() {
            return false;
        }
        let Some(card) = self.card_mut(id) else {
            return false;
        };
        if card.width == *width {
            return false;
        }
        card.width = width.clone();
        true
    }

    pub fn set_card_rows(&mut self, id: CardId, rows: i32) -> bool {
        if !id.meta().can_set_rows {
            return false;
        }
        let Some(rows) = valid_card_rows(rows) else {
            return false;
        };
        let Some(card) = self.card_mut(id) else {
            return false;
        };
        if card.rows == Some(rows) {
            return false;
        }
        card.rows = Some(rows);
        true
    }

    pub fn step_card_rows(&mut self, id: CardId, delta: i32) -> bool {
        let Some(card) = self.card(id) else {
            return false;
        };
        let rows = clamp_card_rows(card.rows.unwrap_or(self.default_rows).saturating_add(delta));
        self.set_card_rows(id, rows)
    }

    pub fn set_visibility(&mut self, id: CardId, visible: bool) -> bool {
        if !id.is_known() {
            return false;
        }
        let Some(card) = self.card_mut(id) else {
            return false;
        };
        if card.visible == visible {
            return false;
        }
        card.visible = visible;
        true
    }

    pub fn set_gap(&mut self, gap: i32) -> bool {
        if !CARD_GAP_OPTIONS.contains(&gap) || self.gap == gap {
            return false;
        }
        self.gap = gap;
        true
    }

    pub fn set_default_rows(&mut self, rows: i32) -> bool {
        let rows = clamp_card_rows(rows);
        if self.default_rows == rows {
            return false;
        }
        self.default_rows = rows;
        true
    }

    pub fn can_move_visible(&self, id: CardId, delta: i32) -> bool {
        let visible = self.visible_cards();
        let Some(index) = visible.iter().position(|card| card.id == id) else {
            return false;
        };
        let target = index as i32 + delta;
        target >= 0 && target < visible.len() as i32
    }

    pub fn move_visible(&mut self, id: CardId, delta: i32) -> bool {
        let visible = self
            .visible_cards()
            .into_iter()
            .map(|card| card.id)
            .collect::<Vec<_>>();
        let Some(index) = visible.iter().position(|candidate| *candidate == id) else {
            return false;
        };
        let target_index = index as i32 + delta;
        if target_index < 0 || target_index >= visible.len() as i32 {
            return false;
        }
        self.move_visible_to(id, visible[target_index as usize])
    }

    pub fn move_visible_to(&mut self, id: CardId, target: CardId) -> bool {
        if id == target || !id.is_known() || !target.is_known() {
            return false;
        }
        let Some(source_index) = self.cards.iter().position(|card| card.id == id) else {
            return false;
        };
        let Some(target_index) = self.cards.iter().position(|card| card.id == target) else {
            return false;
        };
        if source_index == target_index {
            return false;
        }
        let card = self.cards.remove(source_index);
        self.cards.insert(target_index, card);
        true
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

pub fn pack_card_indices(cards: &[CardConfig]) -> Vec<Vec<usize>> {
    let mut rows = Vec::<Vec<usize>>::new();
    let mut current = Vec::<usize>::new();
    let mut sum = 0.0;
    for (index, card) in cards.iter().enumerate() {
        if !card.visible {
            continue;
        }
        let fraction = card.width.fraction();
        if !current.is_empty() && sum + fraction > 1.0 + ROW_EPS {
            rows.push(std::mem::take(&mut current));
            sum = 0.0;
        }
        current.push(index);
        sum += fraction;
    }
    if !current.is_empty() {
        rows.push(current);
    }
    rows
}

#[derive(Clone, Debug, PartialEq)]
pub struct RowTrack {
    pub card_id: Option<CardId>,
    pub start_fraction: f64,
    pub width_fraction: f64,
    pub start_column_units: u32,
    pub width_column_units: u32,
}

impl RowTrack {
    pub fn start_column(&self) -> f64 {
        f64::from(self.start_column_units) / f64::from(COLUMN_UNIT_SCALE)
    }

    pub fn width_columns(&self) -> f64 {
        f64::from(self.width_column_units) / f64::from(COLUMN_UNIT_SCALE)
    }
}

pub fn build_row_tracks(
    row_cards: &[&CardConfig],
    overrides: Option<&HashMap<CardId, CardWidth>>,
) -> Vec<RowTrack> {
    if row_cards.is_empty() {
        return Vec::new();
    }
    let fractions = row_cards
        .iter()
        .map(|card| {
            overrides
                .and_then(|values| values.get(&card.id))
                .map_or_else(|| card.width.fraction(), CardWidth::fraction)
        })
        .collect::<Vec<_>>();
    let sum = fractions.iter().sum::<f64>();
    let mut all_fractions = fractions.clone();
    if sum < 1.0 - ROW_EPS {
        all_fractions.push(1.0 - sum);
    }
    let denominator = sum.max(1.0);
    let normalized = all_fractions
        .iter()
        .map(|fraction| fraction / denominator)
        .collect::<Vec<_>>();
    let last = normalized.len() - 1;
    let mut used_units = 0_u32;
    let mut tracks = Vec::with_capacity(normalized.len());
    for (index, width_fraction) in normalized.iter().copied().enumerate() {
        let width_column_units = if index == last {
            TOTAL_COLUMN_UNITS.saturating_sub(used_units)
        } else {
            ((width_fraction * f64::from(TOTAL_COLUMN_UNITS)).round() as u32)
                .min(TOTAL_COLUMN_UNITS.saturating_sub(used_units))
        };
        tracks.push(RowTrack {
            card_id: row_cards.get(index).map(|card| card.id),
            start_fraction: f64::from(used_units) / f64::from(TOTAL_COLUMN_UNITS),
            width_fraction,
            start_column_units: used_units,
            width_column_units,
        });
        used_units += width_column_units;
    }
    tracks
}

pub fn row_track_count(layout: &LayoutPreferences, row_indices: &[usize]) -> usize {
    let sum = row_indices
        .iter()
        .filter_map(|index| layout.cards.get(*index))
        .map(|card| card.width.fraction())
        .sum::<f64>();
    row_indices.len() + usize::from(sum < 1.0 - ROW_EPS)
}

#[derive(Clone, Debug, PartialEq)]
pub struct CardRect {
    pub id: CardId,
    pub row_index: usize,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub effective_rows: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ArrangedLayout {
    pub cards: Vec<CardRect>,
    pub content_height: f32,
}

impl ArrangedLayout {
    pub fn hit_test(&self, x: f64, y: f64, exclude: Option<CardId>) -> Option<CardId> {
        self.cards.iter().find_map(|card| {
            (Some(card.id) != exclude
                && x >= f64::from(card.x)
                && x <= f64::from(card.x + card.width)
                && y >= f64::from(card.y)
                && y <= f64::from(card.y + card.height))
            .then_some(card.id)
        })
    }

    pub fn nearest_target(&self, x: f64, y: f64, exclude: Option<CardId>) -> Option<CardId> {
        self.cards
            .iter()
            .filter(|card| Some(card.id) != exclude)
            .min_by(|left, right| {
                let distance = |card: &CardRect| {
                    let center_x = f64::from(card.x + card.width / 2.0);
                    let center_y = f64::from(card.y + card.height / 2.0);
                    (center_x - x).powi(2) + (center_y - y).powi(2)
                };
                distance(left)
                    .partial_cmp(&distance(right))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|card| card.id)
    }
}

pub fn arrange_cards<F>(
    layout: &LayoutPreferences,
    grid_width: f32,
    gap: f32,
    mut height_for: F,
) -> ArrangedLayout
where
    F: FnMut(&CardConfig, i32, f32) -> f32,
{
    let grid_width = grid_width.max(0.0);
    let gap = gap.max(0.0);
    let packed = pack_card_indices(&layout.cards);
    let mut result = Vec::new();
    let mut y = 0.0_f32;
    for (row_index, row) in packed.iter().enumerate() {
        let row_cards = row
            .iter()
            .filter_map(|index| layout.cards.get(*index))
            .collect::<Vec<_>>();
        let tracks = build_row_tracks(&row_cards, None);
        let track_count = tracks.len();
        let inner_width = (grid_width - gap * track_count.saturating_sub(1) as f32).max(0.0);
        let mut used_width = 0.0_f32;
        let mut row_cards_with_geometry = Vec::with_capacity(row_cards.len());
        for (track_index, card) in row_cards.iter().enumerate() {
            let track = &tracks[track_index];
            let x = used_width + gap * track_index as f32;
            let width = if track_index + 1 == track_count {
                (inner_width - used_width).max(0.0)
            } else {
                inner_width * (track.width_column_units as f32 / TOTAL_COLUMN_UNITS as f32)
            };
            let effective_rows = layout.effective_rows(card);
            let desired_height = height_for(card, effective_rows, width).max(0.0);
            row_cards_with_geometry.push((card.id, x, width, effective_rows, desired_height));
            used_width += width;
        }
        let row_height = row_cards_with_geometry
            .iter()
            .map(|(_, _, _, _, height)| *height)
            .fold(0.0_f32, f32::max);
        for (id, x, width, effective_rows, _) in row_cards_with_geometry {
            result.push(CardRect {
                id,
                row_index,
                x,
                y,
                width,
                height: row_height,
                effective_rows,
            });
        }
        y += row_height;
        if row_index + 1 < packed.len() {
            y += gap;
        }
    }
    ArrangedLayout {
        cards: result,
        content_height: y,
    }
}

pub fn collect_row_seam_fracs(cards: &[CardConfig], exclude_row: &[CardId]) -> Vec<f64> {
    let exclude = exclude_row.iter().copied().collect::<HashSet<_>>();
    let packed = pack_card_indices(cards);
    let mut edges = Vec::new();
    for row in packed {
        let row_ids = row
            .iter()
            .filter_map(|index| cards.get(*index))
            .map(|card| card.id)
            .collect::<Vec<_>>();
        if row_ids.len() < 2 || row_ids.iter().any(|id| exclude.contains(id)) {
            continue;
        }
        let mut accumulated = 0.0;
        for card_index in row.into_iter().take(row_ids.len() - 1) {
            accumulated += cards[card_index].width.fraction();
            if accumulated > 0.05 && accumulated < 0.95 {
                edges.push(accumulated);
            }
        }
    }
    edges
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResizeSnapResult {
    pub left_fraction: f64,
    pub snapped_edge_fraction: Option<f64>,
}

pub fn snap_resize_width(
    raw_left_fraction: f64,
    left_start_edge_fraction: f64,
    min_left_fraction: f64,
    max_left_fraction: f64,
    extra_edge_targets: &[f64],
    threshold: f64,
) -> ResizeSnapResult {
    let clamped_left = raw_left_fraction.clamp(min_left_fraction, max_left_fraction);
    let min_edge = left_start_edge_fraction + min_left_fraction;
    let max_edge = left_start_edge_fraction + max_left_fraction;
    let raw_edge = left_start_edge_fraction + clamped_left;

    let mut best_edge = None;
    let mut best_distance = threshold;
    for width_target in RESIZE_SNAP_TARGETS {
        let edge_target = left_start_edge_fraction + width_target;
        if edge_target < min_edge - 0.0001 || edge_target > max_edge + 0.0001 {
            continue;
        }
        let distance = (raw_edge - edge_target).abs();
        if distance <= best_distance {
            best_distance = distance;
            best_edge = Some(edge_target.clamp(min_edge, max_edge));
        }
    }
    for edge_target in extra_edge_targets {
        if *edge_target < min_edge - 0.0001 || *edge_target > max_edge + 0.0001 {
            continue;
        }
        let distance = (raw_edge - edge_target).abs();
        if distance < best_distance {
            best_distance = distance;
            best_edge = Some(edge_target.clamp(min_edge, max_edge));
        }
    }
    match best_edge {
        Some(edge) => ResizeSnapResult {
            left_fraction: edge - left_start_edge_fraction,
            snapped_edge_fraction: Some(edge),
        },
        None => ResizeSnapResult {
            left_fraction: clamped_left,
            snapped_edge_fraction: None,
        },
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResizeSession {
    before: LayoutPreferences,
    pub left_id: CardId,
    pub right_id: Option<CardId>,
    row_inner_width: f32,
    start_x: f32,
    left_start_fraction: f64,
    left_start_edge_fraction: f64,
    pair_total_fraction: f64,
    max_left_fraction: f64,
    snap_targets: Vec<f64>,
    pub left_fraction: f64,
    pub right_fraction: f64,
    pub snapped_edge_fraction: Option<f64>,
    changed: bool,
}

impl ResizeSession {
    pub fn begin(
        layout: &LayoutPreferences,
        left_id: CardId,
        grid_width: f32,
        gap: f32,
        start_x: f32,
    ) -> Option<Self> {
        let left = layout.card(left_id)?;
        if !left.id.meta().can_resize {
            return None;
        }
        let packed = pack_card_indices(&layout.cards);
        let row = packed.into_iter().find(|row| {
            row.iter().any(|index| {
                layout
                    .cards
                    .get(*index)
                    .is_some_and(|card| card.id == left_id)
            })
        })?;
        let position = row.iter().position(|index| {
            layout
                .cards
                .get(*index)
                .is_some_and(|card| card.id == left_id)
        })?;
        let right_id = row
            .get(position + 1)
            .and_then(|index| layout.cards.get(*index))
            .filter(|card| card.id.meta().can_resize)
            .map(|card| card.id);
        let row_ids = row
            .iter()
            .filter_map(|index| layout.cards.get(*index))
            .map(|card| card.id)
            .collect::<Vec<_>>();
        let row_sum = row
            .iter()
            .filter_map(|index| layout.cards.get(*index))
            .map(|card| card.width.fraction())
            .sum::<f64>();
        let left_start_fraction = left.width.fraction();
        let left_start_edge_fraction = row_ids
            .iter()
            .take(position)
            .filter_map(|id| layout.card(*id))
            .map(|card| card.width.fraction())
            .sum::<f64>();
        let right_fraction = right_id
            .and_then(|id| layout.card(id))
            .map_or(0.0, |card| card.width.fraction());
        let track_count = row.len() + usize::from(row_sum < 1.0 - ROW_EPS);
        let row_inner_width =
            (grid_width - gap.max(0.0) * track_count.saturating_sub(1) as f32).max(1.0);
        let max_left_fraction = if right_id.is_some() {
            (left_start_fraction + right_fraction - CARD_MIN_FRAC).max(CARD_MIN_FRAC)
        } else {
            (1.0 - (row_sum - left_start_fraction)).clamp(CARD_MIN_FRAC, 1.0)
        };
        Some(Self {
            before: layout.clone(),
            left_id,
            right_id,
            row_inner_width,
            start_x,
            left_start_fraction,
            left_start_edge_fraction,
            pair_total_fraction: left_start_fraction + right_fraction,
            max_left_fraction,
            snap_targets: collect_row_seam_fracs(&layout.cards, &row_ids),
            left_fraction: left_start_fraction,
            right_fraction,
            snapped_edge_fraction: None,
            changed: false,
        })
    }

    pub fn update(&mut self, draft: &mut LayoutPreferences, x: f32, bypass_snap: bool) -> bool {
        let delta_fraction = f64::from(x - self.start_x) / f64::from(self.row_inner_width);
        let raw_left = self.left_start_fraction + delta_fraction;
        let snapped = if bypass_snap {
            ResizeSnapResult {
                left_fraction: raw_left.clamp(CARD_MIN_FRAC, self.max_left_fraction),
                snapped_edge_fraction: None,
            }
        } else {
            snap_resize_width(
                raw_left,
                self.left_start_edge_fraction,
                CARD_MIN_FRAC,
                self.max_left_fraction,
                &self.snap_targets,
                RESIZE_SNAP_THRESHOLD,
            )
        };
        if (snapped.left_fraction - self.left_fraction).abs() < 0.000_001
            && snapped.snapped_edge_fraction == self.snapped_edge_fraction
        {
            return false;
        }
        self.left_fraction = snapped.left_fraction;
        self.right_fraction = self.pair_total_fraction - snapped.left_fraction;
        self.snapped_edge_fraction = snapped.snapped_edge_fraction;
        *draft = self.before.clone();
        let left_width = CardWidth::from_fraction(self.left_fraction);
        draft.set_card_width(self.left_id, &left_width);
        if let Some(right_id) = self.right_id {
            let right_width = CardWidth::from_fraction(self.right_fraction);
            draft.set_card_width(right_id, &right_width);
        }
        self.changed = true;
        true
    }

    pub fn cancel(&mut self, draft: &mut LayoutPreferences) {
        if self.changed {
            *draft = self.before.clone();
            self.changed = false;
        }
        self.left_fraction = self.left_start_fraction;
        self.right_fraction = self.pair_total_fraction - self.left_start_fraction;
        self.snapped_edge_fraction = None;
    }

    pub fn changed(&self) -> bool {
        self.changed
    }
}

type ResizeRowContext = (Vec<CardId>, usize, Option<CardId>, f64, f64);

fn resize_row_context(layout: &LayoutPreferences, left_id: CardId) -> Option<ResizeRowContext> {
    let left = layout.card(left_id)?;
    if !left.id.meta().can_resize {
        return None;
    }
    let packed = pack_card_indices(&layout.cards);
    let row = packed.into_iter().find(|row| {
        row.iter().any(|index| {
            layout
                .cards
                .get(*index)
                .is_some_and(|card| card.id == left_id)
        })
    })?;
    let position = row.iter().position(|index| {
        layout
            .cards
            .get(*index)
            .is_some_and(|card| card.id == left_id)
    })?;
    let ids = row
        .iter()
        .filter_map(|index| layout.cards.get(*index))
        .map(|card| card.id)
        .collect::<Vec<_>>();
    let right_id = ids
        .get(position + 1)
        .copied()
        .filter(|id| id.meta().can_resize);
    let row_sum = ids
        .iter()
        .filter_map(|id| layout.card(*id))
        .map(|card| card.width.fraction())
        .sum::<f64>();
    Some((ids, position, right_id, left.width.fraction(), row_sum))
}

pub fn resize_pair_by_key(
    layout: &mut LayoutPreferences,
    left_id: CardId,
    key: &str,
    coarse: bool,
) -> bool {
    let Some((_, _, right_id, left_fraction, row_sum)) = resize_row_context(layout, left_id) else {
        return false;
    };
    let right_fraction = right_id
        .and_then(|id| layout.card(id))
        .map_or(0.0, |card| card.width.fraction());
    let pair_total = left_fraction + right_fraction;
    let max_left = if right_id.is_some() {
        (pair_total - CARD_MIN_FRAC).max(CARD_MIN_FRAC)
    } else {
        (1.0 - (row_sum - left_fraction)).clamp(CARD_MIN_FRAC, 1.0)
    };
    let step = if coarse { 0.05 } else { 0.01 };
    let next = match key {
        "left" => left_fraction - step,
        "right" => left_fraction + step,
        "home" => CARD_MIN_FRAC,
        "end" => max_left,
        _ => return false,
    }
    .clamp(CARD_MIN_FRAC, max_left);
    let left_width = CardWidth::from_fraction(next);
    let mut changed = layout.set_card_width(left_id, &left_width);
    if let Some(right_id) = right_id {
        let right_width = CardWidth::from_fraction((pair_total - next).max(CARD_MIN_FRAC));
        changed |= layout.set_card_width(right_id, &right_width);
    }
    changed
}

pub fn reset_resize_pair(layout: &mut LayoutPreferences, left_id: CardId) -> bool {
    let Some((_, _, right_id, left_fraction, _)) = resize_row_context(layout, left_id) else {
        return false;
    };
    let pair_total = left_fraction
        + right_id
            .and_then(|id| layout.card(id))
            .map_or(0.0, |card| card.width.fraction());
    let default_left = default_card_width(left_id);
    let mut changed = layout.set_card_width(left_id, &default_left);
    if let Some(right_id) = right_id {
        let default_right = default_card_width(right_id).fraction();
        let default_sum = default_left.fraction() + default_right;
        let next_left = if default_sum > 0.0 {
            ((default_left.fraction() / default_sum) * pair_total).clamp(
                CARD_MIN_FRAC,
                (pair_total - CARD_MIN_FRAC).max(CARD_MIN_FRAC),
            )
        } else {
            default_left.fraction()
        };
        let left_width = CardWidth::from_fraction(next_left);
        changed |= layout.set_card_width(left_id, &left_width);
        let right_width = CardWidth::from_fraction((pair_total - next_left).max(CARD_MIN_FRAC));
        changed |= layout.set_card_width(right_id, &right_width);
    }
    changed
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReorderSession {
    pub card_id: CardId,
    pub start_x: f64,
    pub start_y: f64,
    pub active: bool,
    pub target_id: Option<CardId>,
}

impl ReorderSession {
    pub fn begin(card_id: CardId, start_x: f64, start_y: f64) -> Self {
        Self {
            card_id,
            start_x,
            start_y,
            active: false,
            target_id: None,
        }
    }

    pub fn update(&mut self, layout: &ArrangedLayout, x: f64, y: f64) -> bool {
        if !self.active
            && ((x - self.start_x).powi(2) + (y - self.start_y).powi(2)).sqrt()
                < DRAG_MOVE_THRESHOLD
        {
            return false;
        }
        self.active = true;
        let next_target = layout
            .hit_test(x, y, Some(self.card_id))
            .or_else(|| layout.nearest_target(x, y, Some(self.card_id)));
        if next_target == self.target_id {
            return false;
        }
        self.target_id = next_target;
        true
    }

    pub fn finish(mut self, draft: &mut LayoutPreferences) -> bool {
        let target = self.target_id.take();
        self.active = false;
        target.is_some_and(|target| draft.move_visible_to(self.card_id, target))
    }

    pub fn cancel(&mut self) {
        self.active = false;
        self.target_id = None;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutEditSession {
    original: LayoutPreferences,
    draft: LayoutPreferences,
}

impl LayoutEditSession {
    pub fn begin(saved: &LayoutPreferences) -> Self {
        let original = saved.clone().normalized();
        Self {
            draft: original.clone(),
            original,
        }
    }

    pub fn draft(&self) -> &LayoutPreferences {
        &self.draft
    }

    pub fn draft_mut(&mut self) -> &mut LayoutPreferences {
        &mut self.draft
    }

    pub fn restore_defaults(&mut self) {
        self.draft.reset();
    }

    pub fn cancel(self) -> LayoutPreferences {
        self.original
    }

    pub fn finish(self) -> LayoutPreferences {
        self.draft.normalized()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card_width(value: &str) -> CardWidth {
        CardWidth::parse(value).expect("valid width")
    }

    fn only_visible(ids: &[CardId]) -> LayoutPreferences {
        let mut layout = LayoutPreferences::default();
        for card in &mut layout.cards {
            card.visible = ids.contains(&card.id);
        }
        layout
    }

    #[test]
    fn catalog_and_default_order_match_the_original_dashboard() {
        let layout = LayoutPreferences::default();
        assert_eq!(layout.cards.len(), 16);
        assert_eq!(
            layout
                .cards
                .iter()
                .filter(|card| card.visible)
                .map(|card| card.id.id())
                .collect::<Vec<_>>(),
            ["metrics", "trend", "models", "sessions", "projects"]
        );
        let order = layout
            .cards
            .iter()
            .map(|card| card.id.id())
            .collect::<Vec<_>>();
        assert_eq!(
            order,
            [
                "metrics",
                "trend",
                "models",
                "sessions",
                "sources",
                "budget",
                "integrity",
                "tools",
                "projects",
                "quotas",
                "cost",
                "efficiency",
                "devices",
                "activity",
                "resets",
                "subscription_roi",
            ]
        );
        assert_eq!(layout.card(CardId::Trend).unwrap().width.as_str(), "58.3%");
        assert_eq!(layout.card(CardId::Models).unwrap().width.as_str(), "41.7%");
        assert_eq!(
            layout.card(CardId::Sessions).unwrap().width.as_str(),
            "58.3%"
        );
        assert_eq!(
            layout.card(CardId::Projects).unwrap().width.as_str(),
            "41.7%"
        );
        assert!(!CardId::Metrics.meta().can_resize);
        assert!(!CardId::Integrity.meta().can_resize);
        assert!(CardId::Cost.meta().can_set_rows);
        assert!(!CardId::Efficiency.meta().can_set_rows);
    }

    #[test]
    fn widths_round_trip_and_clamp_like_the_reference() {
        assert_eq!(card_width("1/3").column_span(), 8);
        assert_eq!(card_width("1/2").column_span(), 12);
        assert_eq!(card_width("2/3").column_span(), 16);
        assert_eq!(card_width("full").column_span(), 24);
        assert_eq!(card_width("10/24").column_span(), 10);
        assert_eq!(CardWidth::from_span(10).as_str(), "10/24");
        assert_eq!(CardWidth::from_span(2).as_str(), "6/24");
        assert_eq!(CardWidth::from_span(99).as_str(), "full");
        assert_eq!(card_width("58.3%").percent_label(), "58%");
        assert_eq!(CardWidth::from_fraction(0.583).as_str(), "58.3%");
        assert_eq!(CardWidth::from_fraction(0.1).as_str(), "20%");
        assert!(CardWidth::parse("5/24").is_none());
        assert!(CardWidth::parse("19.5%").is_none());
        assert!(CardWidth::parse("50.55%").is_none());
        assert_eq!(width_px_to_card_span(593.0, 1200.0, 14.0), 12);
        assert_eq!(width_px_to_card_span(391.0, 1200.0, 14.0), 8);
        assert_eq!(width_px_to_card_span(100.0, 1200.0, 14.0), 6);
    }

    #[test]
    fn row_packing_and_column_tracks_keep_exact_totals() {
        let mut layout = only_visible(&[
            CardId::Metrics,
            CardId::Trend,
            CardId::Models,
            CardId::Sessions,
            CardId::Sources,
        ]);
        layout.set_card_width(CardId::Trend, &card_width("58.3%"));
        layout.set_card_width(CardId::Models, &card_width("41.7%"));
        let rows = pack_card_indices(&layout.cards)
            .into_iter()
            .map(|row| {
                row.into_iter()
                    .map(|index| layout.cards[index].id)
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            rows,
            vec![
                vec![CardId::Metrics],
                vec![CardId::Trend, CardId::Models],
                vec![CardId::Sessions, CardId::Sources],
            ]
        );
        let row_cards = rows[1]
            .iter()
            .filter_map(|id| layout.card(*id))
            .collect::<Vec<_>>();
        let tracks = build_row_tracks(&row_cards, None);
        assert_eq!(tracks.len(), 2);
        assert_eq!(
            tracks
                .iter()
                .map(|track| track.width_column_units)
                .sum::<u32>(),
            24_000
        );
        assert_eq!(
            tracks.last().unwrap().start_column_units + tracks.last().unwrap().width_column_units,
            24_000
        );
        assert!((tracks[0].width_columns() - 13.992).abs() < 0.0001);
        assert!((tracks[1].width_columns() - 10.008).abs() < 0.0001);

        let partial = only_visible(&[CardId::Trend, CardId::Models]);
        let mut partial = partial;
        partial.set_card_width(CardId::Trend, &card_width("1/3"));
        partial.set_card_width(CardId::Models, &card_width("1/3"));
        let partial_cards = partial.visible_cards();
        let partial_tracks = build_row_tracks(&partial_cards, None);
        assert_eq!(partial_tracks.len(), 3);
        assert_eq!(partial_tracks[2].card_id, None);
        assert_eq!(
            partial_tracks
                .iter()
                .map(|track| track.width_column_units)
                .sum::<u32>(),
            24_000
        );
    }

    #[test]
    fn arrangement_deducts_gaps_and_assigns_rounding_remainder_to_last_track() {
        let mut layout = only_visible(&[
            CardId::Trend,
            CardId::Models,
            CardId::Sessions,
            CardId::Sources,
        ]);
        layout.set_gap(14);
        layout.set_card_width(CardId::Trend, &card_width("2/3"));
        layout.set_card_width(CardId::Models, &card_width("1/3"));
        let arranged = arrange_cards(&layout, 1003.0, 14.0, |_, rows, _| {
            70.0 + rows as f32 * 20.0
        });
        assert_eq!(arranged.cards.len(), 4);
        let first_row = arranged
            .cards
            .iter()
            .filter(|card| card.row_index == 0)
            .collect::<Vec<_>>();
        assert_eq!(first_row.len(), 2);
        assert!((first_row[0].x - 0.0).abs() < 0.01);
        let end = first_row[1].x + first_row[1].width;
        assert!((end - 1003.0).abs() < 0.02);
        assert!((first_row[1].x - (first_row[0].width + 14.0)).abs() < 0.02);
        assert!((arranged.content_height - (170.0 * 2.0 + 14.0)).abs() < 0.01);
    }

    #[test]
    fn visible_reordering_ignores_hidden_cards_and_cross_row_drag_is_by_id() {
        let mut layout = only_visible(&[CardId::Metrics, CardId::Trend, CardId::Models]);
        let hidden_index = layout
            .cards
            .iter()
            .position(|card| card.id == CardId::Sessions)
            .unwrap();
        assert!(!layout.cards[hidden_index].visible);
        assert!(layout.move_visible(CardId::Models, -1));
        assert_eq!(
            layout
                .visible_cards()
                .iter()
                .map(|card| card.id)
                .collect::<Vec<_>>(),
            [CardId::Metrics, CardId::Models, CardId::Trend]
        );
        assert!(layout.cards[hidden_index].id == CardId::Sessions);

        let arranged = arrange_cards(&layout, 900.0, 14.0, |_, rows, _| 80.0 + rows as f32 * 30.0);
        let target = arranged
            .cards
            .iter()
            .find(|card| card.id == CardId::Metrics)
            .unwrap();
        let mut drag = ReorderSession::begin(CardId::Trend, 10.0, 400.0);
        assert!(!drag.update(&arranged, 12.0, 402.0));
        assert!(drag.update(
            &arranged,
            f64::from(target.x + target.width / 2.0),
            f64::from(target.y + target.height / 2.0)
        ));
        assert_eq!(drag.target_id, Some(CardId::Metrics));
        assert!(drag.finish(&mut layout));
        assert_eq!(
            layout
                .visible_cards()
                .iter()
                .map(|card| card.id)
                .collect::<Vec<_>>(),
            [CardId::Trend, CardId::Metrics, CardId::Models]
        );
    }

    #[test]
    fn resize_preserves_pair_total_respects_minimum_and_snaps() {
        let mut layout = only_visible(&[CardId::Trend, CardId::Models]);
        layout.set_card_width(CardId::Trend, &card_width("58.3%"));
        layout.set_card_width(CardId::Models, &card_width("41.7%"));
        let mut resize = ResizeSession::begin(&layout, CardId::Trend, 1000.0, 14.0, 500.0).unwrap();
        assert_eq!(resize.right_id, Some(CardId::Models));
        let inner_width = 986.0;
        resize.update(&mut layout, 500.0 + inner_width as f32 * 0.009, false);
        let pair = layout.card(CardId::Trend).unwrap().width.fraction()
            + layout.card(CardId::Models).unwrap().width.fraction();
        assert!((pair - 1.0).abs() < 0.002);
        assert!(layout.card(CardId::Models).unwrap().width.fraction() >= CARD_MIN_FRAC - 0.001);
        let mut canceled = layout.clone();
        resize.cancel(&mut canceled);
        assert_eq!(
            canceled.card(CardId::Trend).unwrap().width.as_str(),
            "58.3%"
        );
        assert_eq!(
            canceled.card(CardId::Models).unwrap().width.as_str(),
            "41.7%"
        );
    }

    #[test]
    fn resize_snaps_to_other_row_seams_and_supports_keyboard_reset() {
        let mut layout = only_visible(&[
            CardId::Trend,
            CardId::Models,
            CardId::Sessions,
            CardId::Sources,
        ]);
        layout.set_card_width(CardId::Trend, &card_width("2/3"));
        layout.set_card_width(CardId::Models, &card_width("1/3"));
        layout.set_card_width(CardId::Sessions, &card_width("58.3%"));
        layout.set_card_width(CardId::Sources, &card_width("41.7%"));
        let row_ids = [CardId::Trend, CardId::Models];
        let seams = collect_row_seam_fracs(&layout.cards, &row_ids);
        assert_eq!(seams.len(), 1);
        assert!((seams[0] - 0.583).abs() < 0.001);
        let snapped = snap_resize_width(0.576, 0.0, 0.2, 0.8, &seams, RESIZE_SNAP_THRESHOLD);
        assert!((snapped.left_fraction - 0.583).abs() < 0.001);
        assert!(snapped.snapped_edge_fraction.is_some());

        let mut keyboard = only_visible(&[CardId::Trend, CardId::Models]);
        keyboard.set_card_width(CardId::Trend, &card_width("2/3"));
        keyboard.set_card_width(CardId::Models, &card_width("1/3"));
        let before = keyboard.card(CardId::Trend).unwrap().width.fraction()
            + keyboard.card(CardId::Models).unwrap().width.fraction();
        assert!(resize_pair_by_key(
            &mut keyboard,
            CardId::Trend,
            "right",
            true
        ));
        let after = keyboard.card(CardId::Trend).unwrap().width.fraction()
            + keyboard.card(CardId::Models).unwrap().width.fraction();
        assert!((before - after).abs() < 0.01);
        assert!(reset_resize_pair(&mut keyboard, CardId::Trend));
        assert_eq!(
            keyboard.card(CardId::Trend).unwrap().width.as_str(),
            "58.3%"
        );
        assert_eq!(
            keyboard.card(CardId::Models).unwrap().width.as_str(),
            "41.7%"
        );
    }

    #[test]
    fn edit_session_keeps_draft_isolated_until_finish() {
        let saved = LayoutPreferences::default();
        let mut edit = LayoutEditSession::begin(&saved);
        assert!(edit.draft_mut().set_card_rows(CardId::Models, 9));
        assert!(edit.draft_mut().set_gap(22));
        assert!(edit.draft_mut().set_visibility(CardId::Budget, true));
        assert_eq!(saved.card(CardId::Models).unwrap().rows, None);
        let canceled = edit.cancel();
        assert_eq!(canceled, saved);

        let mut edit = LayoutEditSession::begin(&saved);
        edit.draft_mut().set_card_rows(CardId::Models, 8);
        edit.restore_defaults();
        assert_eq!(edit.finish(), LayoutPreferences::default());
    }

    #[test]
    fn resize_cancel_restores_pair_before_a_new_reorder() {
        let saved = LayoutPreferences::default();
        let mut edit = LayoutEditSession::begin(&saved);
        let mut resize =
            ResizeSession::begin(edit.draft(), CardId::Trend, 1000.0, 14.0, 500.0).unwrap();
        assert!(resize.update(edit.draft_mut(), 600.0, false));
        assert_ne!(edit.draft(), &saved);
        resize.cancel(edit.draft_mut());
        assert_eq!(edit.draft(), &saved);

        assert!(edit.draft_mut().move_visible(CardId::Sessions, -1));
        assert_eq!(
            edit.draft()
                .visible_cards()
                .iter()
                .map(|card| card.id)
                .collect::<Vec<_>>(),
            [
                CardId::Metrics,
                CardId::Trend,
                CardId::Sessions,
                CardId::Models,
                CardId::Projects,
            ]
        );
        assert_eq!(
            edit.draft().card(CardId::Trend).unwrap().width.as_str(),
            "58.3%"
        );
        assert_eq!(
            edit.draft().card(CardId::Models).unwrap().width.as_str(),
            "41.7%"
        );
    }

    #[test]
    fn all_sixteen_cards_respect_capabilities_visibility_and_reset() {
        let mut layout = LayoutPreferences::default();
        assert_eq!(CardId::ALL.len(), 16);
        for id in CardId::ALL {
            if !layout.card(id).unwrap().visible {
                assert!(layout.set_visibility(id, true));
            }
            let meta = id.meta();
            if meta.can_resize {
                let current = layout.card(id).unwrap().width.clone();
                let target = if current.as_str() == "full" {
                    card_width("1/3")
                } else {
                    card_width("full")
                };
                assert!(layout.set_card_width(id, &target), "{id} width");
            } else {
                assert!(!layout.set_card_width(id, &card_width("1/2")));
            }
            if meta.can_set_rows {
                assert!(layout.set_card_rows(id, 8), "{id} rows");
            } else {
                assert!(!layout.set_card_rows(id, 8));
            }
            assert!(layout.set_visibility(id, false), "{id} hide");
        }
        assert!(layout.visible_cards().is_empty());
        for id in CardId::ALL {
            assert!(layout.set_visibility(id, true), "{id} show");
        }
        assert_eq!(layout.visible_cards().len(), 16);
        assert!(layout.move_visible(CardId::SubscriptionRoi, -1));
        assert!(layout.move_visible(CardId::Metrics, 1));
        layout.reset();
        assert_eq!(layout, LayoutPreferences::default());
    }

    #[test]
    fn preference_normalization_recovers_unknown_duplicates_missing_and_invalid_values() {
        let mut cards = vec![
            CardConfig {
                id: CardId::Trend,
                visible: true,
                width: card_width("14/24"),
                rows: Some(99),
            },
            CardConfig {
                id: CardId::Trend,
                visible: false,
                width: card_width("full"),
                rows: None,
            },
            CardConfig {
                id: CardId::Unknown,
                visible: true,
                width: card_width("full"),
                rows: None,
            },
            CardConfig {
                id: CardId::Metrics,
                visible: false,
                width: card_width("1/3"),
                rows: Some(4),
            },
            CardConfig {
                id: CardId::Models,
                visible: true,
                width: CardWidth("3/24".to_owned()),
                rows: Some(0),
            },
        ];
        cards.push(CardConfig::new(CardId::Sessions, true, card_width("1/2")));
        let normalized = LayoutPreferences {
            cards,
            gap: 19,
            default_rows: 80,
        }
        .normalized();
        assert_eq!(normalized.cards.len(), 16);
        assert_eq!(
            normalized
                .cards
                .iter()
                .filter(|card| card.id == CardId::Trend)
                .count(),
            1
        );
        assert_eq!(
            normalized.card(CardId::Trend).unwrap().width.as_str(),
            "14/24"
        );
        assert_eq!(normalized.card(CardId::Trend).unwrap().rows, None);
        assert_eq!(
            normalized.card(CardId::Metrics).unwrap().width.as_str(),
            "full"
        );
        assert_eq!(normalized.card(CardId::Metrics).unwrap().rows, None);
        assert_eq!(
            normalized.card(CardId::Models).unwrap().width.as_str(),
            "41.7%"
        );
        assert_eq!(normalized.card(CardId::Models).unwrap().rows, None);
        assert_eq!(
            normalized.card(CardId::Sessions).unwrap().width.as_str(),
            "1/2"
        );
        assert!(normalized.card(CardId::Budget).is_some());
        assert_eq!(normalized.gap, 14);
        assert_eq!(normalized.default_rows, 5);
        assert!(!normalized
            .cards
            .iter()
            .any(|card| card.id == CardId::Unknown));
    }

    #[test]
    fn row_steps_and_visibility_are_bounded() {
        let mut layout = LayoutPreferences::default();
        assert!(layout.step_card_rows(CardId::Models, -99));
        assert_eq!(layout.card(CardId::Models).unwrap().rows, Some(1));
        assert!(!layout.step_card_rows(CardId::Models, -1));
        assert!(layout.step_card_rows(CardId::Models, 99));
        assert_eq!(layout.card(CardId::Models).unwrap().rows, Some(30));
        assert!(!layout.step_card_rows(CardId::Models, 1));
        assert!(!layout.set_card_rows(CardId::Metrics, 5));
        assert!(!layout.set_card_width(CardId::Metrics, &card_width("1/2")));
        assert!(!layout.set_gap(15));
        assert!(layout.set_gap(22));
        assert!(layout.set_visibility(CardId::Models, false));
        assert!(!layout.set_visibility(CardId::Models, false));
    }
}
