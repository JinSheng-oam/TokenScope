use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::layout::LayoutPreferences;
use crate::trend::{
    normalize_heatmap_config, normalize_tooltip_fields, HeatmapConfig, TooltipField,
};

pub const PREFERENCES_VERSION: u32 = 2;
const DEFAULT_FILE_NAME: &str = "preferences.json";
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillPreferences {
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub management: std::collections::BTreeMap<String, bool>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub sync_modes: std::collections::BTreeMap<String, String>,
    pub view_mode: String,
    pub sort_mode: u8,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub collapsed_groups: Vec<String>,
    pub last_checked_at_ms: Option<i64>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub last_updated: std::collections::BTreeMap<String, i64>,
}

impl Default for SkillPreferences {
    fn default() -> Self {
        Self {
            management: Default::default(),
            sync_modes: Default::default(),
            view_mode: "grid".to_owned(),
            sort_mode: 0,
            collapsed_groups: Vec::new(),
            last_checked_at_ms: None,
            last_updated: Default::default(),
        }
    }
}

impl SkillPreferences {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    fn normalized(mut self) -> Self {
        if !matches!(self.view_mode.as_str(), "grid" | "list" | "grouped") {
            self.view_mode = "grid".to_owned();
        }
        self.sort_mode = self.sort_mode.min(6);
        self.sync_modes
            .retain(|_, v| matches!(v.as_str(), "link" | "copy"));
        self.management.retain(|k, _| k.starts_with("skill:"));
        self.collapsed_groups.sort();
        self.collapsed_groups.dedup();
        self
    }

