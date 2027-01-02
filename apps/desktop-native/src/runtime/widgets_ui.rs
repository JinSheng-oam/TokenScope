use std::cell::RefCell;
use std::rc::Rc;

use slint::ComponentHandle;

use crate::runtime::RuntimeState;
use crate::widgets::{
    self, FloatingLayout, TaskbarAnchor, WidgetAccentColor, WidgetBackdrop, WidgetClickAction,
    WidgetMetric, WidgetThemeMode, WidgetsConfig,
};
use crate::{AppWindow, WidgetsUi};

fn metric_index_taskbar(metric: WidgetMetric) -> Option<usize> {
    match metric {
        WidgetMetric::TodayTokens => Some(0),
        WidgetMetric::TodayCost => Some(1),
        WidgetMetric::LowestQuota => Some(2),
        WidgetMetric::LiveSpeed => Some(3),
        WidgetMetric::Budget => Some(4),
        WidgetMetric::CacheHitRate => Some(5),
        _ => None,
    }
}

fn taskbar_metric_from_index(idx: i32) -> Option<WidgetMetric> {
    match idx {
        0 => Some(WidgetMetric::TodayTokens),
        1 => Some(WidgetMetric::TodayCost),
        2 => Some(WidgetMetric::LowestQuota),
        3 => Some(WidgetMetric::LiveSpeed),
        4 => Some(WidgetMetric::Budget),
        5 => Some(WidgetMetric::CacheHitRate),
        _ => None,
    }
}

fn floating_metric_from_index(idx: i32) -> Option<WidgetMetric> {
    match idx {
        0 => Some(WidgetMetric::TodayTokens),
        1 => Some(WidgetMetric::TodayCost),
        2 => Some(WidgetMetric::CacheHitRate),
        3 => Some(WidgetMetric::CacheSavings),
        4 => Some(WidgetMetric::Budget),
        5 => Some(WidgetMetric::CodexQuota),
        6 => Some(WidgetMetric::AntigravityQuota),
        7 => Some(WidgetMetric::LiveSpeed),
        8 => Some(WidgetMetric::ToolBreakdown),
        9 => Some(WidgetMetric::DailyTrend),
        _ => None,
    }
}

fn theme_to_tb(mode: WidgetThemeMode) -> i32 {
    match mode {
        WidgetThemeMode::SystemTaskbar => 0,
        WidgetThemeMode::FollowApp => 1,
        WidgetThemeMode::Dark => 2,
        WidgetThemeMode::Light => 3,
    }
}

fn tb_to_theme(i: i32) -> WidgetThemeMode {
    match i {
        1 => WidgetThemeMode::FollowApp,
        2 => WidgetThemeMode::Dark,
        3 => WidgetThemeMode::Light,
        _ => WidgetThemeMode::SystemTaskbar,
    }
}

fn theme_to_fl(mode: WidgetThemeMode) -> i32 {
    match mode {
        WidgetThemeMode::Dark => 1,
        WidgetThemeMode::Light => 2,
        _ => 0,
    }
}

fn fl_to_theme(i: i32) -> WidgetThemeMode {
    match i {
        1 => WidgetThemeMode::Dark,
        2 => WidgetThemeMode::Light,
        _ => WidgetThemeMode::FollowApp,
    }
}

fn accent_to_idx(a: WidgetAccentColor) -> i32 {
    match a {
        WidgetAccentColor::Indigo => 0,
        WidgetAccentColor::Emerald => 1,
        WidgetAccentColor::Sky => 2,
        WidgetAccentColor::Amber => 3,
        WidgetAccentColor::Rose => 4,
    }
}

fn idx_to_accent(i: i32) -> WidgetAccentColor {
    match i {
        1 => WidgetAccentColor::Emerald,
        2 => WidgetAccentColor::Sky,
        3 => WidgetAccentColor::Amber,
        4 => WidgetAccentColor::Rose,
        _ => WidgetAccentColor::Indigo,
    }
}

fn backdrop_to_idx(b: WidgetBackdrop) -> i32 {
    match b {
        WidgetBackdrop::None => 0,
        WidgetBackdrop::Blur => 1,
        WidgetBackdrop::Acrylic => 2,
        WidgetBackdrop::Mica => 3,
        WidgetBackdrop::MicaAlt => 4,
    }
}

fn idx_to_backdrop(i: i32) -> WidgetBackdrop {
    match i {
        1 => WidgetBackdrop::Blur,
        2 => WidgetBackdrop::Acrylic,
        3 => WidgetBackdrop::Mica,
        4 => WidgetBackdrop::MicaAlt,
        _ => WidgetBackdrop::None,
    }
}

