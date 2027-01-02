use super::jobs::{receive, spawn};
use std::cell::RefCell;
use std::rc::Rc;

use chrono::Local;
use slint::{ComponentHandle, Model, SharedString};

use super::analysis::{fact, model, AnalysisState};
use super::{apply_theme, navigation, Controller, RuntimeState, UiSettings};
use crate::data::{check_source, DataMode, RangePreset, RangeSelection};
use crate::format::format_number;
use crate::preferences::DisplayPreferences;
use crate::projection::DeviceScope;
use crate::{AppWindow, Navigation, PreferencesUi, Theme};

const FONTS: [&str; 8] = [
    "Segoe UI Variable Text",
    "Segoe UI",
    "Inter",
    "Source Sans 3",
    "IBM Plex Sans",
    "Microsoft YaHei",
    "Noto Sans CJK SC",
    "DengXian",
];
const REFRESH: [u32; 6] = [15, 30, 60, 300, 900, 0];

pub(super) type SourceSelection = std::sync::mpsc::Receiver<Result<Option<DataMode>, String>>;

impl UiSettings {
    pub(super) fn from_preferences(display: &DisplayPreferences, demo: bool) -> Self {
        let currency_cny = display.currency_cny.unwrap_or(demo);
        Self {
            currency_cny,
            rate_millionths: display
                .online_quote
                .as_ref()
                .filter(|_| display.rate_online && !demo)
                .map(|quote| quote.rate)
                .unwrap_or(display.rate_millionths),
            decimals: if currency_cny {
                display.cny_decimals
            } else {
                display.usd_decimals
            },
            visual: display.visual,
            font_scale: f32::from(display.scale_percent) / 100.0,
            dark: display.theme == "dark",
            family: FONTS[usize::from(display.typeface).min(FONTS.len() - 1)],
        }
    }
}

pub(super) fn fixed_decimal(text: &str, places: u32, maximum: u64) -> Option<u64> {
    let raw = text.trim();
    let (base, decimal) = raw.split_once('.').unwrap_or((raw, ""));
    if base.is_empty()
        || decimal.len() > places as usize
        || !base
            .bytes()
            .chain(decimal.bytes())
            .all(|digit| digit.is_ascii_digit())
    {
        return None;
    }
    let integer = base
        .parse::<u64>()
        .ok()?
        .checked_mul(10u64.checked_pow(places)?)?;
    let part = if decimal.is_empty() {
        0
    } else {
        decimal
            .parse::<u64>()
            .ok()?
            .checked_mul(10u64.checked_pow(places - decimal.len() as u32)?)?
    };
    integer.checked_add(part).filter(|value| *value <= maximum)
}

pub(super) fn decimal(value: u64, places: u32) -> String {
    let scale = 10u64.pow(places);
    let fraction = format!("{:0width$}", value % scale, width = places as usize);
    let suffix = fraction.trim_end_matches('0');
    if suffix.is_empty() {
        (value / scale).to_string()
    } else {
        format!("{}.{suffix}", value / scale)
    }
}

fn file_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.2} MiB", bytes as f64 / 1048576.0)
    } else {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    }
}

