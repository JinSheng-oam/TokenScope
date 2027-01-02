use super::{apply_theme, RuntimeState};
use crate::{AppWindow, NavItem, Navigation, Page, Theme};
use slint::winit_030::{winit, WinitWindowAccessor};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::rc::Rc;

const PAGES: [(Page, &str, &str); 12] = [
    (Page::Overview, "使用总览", "dashboard"),
    (Page::Quota, "额度活动", "quota"),
    (Page::Sessions, "会话分析", "sessions"),
    (Page::Models, "模型排行", "models"),
    (Page::Tools, "工具分析", "tools"),
    (Page::Projects, "项目分析", "projects"),
    (Page::Devices, "设备网络", "devices"),
    (Page::Skills, "技能库", "layers"),
    (Page::Instructions, "指令文件", "edit"),
    (Page::Mcp, "MCP 配置", "cpu"),
    (Page::Pricing, "模型定价", "pricing"),
    (Page::Settings, "系统设置", "settings"),
];

fn entry((id, label, icon): (Page, &str, &str)) -> NavItem {
    NavItem {
        id,
        label: label.into(),
        icon: icon.into(),
    }
}

pub(super) fn update_items(window: &AppWindow, toolbox: bool) {
    let navigation = window.global::<Navigation>();
    let links = |pages: &[(Page, &str, &str)]| {
        ModelRc::new(VecModel::from(
            pages.iter().copied().map(entry).collect::<Vec<_>>(),
        ))
    };
    navigation.set_monitoring(links(&PAGES[..7]));
    navigation.set_toolbox(links(if toolbox { &PAGES[7..11] } else { &[] }));
    let items: Vec<_> = PAGES
        .into_iter()
        .filter(|(page, _, _)| {
            toolbox
                || !matches!(
                    page,
                    Page::Skills | Page::Instructions | Page::Mcp | Page::Pricing
                )
        })
        .map(entry)
        .collect();
    window
        .global::<Navigation>()
        .set_items(ModelRc::new(VecModel::from(items)));
}

pub(super) fn install(window: &AppWindow, state: &Rc<RefCell<RuntimeState>>) {
    let navigation = window.global::<Navigation>();
    update_items(window, state.borrow().preferences.display.toolbox);
    navigation.set_current(entry(PAGES[0]));
    navigation.set_custom_frame(cfg!(target_os = "windows"));
    {
        let state = state.borrow();
        let display = &state.preferences.display;
        navigation.set_collapsed(display.collapsed);
        window.global::<Theme>().set_privacy(display.privacy);
        window
            .global::<Theme>()
            .set_mode(display.theme.as_str().into());
    }
    let weak = window.as_weak();
    navigation.on_window_action(move |action| {
        let Some(window) = weak.upgrade() else { return };
        let host = window.window();
        match action.as_str() {
            "drag" => {
                host.with_winit_window(|native| {
                    let _ = native.drag_window();
                });
            }
            "minimize" => host.set_minimized(true),
            "maximize" => {
                let maximize = !host.is_maximized();
                host.set_maximized(maximize);
                window.global::<Navigation>().set_maximized(maximize);
            }
            "close" => {
                host.dispatch_event(slint::platform::WindowEvent::CloseRequested);
            }
            _ => {}
        }
    });
    let weak = window.as_weak();
    let shared = Rc::clone(state);
    navigation.on_navigate(move |page| {
        if let Some(window) = weak.upgrade() {
            shared.borrow_mut().navigate(&window, page);
        }
    });
    let weak = window.as_weak();
    let shared = Rc::clone(state);
    navigation.on_theme_change(move |mode| {
        if let Some(window) = weak.upgrade() {
            shared.borrow_mut().select_theme(&window, mode.as_str());
        }
    });
    let weak = window.as_weak();
    let shared = Rc::clone(state);
    navigation.on_action(move |action| {
        if let Some(window) = weak.upgrade() {
            shared.borrow_mut().shell_action(&window, action.as_str());
        }
    });
}

#[cfg(windows)]
pub(super) fn apply_native_window_chrome(window: &AppWindow, dark: bool) {
    use slint::winit_030::winit::platform::windows::{Color, CornerPreference, WindowExtWindows};
    window.window().with_winit_window(|native| {
        let maximized = native.is_maximized();
        native.set_undecorated_shadow(true);
        native.set_corner_preference(if maximized {
            CornerPreference::DoNotRound
        } else {
            CornerPreference::Round
        });
        let border = if dark {
            Color::from_rgb(0x2B, 0x30, 0x3B)
        } else {
            Color::from_rgb(0xD5, 0xDC, 0xE6)
        };
        native.set_border_color(Some(border));
    });
}