fn action_to_idx(a: WidgetClickAction) -> i32 {
    match a {
        WidgetClickAction::OpenApp => 0,
        WidgetClickAction::Refresh => 1,
        WidgetClickAction::ToggleOther => 2,
        WidgetClickAction::None => 3,
    }
}

fn idx_to_action(i: i32) -> WidgetClickAction {
    match i {
        1 => WidgetClickAction::Refresh,
        2 => WidgetClickAction::ToggleOther,
        3 => WidgetClickAction::None,
        _ => WidgetClickAction::OpenApp,
    }
}

fn mode_label(mode: &str, err: Option<&str>) -> String {
    let base = match mode {
        "overlay" => "安全悬浮",
        "layered" => "已嵌入 · 分层",
        "gdi" => "已嵌入 · GDI",
        "fallback" => "已回退悬浮",
        _ => "",
    };
    match (base, err) {
        ("", _) => String::new(),
        (b, Some(e)) if !e.is_empty() => format!("{b} · {e}"),
        (b, _) => b.to_owned(),
    }
}

pub(super) fn sync_ui(window: &AppWindow, state: &RuntimeState) {
    let ui = window.global::<WidgetsUi>();
    ui.set_supported(widgets::is_supported_platform());
    let Some(host) = &state.widget_host else {
        ui.set_available(false);
        return;
    };
    ui.set_available(true);
    let cfg = widgets::current_config(host);
    apply_config_to_ui(&ui, &cfg);
    let (mode, err) = widgets::taskbar_status(host);
    ui.set_tb_status(mode_label(mode, err.as_deref()).into());
}

fn apply_config_to_ui(ui: &WidgetsUi<'_>, cfg: &WidgetsConfig) {
    ui.set_refresh_index(match cfg.refresh_interval_sec {
        1 => 0,
        3 => 1,
        5 => 2,
        10 => 3,
        _ => 4,
    });
    ui.set_tb_enabled(cfg.taskbar.enabled);
    ui.set_tb_anchor(match cfg.taskbar.anchor {
        TaskbarAnchor::TrayLeft => 0,
        TaskbarAnchor::BarLeft => 1,
        TaskbarAnchor::CustomOffset => 2,
    });
    ui.set_tb_theme(theme_to_tb(cfg.taskbar.theme));
    ui.set_tb_accent(accent_to_idx(cfg.taskbar.accent));
    ui.set_tb_backdrop(backdrop_to_idx(cfg.taskbar.backdrop));
    ui.set_tb_action(action_to_idx(cfg.taskbar.click_action));
    ui.set_tb_labels(cfg.taskbar.show_labels);
    ui.set_tb_dots(cfg.taskbar.show_dots);
    ui.set_tb_border(cfg.taskbar.show_border);
    ui.set_tb_hide_fs(cfg.taskbar.auto_hide_fullscreen);
    ui.set_tb_embed(cfg.taskbar.embed_in_taskbar);
    ui.set_tb_embed_gdi(cfg.taskbar.embed_gdi_child);
    ui.set_tb_offset_x(cfg.taskbar.offset_x);
    ui.set_tb_offset_y(cfg.taskbar.offset_y);
    ui.set_tb_scale(cfg.taskbar.scale);
    ui.set_tb_opacity(cfg.taskbar.opacity);
    ui.set_tb_radius(cfg.taskbar.corner_radius as i32);
    let tb_mask = cfg
        .taskbar
        .metrics
        .iter()
        .filter_map(|m| metric_index_taskbar(*m))
        .fold(0_i32, |acc, i| acc | (1 << i));
    ui.set_tb_m0((tb_mask & (1 << 0)) != 0);
    ui.set_tb_m1((tb_mask & (1 << 1)) != 0);
    ui.set_tb_m2((tb_mask & (1 << 2)) != 0);
    ui.set_tb_m3((tb_mask & (1 << 3)) != 0);
    ui.set_tb_m4((tb_mask & (1 << 4)) != 0);
    ui.set_tb_m5((tb_mask & (1 << 5)) != 0);

    ui.set_fl_enabled(cfg.floating.enabled);
    ui.set_fl_title(cfg.floating.title.clone().into());
    ui.set_fl_layout(match cfg.floating.layout {
        FloatingLayout::Compact => 0,
        FloatingLayout::Standard => 1,
        FloatingLayout::Minimal => 2,
    });
    ui.set_fl_theme(theme_to_fl(cfg.floating.theme));
    ui.set_fl_accent(accent_to_idx(cfg.floating.accent));
    ui.set_fl_backdrop(backdrop_to_idx(cfg.floating.backdrop));
    ui.set_fl_action(action_to_idx(cfg.floating.click_action));
    ui.set_fl_scale(cfg.floating.scale);
    ui.set_fl_opacity(cfg.floating.opacity);
    ui.set_fl_radius(cfg.floating.corner_radius as i32);
    ui.set_fl_header(cfg.floating.show_header);
    ui.set_fl_border(cfg.floating.show_border);
    ui.set_fl_shadow(cfg.floating.show_shadow);
    ui.set_fl_snap(cfg.floating.snap_to_edges);
    ui.set_fl_hide_fs(cfg.floating.auto_hide_fullscreen);
    ui.set_fl_topmost(cfg.floating.always_on_top);
    ui.set_fl_pin(cfg.floating.pin_to_desktop);
    ui.set_fl_through(cfg.floating.click_through);
    ui.set_fl_locked(cfg.floating.locked);

    let has = |m: WidgetMetric| cfg.floating.metrics.contains(&m);
    ui.set_fl_m0(has(WidgetMetric::TodayTokens));
    ui.set_fl_m1(has(WidgetMetric::TodayCost));
    ui.set_fl_m2(has(WidgetMetric::CacheHitRate));
    ui.set_fl_m3(has(WidgetMetric::CacheSavings));
    ui.set_fl_m4(has(WidgetMetric::Budget));
    ui.set_fl_m5(has(WidgetMetric::CodexQuota));
    ui.set_fl_m6(has(WidgetMetric::AntigravityQuota));
    ui.set_fl_m7(has(WidgetMetric::LiveSpeed));
    ui.set_fl_m8(has(WidgetMetric::ToolBreakdown));
    ui.set_fl_m9(has(WidgetMetric::DailyTrend));
}