pub(super) fn install(window: &AppWindow, state: &Rc<RefCell<RuntimeState>>) {
    window
        .global::<Theme>()
        .on_animated_value(|text, progress| {
            let number: String = text.chars().filter(char::is_ascii_digit).collect();
            let Ok(value) = number.parse::<u64>() else {
                return text;
            };
            let digits = format!(
                "{:0width$}",
                (value as f64 * f64::from(progress.clamp(0.0, 1.0))).round() as u64,
                width = number.len()
            );
            let mut digits = digits.chars();
            text.chars()
                .map(|ch| {
                    if ch.is_ascii_digit() {
                        digits.next().unwrap_or(ch)
                    } else {
                        ch
                    }
                })
                .collect::<String>()
                .into()
        });
    let ui = window.global::<PreferencesUi>();
    ui.set_version(format!("v{} · Slint 1.16.1", env!("CARGO_PKG_VERSION")).into());
    ui.set_billing_options(model(
        (1..=31)
            .map(|day| match day {
                1 => "每月 1 日（自然月）".into(),
                31 => "每月 31 日（月末对齐）".into(),
                _ => format!("每月 {day} 日").into(),
            })
            .collect(),
    ));
    state.borrow().sync_settings(window);
    let shared = Rc::clone(state);
    let weak = window.as_weak();
    ui.on_change(move |key, index| {
        let Some(window) = weak.upgrade() else { return };
        let mut state = shared.borrow_mut();
        if let Err(error) = state.change_setting(&window, key.as_str(), index) {
            state.show_toast(&window, &error, 2);
        }
    });
    let shared = Rc::clone(state);
    let weak = window.as_weak();
    ui.on_action(move |action| {
        let Some(window) = weak.upgrade() else { return };
        let mut state = shared.borrow_mut();
        let ui = window.global::<PreferencesUi>();
        match action.as_str() {
            "about" => window.set_about_open(true),
            "rate" => {
                let Some(value) =
                    fixed_decimal(&ui.get_exchange(), 6, 1_000_000_000).filter(|value| *value > 0)
                else {
                    state.show_toast(
                        &window,
                        "请输入大于 0 且不超过 1000 的汇率，最多 6 位小数",
                        1,
                    );
                    return;
                };
                state.preferences.display.rate_millionths = value;
                state.preferences.display.rate_online = false;
                state.apply_display(&window);
            }
            "quote" => {
                if let Err(error) = state.fetch_quote(&window) {
                    state.show_toast(&window, &error, 1);
                }
            }
            "browse" => state.browse_source(&window, false),
            "live" if ui.get_live_confirm() => state.browse_source(&window, true),
            "probe" => state.agent_action(&window, false),
            "agent" if ui.get_agent_confirm() => state.agent_action(&window, true),
            "demo" => state.switch_source(&window, DataMode::Demo),
            "diagnose" => {
                if let DataMode::Live(db) | DataMode::ReadOnly(db) = state.mode.clone() {
                    if state.diagnostics_job.is_none() {
                        ui.set_busy(true);
                        match spawn(move || Ok(crate::diagnostics::collect_for_db(&db))) {
                            Ok(job) => state.diagnostics_job = Some(job),
                            Err(err) => {
                                ui.set_busy(false);
                                state.show_toast(&window, &err, 2);
                            }
                        }
                    }
                } else {
                    state.refresh(&window);
                    ui.set_busy(true);
                }
            }
            "test-notification" => {
                #[cfg(windows)]
                match crate::alerts::send_test_notification() {
                    Ok(()) => state.show_toast(&window, "已发送测试通知", 0),
                    Err(err) => state.show_toast(&window, &err, 2),
                }
                #[cfg(not(windows))]
                state.show_toast(&window, "当前平台暂未接入系统通知", 1);
            }
            "copy-diagnostics" => {
                let mut lines = vec![format!("TokenScope 原生诊断（{}）", ui.get_mode())];
                for item in ui.get_diagnostics().iter() {
                    lines.push(format!("{}: {} {}", item.label, item.value, item.note));
                }
                for src in ui.get_sources().iter() {
                    lines.push(format!("[来源] {}: {} {}", src.label, src.value, src.note));
                }
                state.notify(&window, super::analysis::copy_text(lines.join("\n")));
            }
            "home" | "versions" => {
                let url = if action == "home" {
                    "https://github.com/JinSheng-oam/TokenScope"
                } else {
                    "https://github.com/JinSheng-oam/TokenScope/releases"
                };
                if webbrowser::open(url).is_err() {
                    state.show_toast(&window, "无法打开默认浏览器", 2);
                }
            }
            _ => {}
        }
    });
}

