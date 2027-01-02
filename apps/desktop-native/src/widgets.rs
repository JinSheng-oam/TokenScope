#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) mod data;
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) mod layout;
#[cfg(windows)]
mod render;
#[cfg(windows)]
mod win32;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use crate::data::DataMode;

const WIDGETS_CONFIG_FILE: &str = "widgets-config.json";
const CONFIG_VERSION: u32 = 1;
const MAX_TASKBAR_METRICS: usize = 6;
const MAX_FLOATING_METRICS: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WidgetHostCommand {
    OpenApp,
    Refresh,
}

#[derive(Clone)]
pub(crate) struct WidgetHost {
    pub(crate) data_mode: DataMode,
    pub(crate) config_path: PathBuf,
    pub(crate) app_dark: Arc<AtomicBool>,
    pub(crate) commands: mpsc::Sender<WidgetHostCommand>,
}

impl WidgetHost {
    pub(crate) fn new(
        data_mode: DataMode,
        config_dir: PathBuf,
        app_dark: Arc<AtomicBool>,
        commands: mpsc::Sender<WidgetHostCommand>,
    ) -> Self {
        Self {
            data_mode,
            config_path: config_dir.join(WIDGETS_CONFIG_FILE),
            app_dark,
            commands,
        }
    }

    pub(crate) fn open_app(&self) {
        let _ = self.commands.send(WidgetHostCommand::OpenApp);
    }

    pub(crate) fn refresh(&self) {
        let _ = self.commands.send(WidgetHostCommand::Refresh);
    }

