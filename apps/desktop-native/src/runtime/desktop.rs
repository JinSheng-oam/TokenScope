use std::cell::{Cell, RefCell};
use std::io::Cursor;
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use slint::winit_030::WinitWindowAccessor;
use slint::{CloseRequestResponse, ComponentHandle, Timer, TimerMode};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
use winreg::RegKey;

use super::{
    create_window, install_focus_cancel_handler, preferences, AppWindow, RuntimeState,
    POLL_INTERVAL,
};
use crate::data::{DataMode, RangeSelection};
use crate::format::{format_basis_points, format_compact_tokens};
use crate::optional_cards::unified_quotas;
use std::sync::{Arc, Mutex};

const LOGIN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const LOGIN_NAME: &str = "TokenScopeNative";

fn login_command(exe: &Path, mode: &DataMode) -> Result<String, String> {
    fn quoted(path: &Path) -> Result<String, String> {
        let text = path
            .to_str()
            .filter(|value| !value.contains(['"', '\r', '\n', '\0']) && !value.ends_with('\\'))
            .ok_or("启动路径无效")?;
        Ok(format!("\"{text}\""))
    }
    let arg = match mode {
        DataMode::Demo => "--demo".to_owned(),
        DataMode::Live(_) => "--live".into(),
        DataMode::ReadOnly(path) => format!("--db {}", quoted(path)?),
    };
    let command = format!("{} --background {arg}", quoted(exe)?);
    if command.encode_utf16().count() > 260 {
        return Err("启动路径过长，无法登记登录启动项".into());
    }
    Ok(command)
}

pub(super) fn autostart_enabled() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(LOGIN_KEY)
        .and_then(|key| key.get_value::<String, _>(LOGIN_NAME))
        .is_ok_and(|value| !value.trim().is_empty())
}

pub(super) fn set_autostart(enable: bool, mode: &DataMode) -> Result<(), String> {
    let registry = RegKey::predef(HKEY_CURRENT_USER);
    let key = registry
        .open_subkey_with_flags(LOGIN_KEY, KEY_SET_VALUE)
        .map_err(|_| "无法修改当前用户的登录启动项")?;
    if enable {
        let exe = std::env::current_exe().map_err(|_| "无法取得程序位置")?;
        let command = login_command(&exe, mode)?;
        key.set_value(LOGIN_NAME, &command)
            .map_err(|_| "无法保存登录启动项")?;
    } else if let Err(error) = key.delete_value(LOGIN_NAME) {
        if error.kind() != std::io::ErrorKind::NotFound {
            return Err("无法移除登录启动项".into());
        }
    }
    if autostart_enabled() != enable {
        return Err("登录启动项状态未能确认".into());
    }
    Ok(())
}

fn app_icon() -> Result<Icon, String> {
    let bytes = include_bytes!("../../../desktop/src-tauri/icons/tokenscope-v1/128x128.png");
    let mut reader = png::Decoder::new(Cursor::new(bytes))
        .read_info()
        .map_err(|error| error.to_string())?;
    let mut data = vec![0; reader.output_buffer_size().ok_or("应用图标尺寸无效")?];
    let info = reader
        .next_frame(&mut data)
        .map_err(|error| error.to_string())?;
    data.truncate(info.buffer_size());
    Icon::from_rgba(data, info.width, info.height).map_err(|error| error.to_string())
}

fn summary(
    mode: DataMode,
    prefs: &preferences::Preferences,
    alerts: &mut crate::alerts::Alerts,
) -> Result<[String; 3], String> {
    let source = crate::finance::source(&mode, prefs);
    let today = RangeSelection::today();
    let snapshot = source.load_snapshot(&today)?;
    let local = format!(
        "今日用量 · {} Token",
        format_compact_tokens(snapshot.local.total_tokens)
    );
    let extra = source.load_supplemental(&today)?;
    let notification_result = alerts.evaluate(&mode, prefs, &snapshot, &extra);
    let budget = extra
        .budget_status
        .and_then(|value| {
            value
                .rules
                .into_iter()
                .filter(|row| row.enabled)
                .map(|row| row.percent_used)
                .max_by(f64::total_cmp)
        })
        .map_or_else(
            || "预算 · 暂无启用规则".into(),
            |percent| format!("预算最高已用 · {percent:.1}%"),
        );
    let quotas = unified_quotas(
        &snapshot.codex_quota,
        &snapshot.antigravity_quota,
        snapshot.generated_at_ms,
    );
    let remaining = quotas
        .iter()
        .filter(|row| {
            !row.stale
                && row
                    .reset_at_ms
                    .is_none_or(|stamp| stamp > snapshot.generated_at_ms)
        })
        .filter_map(|row| row.remaining_basis_points)
        .min();
    let quota = remaining.map_or_else(
        || "额度 · 暂无有效快照".to_owned(),
        |value| format!("最低剩余额度 · {}", format_basis_points(Some(value))),
    );
    Ok([local, notification_result.err().unwrap_or(budget), quota])
}