impl RuntimeState {
    pub(super) fn sync_settings(&self, window: &AppWindow) {
        let ui = window.global::<PreferencesUi>();
        let display = &self.preferences.display;
        let navigation = window.global::<Navigation>();
        navigation.set_horizontal(display.horizontal);
        navigation.set_collapsed(display.collapsed);
        window.global::<Theme>().set_rolling(display.rolling);
        ui.set_typeface(i32::from(display.typeface));
        ui.set_scale((i32::from(display.scale_percent) - 90 + 5) / 10);
        ui.set_toolbox(display.toolbox);
        ui.set_wait_inclusive(display.wait_inclusive);
        ui.set_rolling(display.rolling);
        ui.set_low_memory(display.low_memory);
        #[cfg(windows)]
        {
            ui.set_supports_autostart(true);
            ui.set_autostart(super::desktop::autostart_enabled());
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            ui.set_supports_autostart(true);
            ui.set_autostart(unix_autostart_enabled());
        }
        window
            .global::<crate::SyncUi>()
            .set_auto_check_updates(display.auto_check_updates);
        ui.set_refresh_seconds(display.refresh_seconds as i32);
        ui.set_refresh_index(
            REFRESH
                .iter()
                .position(|value| *value == display.refresh_seconds)
                .unwrap_or(3) as i32,
        );
        ui.set_billing_day(i32::from(self.billing_day()));
        ui.set_decimals(i32::from(self.settings.decimals));
        ui.set_exchange(decimal(display.rate_millionths, 6).into());
        ui.set_online_rate(
            !matches!(self.mode, DataMode::Demo)
                && (display.rate_online || self.prices.quote_job.is_some()),
        );
        if self.prices.quote_job.is_none() {
            ui.set_rate_quote(
                display
                    .online_quote
                    .as_ref()
                    .map(|quote| format!("{} · {}", decimal(quote.rate, 6), quote.label()))
                    .unwrap_or_else(|| "等待报价".into())
                    .into(),
            );
        }
        ui.set_mode(self.mode_label.as_str().into());
        ui.set_demo(matches!(self.mode, DataMode::Demo));
        ui.set_live(matches!(self.mode, DataMode::Live(_)));
        let history = window.global::<crate::HistoryUi>();
        history.set_demo(ui.get_demo());
        history.set_live(ui.get_live());
        ui.set_db_file(match &self.mode {
            DataMode::ReadOnly(path) | DataMode::Live(path) if !display.privacy => {
                path.to_string_lossy().to_string().into()
            }
            _ => SharedString::default(),
        });
        ui.set_busy(
            self.source_selection.is_some() || window.get_refreshing() || window.get_loading(),
        );
    }

