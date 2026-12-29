#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) mod data;
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) mod layout;
#[cfg(windows)]
mod render;
#[cfg(windows)]
mod win32;

use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};
use tauri::{AppHandle, Manager};

const WIDGETS_CONFIG_FILE: &str = "widgets-config.json";
const CONFIG_VERSION: u32 = 1;
const MAX_TASKBAR_METRICS: usize = 6;
const MAX_FLOATING_METRICS: usize = 10;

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

fn config_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("无法获取应用本地数据目录：{e}"))?;
    Ok(dir.join(WIDGETS_CONFIG_FILE))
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
        // Skip stale snapshots superseded by a newer update before this thread ran.
        let latest = config_cache()
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .unwrap_or(config);
        let _ = write_config_to_path(&path, &latest);
    });
}

pub(crate) fn current_config(app: &AppHandle) -> WidgetsConfig {
    if let Ok(guard) = config_cache().lock() {
        if let Some(cfg) = guard.as_ref() {
            return cfg.clone();
        }
    }
    let loaded = config_path(app)
        .map(|path| load_config_from_path(&path))
        .unwrap_or_default();
    if let Ok(mut guard) = config_cache().lock() {
        *guard = Some(loaded.clone());
    }
    loaded
}

fn persist_and_apply(app: &AppHandle, mut config: WidgetsConfig) -> Result<WidgetsConfig, String> {
    config.sanitize();
    let path = config_path(app)?;
    {
        let _guard = config_write_lock()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        write_config_to_path(&path, &config)?;
    }
    if let Ok(mut guard) = config_cache().lock() {
        *guard = Some(config.clone());
    }
    platform::apply_config(app.clone(), config.clone());
    crate::tray::sync_widget_menu_state(app, &config);
    Ok(config)
}