struct Tray {
    icon: TrayIcon,
    fields: [MenuItem; 3],
    taskbar_item: CheckMenuItem,
    floating_item: CheckMenuItem,
    unlock_item: MenuItem,
    last_widget_menu: Cell<(bool, bool, bool)>,
    pending: Option<mpsc::Receiver<Result<[String; 3], String>>>,
    update_at: Instant,
    alerts: Arc<Mutex<crate::alerts::Alerts>>,
}

impl Tray {
    fn new() -> Result<Self, String> {
        let fields = ["今日用量 · 读取中", "预算 · 读取中", "额度 · 读取中"]
            .map(|label| MenuItem::new(label, false, None));
        let first = PredefinedMenuItem::separator();
        let second = PredefinedMenuItem::separator();
        let third = PredefinedMenuItem::separator();
        let taskbar_item = CheckMenuItem::with_id("taskbar", "任务栏监控条", true, false, None);
        let floating_item = CheckMenuItem::with_id("floating", "桌面悬浮小面板", true, false, None);
        let unlock_item = MenuItem::with_id("unlock", "解除悬浮窗穿透/锁定", false, None);
        let open = MenuItem::with_id("open", "打开 TokenScope", true, None);
        let refresh = MenuItem::with_id("refresh", "立即刷新额度", true, None);
        let quit = MenuItem::with_id("quit", "退出 TokenScope", true, None);
        let menu = Menu::with_items(&[
            &fields[0],
            &fields[1],
            &fields[2],
            &first,
            &taskbar_item,
            &floating_item,
            &unlock_item,
            &second,
            &refresh,
            &open,
            &third,
            &quit,
        ])
        .map_err(|error| error.to_string())?;
        let icon = TrayIconBuilder::new()
            .with_tooltip("TokenScope")
            .with_icon(app_icon()?)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .map_err(|error| error.to_string())?;
        Ok(Self {
            icon,
            fields,
            taskbar_item,
            floating_item,
            unlock_item,
            last_widget_menu: Cell::new((false, false, false)),
            pending: None,
            update_at: Instant::now(),
            alerts: Default::default(),
        })
    }

    fn sync_widgets(&self, host: &crate::widgets::WidgetHost) {
        let cfg = crate::widgets::current_config(host);
        let state = (
            cfg.taskbar.enabled,
            cfg.floating.enabled,
            cfg.floating.click_through || cfg.floating.locked,
        );
        if self.last_widget_menu.replace(state) == state {
            return;
        }
        self.taskbar_item.set_checked(state.0);
        self.floating_item.set_checked(state.1);
        self.unlock_item.set_enabled(state.2);
    }

    fn refresh(&mut self) {
        self.pending = None;
        self.update_at = Instant::now();
    }

    fn poll(&mut self, mode: &DataMode) {
        if let Some(result) = &self.pending {
            let values = match result.try_recv() {
                Ok(Ok(items)) => items,
                Err(mpsc::TryRecvError::Empty) => return,
                _ => [
                    "今日用量 · 暂不可用".into(),
                    "预算 · —".into(),
                    "额度 · —".into(),
                ],
            };
            let _ = self
                .icon
                .set_tooltip(Some(format!("TokenScope\n{}", values.join("\n"))));
            for (field, text) in self.fields.iter().zip(values) {
                field.set_text(text);
            }
            self.pending = None;
        }
        if self.pending.is_none() && self.update_at <= Instant::now() {
            self.update_at = Instant::now() + Duration::from_secs(60);
            let (sender, receiver) = mpsc::channel();
            let source = mode.clone();
            let alerts = Arc::clone(&self.alerts);
            if std::thread::Builder::new()
                .name("tokenscope-tray".into())
                .spawn(move || {
                    let prefs = preferences::default_path()
                        .ok()
                        .map(|path| preferences::load_from_path(&path).preferences)
                        .unwrap_or_default();
                    let result = alerts
                        .lock()
                        .map_err(|_| "无法读取通知状态".to_owned())
                        .and_then(|mut service| summary(source, &prefs, &mut service));
                    let _ = sender.send(result);
                })
                .is_ok()
            {
                self.pending = Some(receiver);
            }
        }
    }
}

struct Desktop {
    mode: DataMode,
    main: Option<(AppWindow, Rc<RefCell<RuntimeState>>)>,
    closed: Rc<Cell<bool>>,
    tray: Tray,
    widget_host: crate::widgets::WidgetHost,
    widget_rx: mpsc::Receiver<crate::widgets::WidgetHostCommand>,
}