    pub(super) fn diagnostics(&self, window: &AppWindow) {
        let ui = window.global::<PreferencesUi>();
        ui.set_busy(
            self.source_selection.is_some() || window.get_refreshing() || window.get_loading(),
        );
        ui.set_clock(Local::now().format("更新于 %H:%M:%S").to_string().into());
        let Some(data) = self
            .current
            .as_ref()
            .filter(|current| current.selection == self.selection)
        else {
            ui.set_diagnostics(Default::default());
            ui.set_sources(Default::default());
            return;
        };
        let snapshot = &data.data.snapshot;
        let local = &snapshot.local;
        let identity = snapshot
            .identity
            .as_ref()
            .map(|value| value.device_id.as_str())
            .unwrap_or("");
        let id = if identity.is_empty() {
            "未初始化".to_owned()
        } else if self.preferences.display.privacy {
            crate::privacy::masked_id("device-id", identity)
        } else {
            identity.chars().take(22).collect()
        };
        let mut facts = vec![
            fact(
                "数据库结构",
                format!(
                    "v{} / v{}",
                    snapshot.schema_version,
                    tokenscope_local_store::schema::VERSION
                ),
                "当前版本 / 预期版本",
            ),
            fact("本机设备 ID", id, ""),
            fact(
                "统计时区",
                snapshot.time_zone.as_str(),
                if snapshot.time_zone_valid {
                    "设备时区"
                } else {
                    "已回退到 UTC"
                },
            ),
            fact(
                "有效记录",
                format_number(local.record_count),
                self.selection.label(),
            ),
            fact("本机用量", format_number(local.total_tokens), "Token"),
            fact(
                "数据修订号",
                format_number(snapshot.data_revision),
                "快照版本",
            ),
            fact(
                "来源检查点",
                format_number(
                    snapshot
                        .source_health
                        .iter()
                        .map(|source| source.source_count)
                        .sum(),
                ),
                "本机",
            ),
            fact(
                "待同步",
                format_number(snapshot.sync_status.pending),
                format!(
                    "延迟 {} · 阻塞 {}",
                    snapshot.sync_status.deferred, snapshot.sync_status.blocked
                ),
            ),
        ];
        if let DataMode::ReadOnly(path) | DataMode::Live(path) = &self.mode {
            let mut wal = path.as_os_str().to_os_string();
            wal.push("-wal");
            let db_size = path
                .metadata()
                .map(|info| file_size(info.len()))
                .unwrap_or_else(|_| "读取失败".to_owned());
            let wal_size = std::fs::metadata(&wal)
                .map(|info| file_size(info.len()))
                .unwrap_or_else(|_| "—".to_owned());
            facts.insert(0, fact("数据库大小", db_size, format!("WAL {wal_size}")));
        }
        ui.set_diagnostics(model(facts));
        ui.set_sources(model(
            snapshot
                .source_health
                .iter()
                .map(|row| {
                    fact(
                        crate::format::format_tool_label(&row.tool_id),
                        match row.status.as_str() {
                            "complete" => "正常",
                            "partial" => "部分",
                            "degraded" => "异常",
                            _ => "未知",
                        },
                        format!(
                            "{} 个来源 · {}",
                            row.source_count,
                            crate::format::format_relative_time(
                                row.last_scan_ms,
                                Local::now().timestamp_millis()
                            )
                        ),
                    )
                })
                .collect(),
        ));
    }

    fn change_setting(&mut self, window: &AppWindow, key: &str, index: i32) -> Result<(), String> {
        if key == "billing" && (1..=31).contains(&index) && matches!(self.mode, DataMode::Live(_)) {
            return self.save_live_day(index as u8);
        }
        let display = &mut self.preferences.display;
        let on = index == 1;
        match key {
            "font" if (0..8).contains(&index) => display.typeface = index as u8,
            "scale" if (0..=4).contains(&index) => display.scale_percent = (90 + index * 10) as u16,
            "visual" => display.visual = on,
            "toolbox" => {
                display.toolbox = on;
                navigation::update_items(window, on);
            }
            "wait" => display.wait_inclusive = on,
            "rolling" => display.rolling = on,
            "low-memory" => display.low_memory = on,
            "auto-update" => display.auto_check_updates = on,
            #[cfg(windows)]
            "autostart" => super::desktop::set_autostart(on, &self.mode)?,
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            "autostart" => set_unix_autostart(on, &self.mode)?,
            "navigation" => display.horizontal = on,
            "billing" if (1..=31).contains(&index) => display.billing_day = index as u8,
            "refresh" if (0..6).contains(&index) => {
                display.refresh_seconds = REFRESH[index as usize]
            }
            "currency" => display.currency_cny = Some(on),
            "online-rate" => {
                self.select_price(window, "online", index);
                return Ok(());
            }
            "decimals" if (0..=6).contains(&index) => {
                if self.settings.currency_cny {
                    display.cny_decimals = index as u8;
                } else {
                    display.usd_decimals = index as u8;
                }
            }
            _ => return Err("设置选项无效".into()),
        }
        self.apply_display(window);
        if key == "billing" {
            self.reload_accounts(window);
        }
        Ok(())
    }

    pub(super) fn apply_display(&mut self, window: &AppWindow) {
        let dark = self.settings.dark;
        self.settings = UiSettings::from_preferences(
            &self.preferences.display,
            matches!(self.mode, DataMode::Demo),
        );
        self.settings.dark = dark;
        if window.global::<crate::Accounts>().get_currency()
            != if self.settings.currency_cny {
                "CNY"
            } else {
                "USD"
            }
        {
            self.reset_accounts(window);
        }
        apply_theme(window, &self.settings);
        self.sync_settings(window);
        self.save_display(window);
        window.set_currency_cny(self.settings.currency_cny);
        self.render_prices(window);
        if let Err(error) = self.rebuild_view(window) {
            self.show_toast(window, &error, 2);
        }
    }