pub(super) fn install(window: &AppWindow, state: &Rc<RefCell<RuntimeState>>) {
    sync_ui(window, &state.borrow());
    let ui = window.global::<WidgetsUi>();
    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_command(move |key, val| {
        let Some(window) = weak.upgrade() else {
            return;
        };
        let st = shared.borrow();
        let Some(host) = st.widget_host.clone() else {
            return;
        };
        let res = if key.as_str() == "reset-pos" {
            widgets::reset_floating_position(&host)
        } else {
            widgets::update_config_in_place(&host, |cfg| {
                apply_command(cfg, key.as_str(), val);
            })
        };
        match res {
            Ok(cfg) => {
                let ui = window.global::<WidgetsUi>();
                apply_config_to_ui(&ui, &cfg);
                let (mode, err) = widgets::taskbar_status(&host);
                ui.set_tb_status(mode_label(mode, err.as_deref()).into());
                if key.as_str() == "reset-pos" {
                    st.show_toast(&window, "已重置悬浮窗位置与穿透状态", 0);
                } else if key.as_str() == "tb-embed" {
                    st.show_toast(
                        &window,
                        if val != 0 {
                            "已开启嵌入模式（Win11 将自动保持安全悬浮）"
                        } else {
                            "已切换回安全悬浮模式"
                        },
                        0,
                    );
                }
            }
            Err(err) => st.show_toast(&window, &err, 2),
        }
    });

    let weak_num = window.as_weak();
    let shared_num = Rc::clone(state);
    ui.on_set_number(move |key, val| {
        let Some(window) = weak_num.upgrade() else {
            return;
        };
        let st = shared_num.borrow();
        let Some(host) = st.widget_host.clone() else {
            return;
        };
        match widgets::update_config_in_place(&host, |cfg| match key.as_str() {
            "tb-offset-x" => cfg.taskbar.offset_x = val.round() as i32,
            "tb-offset-y" => cfg.taskbar.offset_y = val.round() as i32,
            "tb-scale" => cfg.taskbar.scale = val,
            "tb-opacity" => cfg.taskbar.opacity = val,
            "tb-radius" => cfg.taskbar.corner_radius = val.round().clamp(0.0, 20.0) as u8,
            "fl-scale" => cfg.floating.scale = val,
            "fl-opacity" => cfg.floating.opacity = val,
            "fl-radius" => cfg.floating.corner_radius = val.round().clamp(0.0, 24.0) as u8,
            _ => {}
        }) {
            Ok(cfg) => {
                let ui = window.global::<WidgetsUi>();
                apply_config_to_ui(&ui, &cfg);
            }
            Err(err) => st.show_toast(&window, &err, 2),
        }
    });

    let weak_title = window.as_weak();
    let shared_title = Rc::clone(state);
    ui.on_set_title(move |title| {
        let Some(window) = weak_title.upgrade() else {
            return;
        };
        let st = shared_title.borrow();
        let Some(host) = st.widget_host.clone() else {
            return;
        };
        match widgets::update_config_in_place(&host, |cfg| {
            cfg.floating.title = title.to_string();
        }) {
            Ok(cfg) => {
                let ui = window.global::<WidgetsUi>();
                apply_config_to_ui(&ui, &cfg);
                st.show_toast(&window, "已更新悬浮窗标题", 0);
            }
            Err(err) => st.show_toast(&window, &err, 2),
        }
    });
}