fn restore_window_geometry_if_needed(window: &AppWindow) {
    window.window().with_winit_window(|host| {
        let Some(monitor) = host.current_monitor().or_else(|| host.primary_monitor()) else {
            return;
        };
        let mon_pos = monitor.position();
        let mon_size = monitor.size();
        let pos = host.outer_position().ok();
        let size = host.outer_size();
        let tiny = size.width < 400 || size.height < 300;
        let off_screen = pos.is_some_and(|p| {
            p.x < -10_000
                || p.y < -10_000
                || p.x + (size.width as i32) < mon_pos.x + 80
                || p.y + 40 < mon_pos.y
                || p.x > mon_pos.x + (mon_size.width as i32) - 80
                || p.y > mon_pos.y + (mon_size.height as i32) - 80
        });
        if tiny {
            let _ = host.request_inner_size(slint::winit_030::winit::dpi::LogicalSize::new(
                1200.0_f64, 800.0_f64,
            ));
        }
        if off_screen || tiny {
            let cx = mon_pos.x + ((mon_size.width.saturating_sub(1200)) / 2) as i32;
            let cy = mon_pos.y + ((mon_size.height.saturating_sub(800)) / 2) as i32;
            host.set_outer_position(slint::winit_030::winit::dpi::PhysicalPosition::new(
                cx.max(mon_pos.x),
                cy.max(mon_pos.y),
            ));
        }
    });
}

impl Desktop {
    fn show(&mut self) -> Result<(), String> {
        if self.main.is_none() {
            let (window, state) = create_window(
                self.mode.clone(),
                preferences::default_path().ok(),
                Some(self.widget_host.clone()),
            )?;
            install_focus_cancel_handler(&window, &state);
            let closed = self.closed.clone();
            window.window().on_close_requested(move || {
                closed.set(true);
                CloseRequestResponse::HideWindow
            });
            self.main = Some((window, state));
        }
        if let Some((window, state)) = &self.main {
            if !window.window().is_visible() {
                window.show().map_err(|error| error.to_string())?;
            }
            window.window().set_minimized(false);
            restore_window_geometry_if_needed(window);
            window
                .window()
                .with_winit_window(|host| host.focus_window());
            let mut state = state.borrow_mut();
            state.sync_theme(window);
            if state.current.is_some() {
                state.request_probe();
            }
        }
        Ok(())
    }

    fn tick(&mut self) {
        if let Some((window, state)) = &self.main {
            let mut state = state.borrow_mut();
            state.drain_events(window);
            let prev_dark = self
                .widget_host
                .app_dark
                .swap(state.settings.dark, std::sync::atomic::Ordering::Relaxed);
            if prev_dark != state.settings.dark {
                crate::widgets::notify_theme_changed();
            }
            let currency = state.settings.display_currency();
            crate::widgets::sync_currency(
                &self.widget_host,
                match currency.code {
                    crate::format::CurrencyCode::Usd => "USD",
                    crate::format::CurrencyCode::Cny => "CNY",
                },
                state.settings.rate_millionths as f64 / 1_000_000.0,
                currency.decimal_places,
            );
            crate::widgets::sync_speed_mode(
                &self.widget_host,
                state.preferences.display.wait_inclusive,
            );
            if self.mode != state.mode {
                self.mode = state.mode.clone();
                self.tray.refresh();
                crate::widgets::notify_data_changed();
            }
        }
        if self.closed.replace(false)
            && self
                .main
                .as_ref()
                .is_some_and(|(_, state)| state.borrow().preferences.display.low_memory)
        {
            self.main = None;
        }
        self.tray.poll(&self.mode);
        self.tray.sync_widgets(&self.widget_host);
        let mut open = false;
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            if event.id() == self.tray.icon.id()
                && matches!(
                    event,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                )
            {
                open = true;
            }
        }
        while let Ok(cmd) = self.widget_rx.try_recv() {
            match cmd {
                crate::widgets::WidgetHostCommand::OpenApp => open = true,
                crate::widgets::WidgetHostCommand::Refresh => {
                    self.tray.refresh();
                    if let Some((window, state)) = &self.main {
                        state.borrow_mut().refresh(window);
                    }
                }
            }
        }
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            match event.id().as_ref() {
                "open" => open = true,
                "quit" => {
                    crate::widgets::shutdown();
                    if let Some((window, _)) = self.main.take() {
                        let _ = window.hide();
                    }
                    let _ = slint::quit_event_loop();
                    return;
                }
                "refresh" => {
                    self.tray.refresh();
                    if let Some((window, state)) = &self.main {
                        let mut st = state.borrow_mut();
                        st.refresh(window);
                        st.refresh_quota(window);
                    }
                }
                "taskbar" => {
                    let _ = crate::widgets::update_config_in_place(&self.widget_host, |cfg| {
                        cfg.taskbar.enabled = !cfg.taskbar.enabled;
                    });
                    self.tray.sync_widgets(&self.widget_host);
                    if let Some((window, state)) = &self.main {
                        super::widgets_ui::sync_ui(window, &state.borrow());
                    }
                }
                "floating" => {
                    let _ = crate::widgets::update_config_in_place(&self.widget_host, |cfg| {
                        cfg.floating.enabled = !cfg.floating.enabled;
                    });
                    self.tray.sync_widgets(&self.widget_host);
                    if let Some((window, state)) = &self.main {
                        super::widgets_ui::sync_ui(window, &state.borrow());
                    }
                }
                "unlock" => {
                    let _ = crate::widgets::update_config_in_place(&self.widget_host, |cfg| {
                        cfg.floating.click_through = false;
                        cfg.floating.locked = false;
                    });
                    self.tray.sync_widgets(&self.widget_host);
                    if let Some((window, state)) = &self.main {
                        super::widgets_ui::sync_ui(window, &state.borrow());
                    }
                }
                _ => {}
            }
        }
        if open && self.show().is_err() {
            let _ = self
                .tray
                .icon
                .set_tooltip(Some("TokenScope · 无法打开主窗口"));
        }
    }
}