    fn browse_source(&mut self, window: &AppWindow, live: bool) {
        if self.source_selection.is_some() {
            return;
        }
        let ui = window.global::<PreferencesUi>();
        ui.set_feedback(Default::default());
        let result = spawn(move || {
            let mode = if live {
                DataMode::Live(crate::paths::database()?)
            } else {
                let Some(path) = rfd::FileDialog::new()
                    .set_title("只读打开 TokenScope 数据库")
                    .add_filter("SQLite 数据库", &["db", "sqlite", "sqlite3"])
                    .pick_file()
                else {
                    return Ok(None);
                };
                DataMode::ReadOnly(path)
            };
            check_source(&mode).map_err(|_| {
                if live {
                    "无法打开原版的本机数据库，请检查该设备是否已初始化 TokenScope。"
                } else {
                    "无法只读打开该文件，请确认它是兼容的 TokenScope 数据库。"
                }
            })?;
            Ok(Some(mode))
        });
        match result {
            Ok(job) => {
                self.source_selection = Some(job);
                ui.set_busy(true);
            }
            Err(error) => ui.set_feedback(error.into()),
        }
    }

    pub(super) fn poll_settings(&mut self, window: &AppWindow) {
        if let Some(result) = receive(&mut self.diagnostics_job) {
            let ui = window.global::<PreferencesUi>();
            ui.set_busy(false);
            if let Ok(report) = result {
                let mut rows: Vec<_> = report
                    .checks
                    .iter()
                    .map(|c| {
                        let prefix = match c.severity {
                            tokenscope_local_ipc::DiagnosticSeverity::Error => "[错误] ",
                            tokenscope_local_ipc::DiagnosticSeverity::Warning => "[警告] ",
                            tokenscope_local_ipc::DiagnosticSeverity::Info => "[提示] ",
                            tokenscope_local_ipc::DiagnosticSeverity::Ok => "[正常] ",
                        };
                        fact(
                            format!("{prefix}{}", c.title),
                            c.detail.as_str(),
                            c.action.as_deref().unwrap_or_default(),
                        )
                    })
                    .collect();
                if let Some(existing) = ui.get_diagnostics().row_data(0) {
                    if existing.label.starts_with("数据库大小") {
                        rows.insert(0, existing);
                    }
                }
                ui.set_diagnostics(model(rows));
                ui.set_clock(Local::now().format("诊断于 %H:%M:%S").to_string().into());
                let level = match report.overall {
                    tokenscope_local_ipc::DiagnosticSeverity::Error => 2,
                    tokenscope_local_ipc::DiagnosticSeverity::Warning => 1,
                    tokenscope_local_ipc::DiagnosticSeverity::Info
                    | tokenscope_local_ipc::DiagnosticSeverity::Ok => 0,
                };
                self.show_toast(
                    window,
                    &format!("诊断完成：共 {} 项检查", report.checks.len()),
                    level,
                );
            }
        }
        let Some(result) = receive(&mut self.source_selection) else {
            return;
        };
        let ui = window.global::<PreferencesUi>();
        ui.set_busy(false);
        match result {
            Ok(Some(mode)) => self.switch_source(window, mode),
            Ok(None) => {}
            Err(error) => ui.set_feedback(error.into()),
        }
    }