fn toggle_metric(list: &mut Vec<WidgetMetric>, metric: WidgetMetric) {
    if let Some(pos) = list.iter().position(|m| *m == metric) {
        if list.len() > 1 {
            list.remove(pos);
        }
    } else {
        list.push(metric);
    }
}

fn apply_command(cfg: &mut WidgetsConfig, key: &str, val: i32) {
    match key {
        "refresh" => {
            cfg.refresh_interval_sec = match val {
                0 => 1,
                1 => 3,
                2 => 5,
                3 => 10,
                _ => 30,
            };
        }
        "tb-enabled" => cfg.taskbar.enabled = val != 0,
        "tb-anchor" => {
            cfg.taskbar.anchor = match val {
                1 => TaskbarAnchor::BarLeft,
                2 => TaskbarAnchor::CustomOffset,
                _ => TaskbarAnchor::TrayLeft,
            };
        }
        "tb-theme" => cfg.taskbar.theme = tb_to_theme(val),
        "tb-accent" => cfg.taskbar.accent = idx_to_accent(val),
        "tb-backdrop" => {
            let next = idx_to_backdrop(val);
            if cfg.taskbar.backdrop == WidgetBackdrop::None
                && next != WidgetBackdrop::None
                && cfg.taskbar.opacity > 0.78
            {
                cfg.taskbar.opacity = 0.72;
            }
            cfg.taskbar.backdrop = next;
        }
        "tb-action" => cfg.taskbar.click_action = idx_to_action(val),
        "tb-labels" => cfg.taskbar.show_labels = val != 0,
        "tb-dots" => cfg.taskbar.show_dots = val != 0,
        "tb-border" => cfg.taskbar.show_border = val != 0,
        "tb-hide-fs" => cfg.taskbar.auto_hide_fullscreen = val != 0,
        "tb-embed" => {
            let next_embed = val != 0;
            cfg.taskbar.embed_in_taskbar = next_embed;
            if !next_embed {
                cfg.taskbar.embed_gdi_child = false;
            }
        }
        "tb-embed-gdi" => cfg.taskbar.embed_gdi_child = val != 0,
        "tb-metric" => {
            if let Some(m) = taskbar_metric_from_index(val) {
                toggle_metric(&mut cfg.taskbar.metrics, m);
            }
        }
        "fl-enabled" => cfg.floating.enabled = val != 0,
        "fl-layout" => {
            cfg.floating.layout = match val {
                0 => FloatingLayout::Compact,
                2 => FloatingLayout::Minimal,
                _ => FloatingLayout::Standard,
            };
        }
        "fl-theme" => cfg.floating.theme = fl_to_theme(val),
        "fl-accent" => cfg.floating.accent = idx_to_accent(val),
        "fl-backdrop" => {
            let next = idx_to_backdrop(val);
            if cfg.floating.backdrop == WidgetBackdrop::None
                && next != WidgetBackdrop::None
                && cfg.floating.opacity > 0.78
            {
                cfg.floating.opacity = 0.72;
            }
            cfg.floating.backdrop = next;
        }
        "fl-action" => cfg.floating.click_action = idx_to_action(val),
        "fl-header" => cfg.floating.show_header = val != 0,
        "fl-border" => cfg.floating.show_border = val != 0,
        "fl-shadow" => cfg.floating.show_shadow = val != 0,
        "fl-snap" => cfg.floating.snap_to_edges = val != 0,
        "fl-hide-fs" => cfg.floating.auto_hide_fullscreen = val != 0,
        "fl-topmost" => cfg.floating.always_on_top = val != 0,
        "fl-pin" => cfg.floating.pin_to_desktop = val != 0,
        "fl-through" => cfg.floating.click_through = val != 0,
        "fl-locked" => cfg.floating.locked = val != 0,
        "fl-metric" => {
            if let Some(m) = floating_metric_from_index(val) {
                toggle_metric(&mut cfg.floating.metrics, m);
            }
        }
        _ => {}
    }
}