fn select_windows_backend() -> Result<(), String> {
    if std::env::var_os("SLINT_BACKEND").is_some_and(|value| !value.is_empty()) {
        return slint::BackendSelector::new()
            .select()
            .map_err(|error| error.to_string());
    }
    // Slint 1.16.1 defaults Skia on Windows to its CPU software surface unless Direct3D is requested.
    match slint::BackendSelector::new()
        .backend_name("winit".into())
        .require_d3d()
        .select()
    {
        Ok(()) => Ok(()),
        Err(error) => {
            eprintln!("TokenScope: Direct3D 后端不可用，回退默认 winit 渲染器：{error}");
            slint::BackendSelector::new()
                .backend_name("winit".into())
                .select()
                .map_err(|fallback| fallback.to_string())
        }
    }
}

pub(super) fn run(mode: DataMode, background: bool) -> Result<(), String> {
    select_windows_backend()?;
    crate::cli_bridge::publish_bundled_cli();
    if let DataMode::Live(db) = &mode {
        if std::env::var_os("TOKENSCOPE_NATIVE_NO_AUTO_AGENT").is_none() {
            let db_path = db.clone();
            let _ = std::thread::Builder::new()
                .name("tokenscope-agent-boot".into())
                .spawn(move || {
                    if matches!(
                        crate::agent::status(&db_path),
                        Ok(crate::agent::State::Stopped)
                    ) {
                        if let Err(err) = crate::agent::start(&db_path) {
                            eprintln!("TokenScope native auto-start agent warning: {err}");
                        }
                    }
                });
        }
    }
    let (widget_tx, widget_rx) = mpsc::channel();
    // Isolate native widget configuration so running alongside Tauri never collides.
    let config_dir = preferences::default_path()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .or_else(|| crate::paths::config_dir().ok())
        .unwrap_or_else(std::env::temp_dir);
    let app_dark = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let widget_host =
        crate::widgets::WidgetHost::new(mode.clone(), config_dir, app_dark, widget_tx);
    crate::widgets::init(widget_host.clone());
    let mut desktop = Desktop {
        mode,
        main: None,
        closed: Rc::new(Cell::new(false)),
        tray: Tray::new()?,
        widget_host,
        widget_rx,
    };
    if !background {
        desktop.show()?;
    }
    let poll = Timer::default();
    poll.start(TimerMode::Repeated, POLL_INTERVAL, move || desktop.tick());
    let result = slint::run_event_loop_until_quit().map_err(|error| error.to_string());
    poll.stop();
    crate::widgets::shutdown();
    let _ = crate::agent::stop();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_command_quotes_both_paths_and_preserves_demo() {
        let path = Path::new(r"D:\示例 目录\desktop.exe");
        assert_eq!(
            login_command(path, &DataMode::Demo).unwrap(),
            r#""D:\示例 目录\desktop.exe" --background --demo"#
        );
        assert_eq!(
            login_command(path, &DataMode::ReadOnly(r"C:\资料 目录\用量.db".into())).unwrap(),
            r#""D:\示例 目录\desktop.exe" --background --db "C:\资料 目录\用量.db""#
        );
        assert!(login_command(path, &DataMode::ReadOnly("bad\" --demo".into())).is_err());
    }

    #[test]
    fn reads_tray_assets_and_summary_from_offline_data() {
        assert!(app_icon().is_ok());
        let items = summary(DataMode::Demo, &Default::default(), &mut Default::default()).unwrap();
        assert!(items[0].ends_with("Token"));
        assert!(items[1].contains("预算"));
        assert!(items[2].contains("额度"));
    }
}