    fn switch_source(&mut self, window: &AppWindow, mode: DataMode) {
        let source = crate::finance::source(&mode, &self.preferences);
        self.history.close(window);
        self.history = Default::default();
        self.instructions.reset(window, &mode);
        self.mcp.reset(window, &mode);
        self.skills.reset(window, &mode);
        self.sync.reset(window, &mode);
        self.live.reset(window);
        self.quotas.reset(window);
        self.account_save = None;
        self.studio = None;
        self.reset_private_filters(window);
        self.mode_label = mode.label().into();
        self.mode = mode;
        self.clear_prices(window);
        let dark = self.settings.dark;
        self.settings = UiSettings::from_preferences(
            &self.preferences.display,
            matches!(self.mode, DataMode::Demo),
        );
        self.settings.dark = dark;
        window.set_currency_cny(self.settings.currency_cny);
        self.controller = Controller::new(source);
        self.invalidate_analysis(window, true);
        self.analysis = AnalysisState::default();
        self.current = None;
        self.reset_accounts(window);
        self.view = None;
        self.scope = DeviceScope::All;
        self.last_probe_request = None;
        self.last_probe_error = None;
        self.clear_return_range(window);
        window.set_selected_device_id("all".into());
        window.set_mode_label(self.mode_label.as_str().into());
        window.set_has_data(false);
        window.set_refreshing(false);
        window.invoke_dismiss_popups();
        window
            .global::<PreferencesUi>()
            .set_feedback(Default::default());
        self.start_request(window, RangeSelection::preset(RangePreset::All), false);
        self.sync_settings(window);
        self.diagnostics(window);
        self.show_toast(window, "已切换用量数据源", 0);
    }
}

#[cfg(target_os = "macos")]
fn unix_autostart_path() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").map(|h| {
        std::path::PathBuf::from(h)
            .join("Library")
            .join("LaunchAgents")
            .join("io.tokenscope.desktop-native.plist")
    })
}

#[cfg(target_os = "linux")]
fn unix_autostart_path() -> Option<std::path::PathBuf> {
    if let Some(root) = std::env::var_os("XDG_CONFIG_HOME") {
        return Some(
            std::path::PathBuf::from(root)
                .join("autostart")
                .join("tokenscope-native.desktop"),
        );
    }
    std::env::var_os("HOME").map(|h| {
        std::path::PathBuf::from(h)
            .join(".config")
            .join("autostart")
            .join("tokenscope-native.desktop")
    })
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn unix_autostart_enabled() -> bool {
    unix_autostart_path().is_some_and(|p| p.is_file())
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn set_unix_autostart(enable: bool, mode: &DataMode) -> Result<(), String> {
    let path = unix_autostart_path().ok_or("无法确定登录自启动目录")?;
    if !enable {
        if let Err(err) = std::fs::remove_file(&path) {
            if err.kind() != std::io::ErrorKind::NotFound {
                return Err(format!("无法移除自启动项：{err}"));
            }
        }
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|_| "无法取得程序位置")?;
    let exe_str = exe.to_string_lossy();
    let arg = match mode {
        DataMode::Demo => "--demo".to_owned(),
        DataMode::Live(_) => "--live".to_owned(),
        DataMode::ReadOnly(db) => format!("--db {}", db.to_string_lossy()),
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("无法创建自启动目录：{e}"))?;
    }
    #[cfg(target_os = "macos")]
    let content = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>Label</key><string>io.tokenscope.desktop-native</string><key>ProgramArguments</key><array><string>{exe_str}</string><string>--background</string><string>{arg}</string></array><key>RunAtLoad</key><true/></dict></plist>\n"
    );
    #[cfg(target_os = "linux")]
    let content = format!(
        "[Desktop Entry]\nType=Application\nName=TokenScope Native\nExec=\"{exe_str}\" --background {arg}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
    );
    std::fs::write(&path, content).map_err(|e| format!("无法写入自启动项：{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rates_are_parsed_without_floating_point_rounding() {
        assert_eq!(fixed_decimal("7.250001", 6, 1_000_000_000), Some(7_250_001));
        assert_eq!(decimal(7_250_001, 6), "7.250001");
        assert_eq!(decimal(7_250_000, 6), "7.25");
        for invalid in ["NaN", "-1", "1e9", "1001", "7.1234567", "1.4.3"] {
            assert!(fixed_decimal(invalid, 6, 1_000_000_000).is_none());
        }
    }
}