    pub(crate) fn is_dark(&self) -> bool {
        self.app_dark.load(Ordering::Relaxed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WidgetMetric {
    TodayTokens,
    TodayCost,
    CacheHitRate,
    CacheSavings,
    LowestQuota,
    CodexQuota,
    AntigravityQuota,
    Budget,
    LiveSpeed,
    DailyTrend,
    ToolBreakdown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TaskbarAnchor {
    #[default]
    TrayLeft,
    BarLeft,
    CustomOffset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FloatingLayout {
    Compact,
    #[default]
    Standard,
    Minimal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WidgetThemeMode {
    #[default]
    SystemTaskbar,
    FollowApp,
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WidgetAccentColor {
    #[default]
    Indigo,
    Emerald,
    Sky,
    Amber,
    Rose,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WidgetBackdrop {
    #[default]
    None,
    Blur,
    Acrylic,
    Mica,
    MicaAlt,
}

impl WidgetBackdrop {
    pub(crate) fn is_enabled(self) -> bool {
        !matches!(self, Self::None)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WidgetClickAction {
    #[default]
    OpenApp,
    Refresh,
    ToggleOther,
    None,
}

fn sanitize_title(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(24)
        .collect()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct WidgetCurrencyConfig {
    pub(crate) code: String,
    pub(crate) exchange_rate: f64,
    pub(crate) decimal_places: u8,
}

impl Default for WidgetCurrencyConfig {
    fn default() -> Self {
        Self {
            code: "USD".into(),
            exchange_rate: 7.25,
            decimal_places: 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct TaskbarWidgetConfig {
    pub(crate) enabled: bool,
    pub(crate) metrics: Vec<WidgetMetric>,
    pub(crate) anchor: TaskbarAnchor,
    pub(crate) offset_x: i32,
    pub(crate) offset_y: i32,
    pub(crate) scale: f32,
    pub(crate) theme: WidgetThemeMode,
    pub(crate) accent: WidgetAccentColor,
    pub(crate) opacity: f32,
    pub(crate) corner_radius: u8,
    pub(crate) show_labels: bool,
    pub(crate) show_dots: bool,
    pub(crate) show_border: bool,
    pub(crate) blur_background: bool,
    pub(crate) backdrop: WidgetBackdrop,
    pub(crate) click_action: WidgetClickAction,
    pub(crate) auto_hide_fullscreen: bool,
    pub(crate) embed_in_taskbar: bool,
    pub(crate) embed_gdi_child: bool,
}

impl Default for TaskbarWidgetConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            metrics: vec![
                WidgetMetric::TodayTokens,
                WidgetMetric::TodayCost,
                WidgetMetric::LowestQuota,
                WidgetMetric::LiveSpeed,
            ],
            anchor: TaskbarAnchor::TrayLeft,
            offset_x: 0,
            offset_y: 0,
            scale: 1.0,
            theme: WidgetThemeMode::SystemTaskbar,
            accent: WidgetAccentColor::Indigo,
            opacity: 0.96,
            corner_radius: 9,
            show_labels: true,
            show_dots: true,
            show_border: true,
            blur_background: false,
            backdrop: WidgetBackdrop::None,
            click_action: WidgetClickAction::OpenApp,
            auto_hide_fullscreen: true,
            embed_in_taskbar: false,
            embed_gdi_child: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct FloatingWidgetConfig {
    pub(crate) enabled: bool,
    pub(crate) layout: FloatingLayout,
    pub(crate) metrics: Vec<WidgetMetric>,
    pub(crate) title: String,
    pub(crate) theme: WidgetThemeMode,
    pub(crate) accent: WidgetAccentColor,
    pub(crate) opacity: f32,
    pub(crate) scale: f32,
    pub(crate) corner_radius: u8,
    pub(crate) show_header: bool,
    pub(crate) show_border: bool,
    pub(crate) show_shadow: bool,
    pub(crate) blur_background: bool,
    pub(crate) backdrop: WidgetBackdrop,
    pub(crate) snap_to_edges: bool,
    pub(crate) auto_hide_fullscreen: bool,
    pub(crate) click_action: WidgetClickAction,
    pub(crate) always_on_top: bool,
    pub(crate) pin_to_desktop: bool,
    pub(crate) click_through: bool,
    pub(crate) locked: bool,
    pub(crate) x: Option<i32>,
    pub(crate) y: Option<i32>,
}

impl Default for FloatingWidgetConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            layout: FloatingLayout::Standard,
            metrics: vec![
                WidgetMetric::TodayTokens,
                WidgetMetric::TodayCost,
                WidgetMetric::CacheHitRate,
                WidgetMetric::Budget,
                WidgetMetric::CodexQuota,
                WidgetMetric::AntigravityQuota,
                WidgetMetric::LiveSpeed,
                WidgetMetric::DailyTrend,
            ],
            title: String::new(),
            theme: WidgetThemeMode::FollowApp,
            accent: WidgetAccentColor::Indigo,
            opacity: 0.94,
            scale: 1.0,
            corner_radius: 14,
            show_header: true,
            show_border: true,
            show_shadow: true,
            blur_background: false,
            backdrop: WidgetBackdrop::None,
            snap_to_edges: true,
            auto_hide_fullscreen: false,
            click_action: WidgetClickAction::OpenApp,
            always_on_top: true,
            pin_to_desktop: false,
            click_through: false,
            locked: false,
            x: None,
            y: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct WidgetsConfig {
    pub(crate) version: u32,
    pub(crate) refresh_interval_sec: u32,
    pub(crate) include_ttft: bool,
    pub(crate) taskbar: TaskbarWidgetConfig,
    pub(crate) floating: FloatingWidgetConfig,
    pub(crate) currency: WidgetCurrencyConfig,
}

impl Default for WidgetsConfig {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            refresh_interval_sec: 3,
            include_ttft: false,
            taskbar: TaskbarWidgetConfig::default(),
            floating: FloatingWidgetConfig::default(),
            currency: WidgetCurrencyConfig::default(),
        }
    }
}

impl WidgetsConfig {
    pub(crate) fn any_enabled(&self) -> bool {
        self.taskbar.enabled || self.floating.enabled
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn needs_activity(&self) -> bool {
        (self.taskbar.enabled && self.taskbar.metrics.contains(&WidgetMetric::LiveSpeed))
            || (self.floating.enabled && self.floating.metrics.contains(&WidgetMetric::LiveSpeed))
    }

    pub(crate) fn needs_daily_trend(&self) -> bool {
        self.floating.enabled
            && self.floating.layout != FloatingLayout::Compact
            && self.floating.metrics.contains(&WidgetMetric::DailyTrend)
    }

    pub(crate) fn sanitize(&mut self) {
        self.version = CONFIG_VERSION;
        self.refresh_interval_sec = self.refresh_interval_sec.clamp(1, 60);
        self.taskbar.opacity = if self.taskbar.opacity.is_finite() {
            self.taskbar.opacity.clamp(0.4, 1.0)
        } else {
            0.96
        };
        self.taskbar.scale = if self.taskbar.scale.is_finite() {
            self.taskbar.scale.clamp(0.8, 1.3)
        } else {
            1.0
        };
        self.taskbar.offset_x = self.taskbar.offset_x.clamp(-4000, 4000);
        self.taskbar.offset_y = self.taskbar.offset_y.clamp(-24, 24);
        self.taskbar.corner_radius = self.taskbar.corner_radius.min(20);
        if self.taskbar.backdrop == WidgetBackdrop::None && self.taskbar.blur_background {
            self.taskbar.backdrop = WidgetBackdrop::Blur;
        }
        self.taskbar.blur_background = self.taskbar.backdrop.is_enabled();
        self.taskbar.metrics = dedup_capped(&self.taskbar.metrics, MAX_TASKBAR_METRICS);
        if self.taskbar.metrics.is_empty() {
            self.taskbar.metrics = TaskbarWidgetConfig::default().metrics;
        }

        self.floating.opacity = if self.floating.opacity.is_finite() {
            self.floating.opacity.clamp(0.4, 1.0)
        } else {
            0.94
        };
        self.floating.scale = if self.floating.scale.is_finite() {
            self.floating.scale.clamp(0.75, 1.6)
        } else {
            1.0
        };
        self.floating.corner_radius = self.floating.corner_radius.min(24);
        if self.floating.backdrop == WidgetBackdrop::None && self.floating.blur_background {
            self.floating.backdrop = WidgetBackdrop::Blur;
        }
        self.floating.blur_background = self.floating.backdrop.is_enabled();
        self.floating.title = sanitize_title(&self.floating.title);
        if matches!(self.floating.theme, WidgetThemeMode::SystemTaskbar) {
            self.floating.theme = WidgetThemeMode::FollowApp;
        }
        self.floating.metrics = dedup_capped(&self.floating.metrics, MAX_FLOATING_METRICS);
        if self.floating.metrics.is_empty() {
            self.floating.metrics = FloatingWidgetConfig::default().metrics;
        }
        if self.floating.pin_to_desktop {
            self.floating.always_on_top = false;
        }
        if let Some(x) = self.floating.x {
            self.floating.x = Some(x.clamp(-16_000, 16_000));
        }
        if let Some(y) = self.floating.y {
            self.floating.y = Some(y.clamp(-16_000, 16_000));
        }

        self.currency.code = if self.currency.code.eq_ignore_ascii_case("CNY") {
            "CNY".into()
        } else {
            "USD".into()
        };
        if !self.currency.exchange_rate.is_finite()
            || !(0.000_001..=1000.0).contains(&self.currency.exchange_rate)
        {
            self.currency.exchange_rate = 7.25;
        }
        self.currency.decimal_places = self.currency.decimal_places.min(6);
    }
}

fn dedup_capped(metrics: &[WidgetMetric], limit: usize) -> Vec<WidgetMetric> {
    let mut out = Vec::with_capacity(metrics.len().min(limit));
    for &metric in metrics {
        if !out.contains(&metric) {
            out.push(metric);
            if out.len() >= limit {
                break;
            }
        }
    }
    out
}

pub(crate) fn load_config_from_path(path: &Path) -> WidgetsConfig {
    let Ok(bytes) = fs::read(path) else {
        return WidgetsConfig::default();
    };
    let mut config: WidgetsConfig = serde_json::from_slice(&bytes).unwrap_or_default();
    config.sanitize();
    config
}

pub(crate) fn write_config_to_path(path: &Path, config: &WidgetsConfig) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建小组件配置目录失败：{e}"))?;
    }
    let bytes = serde_json::to_vec_pretty(config).map_err(|e| format!("序列化配置失败：{e}"))?;
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let write_res = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        fs::rename(&tmp, path)
    })();
    if let Err(error) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(format!("写入小组件配置失败：{error}"));
    }
    Ok(())
}

static CACHED_CONFIG: OnceLock<Mutex<Option<WidgetsConfig>>> = OnceLock::new();
static CONFIG_WRITE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn config_cache() -> &'static Mutex<Option<WidgetsConfig>> {
    CACHED_CONFIG.get_or_init(|| Mutex::new(None))
}

fn config_write_lock() -> &'static Mutex<()> {
    CONFIG_WRITE_LOCK.get_or_init(|| Mutex::new(()))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn write_config_async(path: PathBuf, config: WidgetsConfig) {
    std::thread::spawn(move || {
        let _guard = config_write_lock()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let latest = config_cache()
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .unwrap_or(config);
        let _ = write_config_to_path(&path, &latest);
    });
}

pub(crate) fn current_config(host: &WidgetHost) -> WidgetsConfig {
    if let Ok(guard) = config_cache().lock() {
        if let Some(cfg) = guard.as_ref() {
            return cfg.clone();
        }
    }
    let loaded = load_config_from_path(&host.config_path);
    if let Ok(mut guard) = config_cache().lock() {
        *guard = Some(loaded.clone());
    }
    loaded
}

fn persist_and_apply(
    host: &WidgetHost,
    mut config: WidgetsConfig,
) -> Result<WidgetsConfig, String> {
    config.sanitize();
    {
        let _guard = config_write_lock()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        write_config_to_path(&host.config_path, &config)?;
    }
    if let Ok(mut guard) = config_cache().lock() {
        *guard = Some(config.clone());
    }
    platform::apply_config(host.clone(), config.clone());
    Ok(config)
}

pub(crate) fn update_config_in_place(
    host: &WidgetHost,
    mutate: impl FnOnce(&mut WidgetsConfig),
) -> Result<WidgetsConfig, String> {
    let mut next = current_config(host);
    mutate(&mut next);
    persist_and_apply(host, next)
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn update_floating_position(host: &WidgetHost, x: i32, y: i32) {
    let mut next = current_config(host);
    if next.floating.x == Some(x) && next.floating.y == Some(y) {
        return;
    }
    next.floating.x = Some(x.clamp(-16_000, 16_000));
    next.floating.y = Some(y.clamp(-16_000, 16_000));
    if let Ok(mut guard) = config_cache().lock() {
        *guard = Some(next.clone());
    }
    write_config_async(host.config_path.clone(), next);
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn update_floating_scale(host: &WidgetHost, scale: f32) {
    let clamped = if scale.is_finite() {
        scale.clamp(0.75, 1.6)
    } else {
        1.0
    };
    let mut next = current_config(host);
    if (next.floating.scale - clamped).abs() < 0.005 {
        return;
    }
    next.floating.scale = (clamped * 100.0).round() / 100.0;
    if let Ok(mut guard) = config_cache().lock() {
        *guard = Some(next.clone());
    }
    write_config_async(host.config_path.clone(), next);
}

pub(crate) fn init(host: WidgetHost) {
    let cfg = current_config(&host);
    if cfg.any_enabled() {
        platform::apply_config(host, cfg);
    }
}

pub(crate) fn reset_floating_position(host: &WidgetHost) -> Result<WidgetsConfig, String> {
    update_config_in_place(host, |cfg| {
        cfg.floating.x = None;
        cfg.floating.y = None;
        cfg.floating.click_through = false;
        cfg.floating.locked = false;
    })
}

pub(crate) fn taskbar_status(host: &WidgetHost) -> (&'static str, Option<String>) {
    let cfg = current_config(host);
    if !cfg.taskbar.enabled {
        ("off", None)
    } else {
        platform::taskbar_status(&cfg)
    }
}

pub(crate) fn sync_currency(host: &WidgetHost, code: &str, exchange_rate: f64, decimal_places: u8) {
    let normalized_code = if code.eq_ignore_ascii_case("CNY") {
        "CNY".to_owned()
    } else {
        "USD".to_owned()
    };
    let normalized_rate =
        if exchange_rate.is_finite() && (0.000_001..=1000.0).contains(&exchange_rate) {
            exchange_rate
        } else {
            7.25
        };
    let normalized_places = decimal_places.min(6);
    let current = current_config(host);
    if current.currency.code == normalized_code
        && (current.currency.exchange_rate - normalized_rate).abs() < 1e-6
        && current.currency.decimal_places == normalized_places
    {
        return;
    }
    let mut next = current;
    next.currency = WidgetCurrencyConfig {
        code: normalized_code,
        exchange_rate: normalized_rate,
        decimal_places: normalized_places,
    };
    if next.any_enabled() {
        let _ = persist_and_apply(host, next);
    } else if let Ok(mut guard) = config_cache().lock() {
        *guard = Some(next);
    }
}

pub(crate) fn sync_speed_mode(host: &WidgetHost, include_ttft: bool) {
    let current = current_config(host);
    if current.include_ttft == include_ttft {
        return;
    }
    let mut next = current;
    next.include_ttft = include_ttft;
    if next.any_enabled() {
        let _ = persist_and_apply(host, next);
    } else if let Ok(mut guard) = config_cache().lock() {
        *guard = Some(next);
    }
}

pub(crate) fn notify_theme_changed() {
    platform::notify_theme_changed();
}

pub(crate) fn notify_data_changed() {
    platform::notify_data_changed();
}

pub(crate) fn shutdown() {
    platform::shutdown();
}

pub(crate) fn is_supported_platform() -> bool {
    cfg!(windows)
}

#[cfg(windows)]
mod platform {
    use super::{win32, WidgetHost, WidgetsConfig};

    pub(crate) fn apply_config(host: WidgetHost, config: WidgetsConfig) {
        win32::apply_config(host, config);
    }

    pub(crate) fn notify_theme_changed() {
        win32::notify_theme_changed();
    }

    pub(crate) fn notify_data_changed() {
        win32::notify_data_changed();
    }

    pub(crate) fn shutdown() {
        win32::shutdown();
    }

    pub(crate) fn taskbar_status(cfg: &WidgetsConfig) -> (&'static str, Option<String>) {
        win32::taskbar_status(cfg)
    }
}

#[cfg(not(windows))]
mod platform {
    use super::{WidgetHost, WidgetsConfig};

    pub(crate) fn apply_config(_host: WidgetHost, _config: WidgetsConfig) {}
    pub(crate) fn notify_theme_changed() {}
    pub(crate) fn notify_data_changed() {}
    pub(crate) fn shutdown() {}
    pub(crate) fn taskbar_status(_cfg: &WidgetsConfig) -> (&'static str, Option<String>) {
        ("overlay", None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_config_path() -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("tokenscope-native-widgets-test-{nanos}.json"))
    }

    #[test]
    fn default_config_keeps_both_widgets_disabled() {
        let cfg = WidgetsConfig::default();
        assert!(!cfg.taskbar.enabled);
        assert!(!cfg.floating.enabled);
        assert!(!cfg.any_enabled());
        assert_eq!(cfg.version, CONFIG_VERSION);
    }

    #[test]
    fn sanitize_clamps_bounds_dedups_and_restores_empty_metrics() {
        let mut cfg = WidgetsConfig::default();
        cfg.taskbar.opacity = 0.05;
        cfg.taskbar.offset_x = 99_999;
        cfg.taskbar.metrics = vec![
            WidgetMetric::TodayTokens,
            WidgetMetric::TodayTokens,
            WidgetMetric::TodayCost,
            WidgetMetric::LowestQuota,
            WidgetMetric::LiveSpeed,
            WidgetMetric::Budget,
            WidgetMetric::CacheHitRate,
            WidgetMetric::DailyTrend,
        ];
        cfg.floating.opacity = f32::NAN;
        cfg.floating.metrics.clear();
        cfg.floating.theme = WidgetThemeMode::SystemTaskbar;
        cfg.currency.code = "cny".into();
        cfg.currency.exchange_rate = -1.0;
        cfg.currency.decimal_places = 9;

        cfg.sanitize();
        assert!((cfg.taskbar.opacity - 0.4).abs() < f32::EPSILON);
        assert_eq!(cfg.taskbar.offset_x, 4000);
        assert_eq!(cfg.taskbar.metrics.len(), MAX_TASKBAR_METRICS);
        assert!((cfg.floating.opacity - 0.94).abs() < f32::EPSILON);
        assert!(!cfg.floating.metrics.is_empty());
        assert_eq!(cfg.floating.theme, WidgetThemeMode::FollowApp);
        assert_eq!(cfg.currency.code, "CNY");
        assert!((cfg.currency.exchange_rate - 7.25).abs() < 1e-6);
        assert_eq!(cfg.currency.decimal_places, 6);
    }

    #[test]
    fn roundtrips_atomic_config_and_recovers_from_corrupt_json() {
        let path = temp_config_path();
        let mut cfg = WidgetsConfig::default();
        cfg.taskbar.enabled = true;
        cfg.floating.enabled = true;
        cfg.floating.layout = FloatingLayout::Compact;
        cfg.floating.x = Some(120);
        cfg.floating.y = Some(80);
        write_config_to_path(&path, &cfg).unwrap();

        let loaded = load_config_from_path(&path);
        assert_eq!(loaded, cfg);

        fs::write(&path, b"{not-valid-json").unwrap();
        assert_eq!(load_config_from_path(&path), WidgetsConfig::default());

        let _ = fs::remove_file(&path);
    }
}