    pub fn sync_mode_for(&self, provider: &str) -> &str {
        self.sync_modes
            .get(provider)
            .map(String::as_str)
            .filter(|v| matches!(*v, "link" | "copy"))
            .unwrap_or("link")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct McpPreferences {
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub management: std::collections::BTreeMap<String, bool>,
    pub list_view: bool,
}

impl McpPreferences {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    fn normalized(mut self) -> Self {
        self.management.retain(|k, _| k.starts_with("mcp:"));
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SharePreferences {
    pub theme: i32,
    pub layout: i32,
    pub trend: i32,
    pub limit: i32,
    pub author: String,
    pub title: String,
    pub flags: Vec<bool>,
}

impl Default for SharePreferences {
    fn default() -> Self {
        Self {
            theme: 0,
            layout: 0,
            trend: 0,
            limit: 5,
            author: String::new(),
            title: String::new(),
            flags: vec![true, true, true, true, true, true, true, false, false],
        }
    }
}

impl SharePreferences {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    fn normalized(mut self) -> Self {
        self.theme = self.theme.clamp(0, 3);
        self.layout = self.layout.clamp(0, 2);
        self.trend = self.trend.clamp(0, 2);
        if !matches!(self.limit, 3 | 5) {
            self.limit = 5;
        }
        self.author = self.author.chars().take(64).collect();
        self.title = self.title.chars().take(64).collect();
        if self.flags.len() != 9 {
            self.flags = Self::default().flags;
        }
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnalysisPreferences {
    pub models_size: usize,
    pub projects_size: usize,
    pub tools_size: usize,
    pub sessions_size: usize,
    pub activity_size: usize,
}

impl Default for AnalysisPreferences {
    fn default() -> Self {
        Self {
            models_size: 4,
            projects_size: 12,
            tools_size: 12,
            sessions_size: 7,
            activity_size: 4,
        }
    }
}

impl AnalysisPreferences {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    fn normalized(mut self) -> Self {
        if !matches!(self.models_size, 4 | 8 | 15 | 30) {
            self.models_size = 4;
        }
        if !matches!(self.projects_size, 12 | 20 | 30 | 50) {
            self.projects_size = 12;
        }
        if !matches!(self.tools_size, 12 | 20 | 30 | 50) {
            self.tools_size = 12;
        }
        if !matches!(self.sessions_size, 7 | 10 | 15 | 20 | 50 | 100) {
            self.sessions_size = 7;
        }
        if !matches!(self.activity_size, 4 | 8 | 15 | 30) {
            self.activity_size = 4;
        }
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(crate) pricing:
        std::collections::BTreeMap<String, tokenscope_local_store::PricingPreferences>,
    pub version: u32,
    pub display: DisplayPreferences,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(crate) accounts: std::collections::BTreeMap<String, crate::finance::Config>,
    pub tooltip_fields: Vec<TooltipField>,
    pub heatmap: HeatmapConfig,
    pub layout: LayoutPreferences,
    #[serde(skip_serializing_if = "SkillPreferences::is_default")]
    pub skills: SkillPreferences,
    #[serde(skip_serializing_if = "McpPreferences::is_default")]
    pub mcp: McpPreferences,
    #[serde(skip_serializing_if = "SharePreferences::is_default")]
    pub share: SharePreferences,
    #[serde(skip_serializing_if = "AnalysisPreferences::is_default")]
    pub analysis: AnalysisPreferences,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplayPreferences {
    pub price_rows: usize,
    pub rate_online: bool,
    pub online_quote: Option<crate::pricing::Quote>,
    pub theme: String,
    pub visual: bool,
    pub scale_percent: u16,
    pub currency_cny: Option<bool>,
    pub privacy: bool,
    pub collapsed: bool,
    pub heatmap_view: bool,
    pub billing_day: u8,
    pub horizontal: bool,
    pub toolbox: bool,
    pub typeface: u8,
    pub wait_inclusive: bool,
    pub rolling: bool,
    pub refresh_seconds: u32,
    pub low_memory: bool,
    pub auto_check_updates: bool,
    pub ignored_update_version: String,
    pub last_update_check_ms: Option<i64>,
    pub rate_millionths: u64,
    pub cny_decimals: u8,
    pub usd_decimals: u8,
}

impl Default for DisplayPreferences {
    fn default() -> Self {
        Self {
            theme: "light".to_owned(),
            price_rows: 10,
            rate_online: false,
            online_quote: None,
            visual: true,
            scale_percent: 100,
            currency_cny: None,
            privacy: false,
            collapsed: false,
            heatmap_view: false,
            billing_day: 1,
            horizontal: false,
            toolbox: true,
            typeface: 0,
            wait_inclusive: false,
            rolling: false,
            refresh_seconds: 300,
            low_memory: true,
            auto_check_updates: true,
            ignored_update_version: String::new(),
            last_update_check_ms: None,
            rate_millionths: crate::format::DisplayCurrency::DEFAULT_CNY_RATE_MILLIONTHS,
            cny_decimals: 0,
            usd_decimals: 2,
        }
    }
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            version: PREFERENCES_VERSION,
            pricing: Default::default(),
            accounts: Default::default(),
            display: DisplayPreferences::default(),
            tooltip_fields: crate::trend::DEFAULT_TOOLTIP_FIELDS.to_vec(),
            heatmap: HeatmapConfig::default(),
            layout: LayoutPreferences::default(),
            skills: SkillPreferences::default(),
            mcp: McpPreferences::default(),
            share: SharePreferences::default(),
            analysis: AnalysisPreferences::default(),
        }
    }
}

impl Preferences {
    pub fn normalized(mut self) -> Self {
        self.version = PREFERENCES_VERSION;
        if !crate::pricing::SIZES.contains(&self.display.price_rows) {
            self.display.price_rows = 10;
        }
        if !self
            .display
            .online_quote
            .as_ref()
            .is_some_and(|quote| quote.timestamp > 0 && (1..=1_000_000_000).contains(&quote.rate))
        {
            self.display.online_quote = None;
            self.display.rate_online = false;
        }
        self.display.scale_percent = (self.display.scale_percent.clamp(90, 130) + 5) / 10 * 10;
        if self.display.typeface > 7 {
            self.display.typeface = 0;
        }
        self.display.usd_decimals = self.display.usd_decimals.min(6);
        self.display.cny_decimals = self.display.cny_decimals.min(6);
        if !(1..=1_000_000_000).contains(&self.display.rate_millionths) {
            self.display.rate_millionths =
                crate::format::DisplayCurrency::DEFAULT_CNY_RATE_MILLIONTHS;
        }
        if !matches!(self.display.refresh_seconds, 0 | 15 | 30 | 60 | 300 | 900) {
            self.display.refresh_seconds = 300;
        }
        self.display.billing_day = self.display.billing_day.clamp(1, 31);
        if !matches!(self.display.theme.as_str(), "dark" | "light" | "system") {
            self.display.theme = "light".to_owned();
        }
        self.display.ignored_update_version = self
            .display
            .ignored_update_version
            .trim()
            .chars()
            .take(64)
            .collect();
        self.tooltip_fields = normalize_tooltip_fields(self.tooltip_fields);
        self.heatmap = normalize_heatmap_config(self.heatmap);
        self.layout = self.layout.normalized();
        self.skills = self.skills.normalized();
        self.mcp = self.mcp.normalized();
        self.share = self.share.normalized();
        self.analysis = self.analysis.normalized();
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadOutcome {
    pub preferences: Preferences,
    pub warning: Option<String>,
    pub preserved_copy: Option<PathBuf>,
}

pub fn default_path() -> Result<PathBuf, String> {
    #[cfg(target_os = "windows")]
    {
        if let Some(root) = std::env::var_os("LOCALAPPDATA") {
            return Ok(PathBuf::from(root)
                .join("TokenScopeNative")
                .join(DEFAULT_FILE_NAME));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(root) = std::env::var_os("HOME") {
            return Ok(PathBuf::from(root)
                .join("Library")
                .join("Application Support")
                .join("TokenScopeNative")
                .join(DEFAULT_FILE_NAME));
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Some(root) = std::env::var_os("XDG_CONFIG_HOME") {
            return Ok(PathBuf::from(root)
                .join("tokenscope-native")
                .join(DEFAULT_FILE_NAME));
        }
        if let Some(root) = std::env::var_os("HOME") {
            return Ok(PathBuf::from(root)
                .join(".config")
                .join("tokenscope-native")
                .join(DEFAULT_FILE_NAME));
        }
    }
    Err("无法确定原生偏好目录".to_owned())
}

pub fn load_from_path(path: &Path) -> LoadOutcome {
    match fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str::<Preferences>(&text) {
            Ok(preferences) if preferences.version <= PREFERENCES_VERSION => LoadOutcome {
                preferences: preferences.normalized(),
                warning: None,
                preserved_copy: None,
            },
            Ok(preferences) => {
                let preserved = preserve_corrupt_copy(path);
                LoadOutcome {
                    preferences: Preferences::default(),
                    warning: Some(format!(
                        "偏好文件版本 {} 不受支持，已使用默认值",
                        preferences.version
                    )),
                    preserved_copy: preserved,
                }
            }
            Err(_) => {
                let preserved = preserve_corrupt_copy(path);
                LoadOutcome {
                    preferences: Preferences::default(),
                    warning: Some("偏好文件无法解析，已保留原件并回退默认值".to_owned()),
                    preserved_copy: preserved,
                }
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let mut migrated = Preferences::default();
            if let Ok(legacy_dir) = crate::paths::config_dir() {
                if let Ok(raw) = fs::read_to_string(legacy_dir.join("theme-preference.txt")) {
                    let t = raw.trim().to_ascii_lowercase();
                    if matches!(t.as_str(), "dark" | "light" | "system") {
                        migrated.display.theme = t;
                    }
                }
                if let Ok(raw) = fs::read_to_string(legacy_dir.join("low-memory-mode.txt")) {
                    let v = raw.trim().to_ascii_lowercase();
                    if v == "true" || v == "1" {
                        migrated.display.low_memory = true;
                    } else if v == "false" || v == "0" {
                        migrated.display.low_memory = false;
                    }
                }
            }
            LoadOutcome {
                preferences: migrated.normalized(),
                warning: None,
                preserved_copy: None,
            }
        }
        Err(error) => LoadOutcome {
            preferences: Preferences::default(),
            warning: Some(format!("无法读取偏好文件，已使用默认值：{error}")),
            preserved_copy: None,
        },
    }
}

pub fn save_to_path(path: &Path, preferences: &Preferences) -> Result<(), String> {
    save_json(path, &preferences.clone().normalized())
}

pub(crate) fn save_json(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "偏好文件缺少父目录".to_owned())?;
    fs::create_dir_all(parent).map_err(|error| format!("无法创建偏好目录：{error}"))?;
    let json =
        serde_json::to_vec_pretty(value).map_err(|error| format!("无法序列化偏好：{error}"))?;
    let temp = unique_temp_path(parent, path);
    let write_result = (|| -> Result<(), String> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|error| format!("无法创建临时偏好文件：{error}"))?;
        file.write_all(&json)
            .map_err(|error| format!("无法写入临时偏好文件：{error}"))?;
        file.write_all(b"\n")
            .map_err(|error| format!("无法写入临时偏好文件：{error}"))?;
        file.sync_all()
            .map_err(|error| format!("无法同步临时偏好文件：{error}"))?;
        drop(file);
        fs::rename(&temp, path).map_err(|error| format!("无法替换偏好文件：{error}"))
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    write_result
}

fn unique_temp_path(parent: &Path, destination: &Path) -> PathBuf {
    let sequence = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
    let stem = destination
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(DEFAULT_FILE_NAME);
    parent.join(format!(".{stem}.tmp-{}-{sequence}", std::process::id()))
}

fn preserve_corrupt_copy(path: &Path) -> Option<PathBuf> {
    let parent = path.parent()?;
    let file_name = path.file_name()?.to_string_lossy();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_millis();
    for attempt in 0..1000_u32 {
        let candidate = parent.join(format!(
            "{file_name}.corrupt-{stamp}-{}-{attempt}",
            std::process::id()
        ));
        if fs::copy(path, &candidate).is_ok() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trend::{
        parse_tooltip_fields, HeatmapColorScheme, HeatmapRangeMode, HeatmapThresholdMode,
    };

    fn temp_path(label: &str) -> PathBuf {
        let sequence = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
        std::env::temp_dir().join(format!(
            "tokenscope-native-{label}-{}-{sequence}",
            std::process::id()
        ))
    }

    #[test]
    fn missing_file_loads_defaults_without_creating_anything() {
        let directory = temp_path("missing");
        let path = directory.join("preferences.json");
        let outcome = load_from_path(&path);
        assert_eq!(outcome.preferences, Preferences::default());
        assert!(outcome.warning.is_none());
        assert!(!path.exists());
    }

    #[test]
    fn save_and_load_are_versioned_normalized_and_leave_no_temp_file() {
        let directory = temp_path("roundtrip");
        let path = directory.join("preferences.json");
        let preferences = Preferences {
            version: 99,
            pricing: Default::default(),
            accounts: Default::default(),
            display: DisplayPreferences::default(),
            tooltip_fields: parse_tooltip_fields(&[
                "cost".into(),
                "total".into(),
                "cost".into(),
                "unknown".into(),
            ]),
            heatmap: HeatmapConfig {
                range: HeatmapRangeMode::Custom,
                custom_days: -10,
                threshold_mode: HeatmapThresholdMode::Custom,
                custom_thresholds_tokens: [60_000_000, 5_000_000, 20_000_000],
                color_scheme: HeatmapColorScheme::Cyan,
                custom_color: "#BADA55".into(),
            },
            layout: {
                let mut layout = LayoutPreferences::default();
                layout.set_gap(22);
                layout.set_card_rows(crate::layout::CardId::Models, 8);
                layout
            },
            skills: SkillPreferences::default(),
            mcp: McpPreferences::default(),
            share: SharePreferences::default(),
            analysis: AnalysisPreferences::default(),
        };
        save_to_path(&path, &preferences).unwrap();
        let outcome = load_from_path(&path);
        assert!(outcome.warning.is_none());
        assert_eq!(outcome.preferences.version, PREFERENCES_VERSION);
        assert_eq!(
            outcome.preferences.tooltip_fields,
            vec![TooltipField::Total, TooltipField::Cost]
        );
        assert_eq!(outcome.preferences.heatmap.custom_days, 7);
        assert_eq!(
            outcome.preferences.heatmap.custom_thresholds_tokens,
            [5_000_000, 20_000_000, 60_000_000]
        );
        assert_eq!(outcome.preferences.heatmap.custom_color, "#bada55");
        assert_eq!(outcome.preferences.layout.gap, 22);
        assert_eq!(
            outcome
                .preferences
                .layout
                .card(crate::layout::CardId::Models)
                .unwrap()
                .rows,
            Some(8)
        );
        let entries = fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
            .collect::<Vec<_>>();
        assert_eq!(entries, vec!["preferences.json"]);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn corrupt_file_is_preserved_and_falls_back_to_defaults() {
        let directory = temp_path("corrupt");
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("preferences.json");
        let original = b"{ not-json";
        fs::write(&path, original).unwrap();
        let outcome = load_from_path(&path);
        assert_eq!(outcome.preferences, Preferences::default());
        assert!(outcome.warning.is_some());
        let copy = outcome.preserved_copy.expect("corrupt copy");
        assert_eq!(fs::read(copy).unwrap(), original);
        assert_eq!(fs::read(&path).unwrap(), original);
        save_to_path(&path, &outcome.preferences).unwrap();
        assert!(path.exists());
        let entries = fs::read_dir(&directory).unwrap().count();
        assert_eq!(entries, 2);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn failed_atomic_replace_keeps_destination_and_removes_temp_file() {
        let directory = temp_path("replace-failure");
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("preferences.json");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("marker.txt"), b"keep").unwrap();

        assert!(save_to_path(&path, &Preferences::default()).is_err());
        assert!(path.is_dir());
        assert_eq!(fs::read(path.join("marker.txt")).unwrap(), b"keep");
        let entries = fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
            .collect::<Vec<_>>();
        assert_eq!(entries, vec!["preferences.json"]);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn future_version_is_not_silently_rewritten() {
        let directory = temp_path("future");
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("preferences.json");
        let contents = serde_json::to_vec(&serde_json::json!({
            "version": 3,
            "tooltip_fields": ["total"],
            "heatmap": {}
        }))
        .unwrap();
        fs::write(&path, &contents).unwrap();
        let outcome = load_from_path(&path);
        assert_eq!(outcome.preferences, Preferences::default());
        assert!(outcome.warning.unwrap().contains("版本"));
        assert_eq!(fs::read(&path).unwrap(), contents);
        assert!(outcome.preserved_copy.is_some());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn version_one_preferences_migrate_without_losing_chart_settings() {
        let directory = temp_path("v1-migrate");
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("preferences.json");
        let contents = serde_json::to_vec(&serde_json::json!({
            "version": 1,
            "tooltip_fields": ["total", "cost"],
            "heatmap": {
                "range": "12w",
                "threshold_mode": "auto",
                "color_scheme": "cyan"
            }
        }))
        .unwrap();
        fs::write(&path, &contents).unwrap();
        let outcome = load_from_path(&path);
        assert!(outcome.warning.is_none());
        assert_eq!(outcome.preferences.version, 2);
        assert_eq!(
            outcome.preferences.tooltip_fields,
            vec![TooltipField::Total, TooltipField::Cost]
        );
        assert_eq!(
            outcome.preferences.heatmap.color_scheme,
            HeatmapColorScheme::Cyan
        );
        assert_eq!(
            outcome.preferences.layout,
            crate::layout::LayoutPreferences::default()
        );
        assert_eq!(fs::read(&path).unwrap(), contents);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn version_zero_without_layout_loads_defaults_without_rewriting() {
        let directory = temp_path("v0-migrate");
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("preferences.json");
        let contents = serde_json::to_vec(&serde_json::json!({ "version": 0 })).unwrap();
        fs::write(&path, &contents).unwrap();

        let outcome = load_from_path(&path);
        assert!(outcome.warning.is_none());
        assert_eq!(outcome.preferences, Preferences::default());
        assert_eq!(fs::read(&path).unwrap(), contents);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn version_two_partial_fields_are_filled_and_normalized() {
        let directory = temp_path("v2-partial");
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("preferences.json");
        let contents = serde_json::to_vec(&serde_json::json!({
            "version": 2,
            "layout": {
                "gap": 22,
                "cards": [
                    { "id": "metrics" },
                    { "id": "models", "visible": true, "width": "1/3" }
                ]
            },
            "heatmap": { "range": "custom" }
        }))
        .unwrap();
        fs::write(&path, &contents).unwrap();

        let outcome = load_from_path(&path);
        assert!(outcome.warning.is_none());
        assert_eq!(outcome.preferences.version, PREFERENCES_VERSION);
        assert_eq!(outcome.preferences.layout.gap, 22);
        assert_eq!(outcome.preferences.layout.default_rows, 5);
        assert_eq!(outcome.preferences.layout.cards.len(), 16);
        let metrics = outcome
            .preferences
            .layout
            .card(crate::layout::CardId::Metrics)
            .unwrap();
        assert!(!metrics.visible);
        assert_eq!(metrics.width.as_str(), "full");
        assert_eq!(metrics.rows, None);
        let models = outcome
            .preferences
            .layout
            .card(crate::layout::CardId::Models)
            .unwrap();
        assert!(models.visible);
        assert_eq!(models.width.as_str(), "1/3");
        assert_eq!(outcome.preferences.heatmap.range, HeatmapRangeMode::Custom);
        assert_eq!(outcome.preferences.heatmap.custom_days, 90);
        assert_eq!(
            outcome.preferences.heatmap.threshold_mode,
            HeatmapThresholdMode::Auto
        );
        assert_eq!(
            outcome.preferences.tooltip_fields,
            crate::trend::DEFAULT_TOOLTIP_FIELDS.to_vec()
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn layout_visibility_order_and_restore_round_trip() {
        let directory = temp_path("layout-roundtrip");
        let path = directory.join("preferences.json");
        let mut preferences = Preferences::default();
        preferences
            .layout
            .set_visibility(crate::layout::CardId::Budget, true);
        preferences
            .layout
            .set_visibility(crate::layout::CardId::Models, false);
        preferences
            .layout
            .move_visible(crate::layout::CardId::Trend, 1);
        preferences.layout.set_default_rows(8);
        save_to_path(&path, &preferences).unwrap();
        let loaded = load_from_path(&path).preferences;
        assert_eq!(loaded.layout.cards[0].id, crate::layout::CardId::Metrics);
        assert_eq!(
            loaded
                .layout
                .visible_cards()
                .iter()
                .map(|card| card.id)
                .collect::<Vec<_>>(),
            vec![
                crate::layout::CardId::Metrics,
                crate::layout::CardId::Sessions,
                crate::layout::CardId::Trend,
                crate::layout::CardId::Budget,
                crate::layout::CardId::Projects,
            ]
        );
        assert!(
            loaded
                .layout
                .card(crate::layout::CardId::Budget)
                .unwrap()
                .visible
        );
        assert!(
            !loaded
                .layout
                .card(crate::layout::CardId::Models)
                .unwrap()
                .visible
        );
        assert_eq!(
            loaded
                .layout
                .visible_cards()
                .iter()
                .position(|card| card.id == crate::layout::CardId::Trend)
                .unwrap(),
            2
        );
        assert_eq!(loaded.layout.default_rows, 8);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn default_path_uses_native_specific_directory_when_available() {
        let path = default_path().unwrap();
        let text = path.to_string_lossy();
        assert!(text.ends_with("preferences.json"));
        assert!(!text.to_ascii_lowercase().contains("webview"));
        assert!(!text.contains("Local Storage"));
    }
}