#[cfg(not(windows))]
pub(super) fn apply_native_window_chrome(_window: &AppWindow, _dark: bool) {}

impl RuntimeState {
    pub(super) fn select_theme(&mut self, window: &AppWindow, mode: &str) {
        if !matches!(mode, "dark" | "light" | "system") {
            return;
        }
        self.preferences.display.theme = mode.to_owned();
        self.sync_theme(window);
        self.save_display(window);
    }

    pub(super) fn sync_theme(&mut self, window: &AppWindow) {
        let mode = self.preferences.display.theme.as_str();
        self.settings.dark = match mode {
            "dark" => true,
            "system" => {
                window
                    .window()
                    .with_winit_window(|native| native.theme())
                    .flatten()
                    == Some(winit::window::Theme::Dark)
            }
            _ => false,
        };
        window.global::<Theme>().set_mode(mode.into());
        apply_theme(window, &self.settings);
        apply_native_window_chrome(window, self.settings.dark);
        self.refresh_trend_presentation(window);
    }

    pub(super) fn save_display(&mut self, window: &AppWindow) {
        if let Some(saved) = &mut self.preferences_before_edit {
            saved.display.clone_from(&self.preferences.display);
            if let Some(path) = &self.preferences_path {
                if let Err(error) = crate::preferences::save_to_path(path, saved) {
                    self.show_toast(window, &format!("偏好保存失败：{error}"), 2);
                }
            }
        } else {
            self.persist_preferences(window);
        }
    }

    fn shell_action(&mut self, window: &AppWindow, action: &str) {
        match action {
            "collapse" => {
                self.preferences.display.collapsed = !self.preferences.display.collapsed;
                window
                    .global::<Navigation>()
                    .set_collapsed(self.preferences.display.collapsed);
                self.save_display(window);
            }
            "privacy" => {
                let privacy = !self.preferences.display.privacy;
                self.preferences.display.privacy = privacy;
                window.global::<Theme>().set_privacy(privacy);
                self.reset_accounts(window);
                self.sync_settings(window);
                window.invoke_dismiss_popups();
                self.reset_private_filters(window);
                if let Err(message) = self.rebuild_view(window) {
                    window.set_has_data(false);
                    self.show_toast(window, &message, 2);
                }
                self.save_display(window);
            }
            "device" => window.set_device_menu_open(!window.get_device_menu_open()),
            "return" => self.return_to_previous_range(window),
            "quota" => self.refresh_quota(window),
            "refresh" => self.refresh(window),
            "layout" if self.layout_editing => self.save_layout_edit(window),
            "layout" => self.begin_layout_editing(window),
            "export" if window.get_has_data() => window.set_export_open(true),
            "csv" | "json" | "md" | "copy" => self.export_report(window, action),
            "share" if window.get_has_data() => self.open_share(window),
            "export" | "share" => self.show_toast(window, "请等待数据加载完成", 1),
            _ => {}
        }
    }

    pub(super) fn navigate(&mut self, window: &AppWindow, page: Page) {
        let Some(item) = PAGES.iter().find(|item| item.0 == page) else {
            return;
        };
        if self.layout_editing {
            self.show_toast(window, "请先保存或取消当前看板布局", 1);
            return;
        }
        if window.global::<crate::HistoryUi>().get_saving() {
            return;
        }
        if window.global::<Navigation>().get_current().id == Page::Instructions
            && page != Page::Instructions
            && !self.guard_leave_instructions(window, page)
        {
            return;
        }
        if window.global::<Navigation>().get_current().id == Page::Skills
            && page != Page::Skills
            && !self.guard_leave_skills(window, page)
        {
            return;
        }
        if window.global::<Navigation>().get_current().id == Page::Mcp
            && page != Page::Mcp
            && !self.guard_leave_mcp(window, page)
        {
            return;
        }
        self.history.close(window);
        window.invoke_dismiss_popups();
        window.set_toast_visible(false);
        self.clear_chart_hover(window);
        window.global::<Navigation>().set_current(entry(*item));
        self.reset_accounts(window);
        if page == Page::Settings {
            self.sync_settings(window);
        }
        if page == Page::Pricing {
            self.enter_prices(window);
        }
        if page == Page::Instructions {
            self.enter_instructions(window);
        }
        if page == Page::Skills {
            self.enter_skills(window);
        }
        if page == Page::Mcp {
            self.enter_mcp(window);
        }
        if page == Page::Devices {
            self.enter_devices(window);
        }
        self.populate_page(window);
    }
}