pub(crate) fn update_config_in_place(
    app: &AppHandle,
    mutate: impl FnOnce(&mut WidgetsConfig),
) -> Result<WidgetsConfig, String> {
    let mut next = current_config(app);
    mutate(&mut next);
    persist_and_apply(app, next)
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn update_floating_position(app: &AppHandle, x: i32, y: i32) {
    let mut next = current_config(app);
    if next.floating.x == Some(x) && next.floating.y == Some(y) {
        return;
    }
    next.floating.x = Some(x.clamp(-16_000, 16_000));
    next.floating.y = Some(y.clamp(-16_000, 16_000));
    if let Ok(mut guard) = config_cache().lock() {
        *guard = Some(next.clone());
    }
    if let Ok(path) = config_path(app) {
        write_config_async(path, next);
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn update_floating_scale(app: &AppHandle, scale: f32) {
    let clamped = if scale.is_finite() {
        scale.clamp(0.75, 1.6)
    } else {
        1.0
    };
    let mut next = current_config(app);
    if (next.floating.scale - clamped).abs() < 0.005 {
        return;
    }
    next.floating.scale = (clamped * 100.0).round() / 100.0;
    if let Ok(mut guard) = config_cache().lock() {
        *guard = Some(next.clone());
    }
    if let Ok(path) = config_path(app) {
        write_config_async(path, next);
    }
}

pub(crate) fn init(app: AppHandle) {
    let cfg = current_config(&app);
    if cfg.any_enabled() {
        platform::apply_config(app, cfg);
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

#[tauri::command]
pub(crate) fn get_widgets_config(app: AppHandle) -> Result<WidgetsConfig, String> {
    Ok(current_config(&app))
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WidgetsRuntimeStatus {
    pub(crate) taskbar_mode: String,
    pub(crate) taskbar_error: Option<String>,
}

#[tauri::command]
pub(crate) fn is_widgets_supported() -> bool {
    is_supported_platform()
}

#[tauri::command]
pub(crate) fn get_widgets_runtime_status(app: AppHandle) -> WidgetsRuntimeStatus {
    let cfg = current_config(&app);
    let (mode, error) = if !cfg.taskbar.enabled {
        ("off", None)
    } else {
        platform::taskbar_status(&cfg)
    };
    WidgetsRuntimeStatus {
        taskbar_mode: mode.into(),
        taskbar_error: error,
    }
}

#[tauri::command]
pub(crate) async fn save_widgets_config(
    app: AppHandle,
    mut config: WidgetsConfig,
) -> Result<WidgetsConfig, String> {
    tauri::async_runtime::spawn_blocking(move || {
        // The Settings UI never edits floating x/y directly; preserve the latest
        // native drag position so changing backdrop/theme/etc. never snaps the
        // floating panel back to a stale coordinate.
        let current = current_config(&app);
        config.floating.x = current.floating.x;
        config.floating.y = current.floating.y;
        persist_and_apply(&app, config)
    })
    .await
    .map_err(|e| format!("保存小组件配置任务失败：{e}"))?
}

#[tauri::command]
pub(crate) async fn toggle_widget(
    app: AppHandle,
    kind: String,
    enabled: bool,
) -> Result<WidgetsConfig, String> {
    if !matches!(kind.as_str(), "taskbar" | "floating") {
        return Err("不支持的小组件类型".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        update_config_in_place(&app, |cfg| {
            if kind == "taskbar" {
                cfg.taskbar.enabled = enabled;
            } else {
                cfg.floating.enabled = enabled;
            }
        })
    })
    .await
    .map_err(|e| format!("切换小组件任务失败：{e}"))?
}

#[tauri::command]
pub(crate) async fn sync_widget_currency(
    app: AppHandle,
    code: String,
    exchange_rate: f64,
    decimal_places: u8,
) -> Result<(), String> {
    let normalized_code = if code.eq_ignore_ascii_case("CNY") {
        "CNY".to_string()
    } else {
        "USD".to_string()
    };
    let normalized_rate =
        if exchange_rate.is_finite() && (0.000_001..=1000.0).contains(&exchange_rate) {
            exchange_rate
        } else {
            7.25
        };
    let normalized_places = decimal_places.min(6);
    tauri::async_runtime::spawn_blocking(move || {
        let current = current_config(&app);
        if current.currency.code == normalized_code
            && (current.currency.exchange_rate - normalized_rate).abs() < 1e-6
            && current.currency.decimal_places == normalized_places
        {
            return Ok(());
        }
        let mut next = current;
        next.currency = WidgetCurrencyConfig {
            code: normalized_code,
            exchange_rate: normalized_rate,
            decimal_places: normalized_places,
        };
        persist_and_apply(&app, next).map(|_| ())
    })
    .await
    .map_err(|e| format!("同步小组件币种失败：{e}"))?
}

#[tauri::command]
pub(crate) async fn sync_widget_speed_mode(
    app: AppHandle,
    include_ttft: bool,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let current = current_config(&app);
        if current.include_ttft == include_ttft {
            return Ok(());
        }
        let mut next = current;
        next.include_ttft = include_ttft;
        persist_and_apply(&app, next).map(|_| ())
    })
    .await
    .map_err(|e| format!("同步小组件速率口径失败：{e}"))?
}

#[tauri::command]
pub(crate) async fn reset_floating_widget_position(
    app: AppHandle,
) -> Result<WidgetsConfig, String> {
    tauri::async_runtime::spawn_blocking(move || {
        update_config_in_place(&app, |cfg| {
            cfg.floating.x = None;
            cfg.floating.y = None;
            cfg.floating.click_through = false;
            cfg.floating.locked = false;
        })
    })
    .await
    .map_err(|e| format!("重置悬浮窗位置失败：{e}"))?
}

#[cfg(windows)]
mod platform {
    use super::{win32, WidgetsConfig};
    use tauri::AppHandle;

    pub(crate) fn apply_config(app: AppHandle, config: WidgetsConfig) {
        win32::apply_config(app, config);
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
    use super::WidgetsConfig;
    use tauri::AppHandle;

    pub(crate) fn apply_config(_app: AppHandle, _config: WidgetsConfig) {}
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
        std::env::temp_dir().join(format!("tokenscope-widgets-test-{nanos}.json"))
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
        assert_eq!(cfg.taskbar.metrics[0], WidgetMetric::TodayTokens);
        assert_eq!(cfg.taskbar.metrics[1], WidgetMetric::TodayCost);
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
        let recovered = load_config_from_path(&path);
        assert_eq!(recovered, WidgetsConfig::default());

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn loads_legacy_config_with_new_customization_defaults() {
        let path = temp_config_path();
        let legacy = br#"{
          "version": 1,
          "taskbar": { "enabled": true, "metrics": ["today_tokens"], "anchor": "tray_left", "offsetX": 0, "theme": "dark", "opacity": 0.9 },
          "floating": { "enabled": false, "layout": "minimal", "metrics": ["today_tokens"], "theme": "light", "opacity": 0.85, "alwaysOnTop": true, "clickThrough": false, "locked": false, "x": 10, "y": 20 }
        }"#;
        fs::write(&path, legacy).unwrap();
        let loaded = load_config_from_path(&path);
        assert_eq!(loaded.refresh_interval_sec, 3);
        assert!(!loaded.include_ttft);
        assert_eq!(loaded.taskbar.accent, WidgetAccentColor::Indigo);
        assert_eq!(loaded.taskbar.click_action, WidgetClickAction::OpenApp);
        assert!(loaded.taskbar.show_labels);
        assert!(loaded.taskbar.show_dots);
        assert!(loaded.taskbar.show_border);
        assert!(!loaded.taskbar.blur_background);
        assert_eq!(loaded.taskbar.backdrop, WidgetBackdrop::None);
        assert_eq!(loaded.taskbar.corner_radius, 9);
        assert!((loaded.taskbar.scale - 1.0).abs() < f32::EPSILON);
        assert_eq!(loaded.floating.accent, WidgetAccentColor::Indigo);
        assert!(loaded.floating.show_header);
        assert!(loaded.floating.show_border);
        assert!(loaded.floating.show_shadow);
        assert!(!loaded.floating.blur_background);
        assert_eq!(loaded.floating.backdrop, WidgetBackdrop::None);
        assert!(loaded.floating.snap_to_edges);
        assert!(!loaded.floating.auto_hide_fullscreen);
        assert!(!loaded.floating.pin_to_desktop);
        assert_eq!(loaded.floating.corner_radius, 14);
        assert!(loaded.floating.title.is_empty());

        let mut sanitized = loaded;
        sanitized.refresh_interval_sec = 0;
        sanitized.taskbar.offset_y = 999;
        sanitized.taskbar.scale = 5.0;
        sanitized.taskbar.corner_radius = 99;
        sanitized.floating.corner_radius = 99;
        sanitized.floating.title =
            "  自定义标题\n超过二十四个字符的长度测试一二三四五六七八九十  ".into();
        sanitized.sanitize();
        assert_eq!(sanitized.refresh_interval_sec, 1);
        assert_eq!(sanitized.taskbar.offset_y, 24);
        assert!((sanitized.taskbar.scale - 1.3).abs() < f32::EPSILON);
        assert_eq!(sanitized.taskbar.corner_radius, 20);
        assert_eq!(sanitized.floating.corner_radius, 24);
        assert!(!sanitized.floating.title.contains('\n'));
        assert_eq!(sanitized.floating.title.chars().count(), 24);

        sanitized.floating.pin_to_desktop = true;
        sanitized.floating.always_on_top = true;
        sanitized.sanitize();
        assert!(sanitized.floating.pin_to_desktop);
        assert!(!sanitized.floating.always_on_top);

        let _ = fs::remove_file(&path);
    }
}
