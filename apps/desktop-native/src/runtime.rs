use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{Duration as ChronoDuration, Local};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};

use crate::controller::{Controller, ControllerEvent, OverviewData};
use crate::data::{DataMode, DemoSource, OverviewSource, RangeSelection, ReadOnlySource};
use crate::format::{CurrencyCode, DisplayCurrency};
use crate::projection::DeviceScope;
use crate::view_model::{build_overview_view_parts, OverviewViewModel};
use crate::{
    AppWindow, DeviceOptionData, MetricsData, ModelRowData, SessionRowData, SourceRowData, Theme,
    TrendData, TrendPointData,
};

const POLL_INTERVAL: Duration = Duration::from_millis(35);
const PROBE_DEBOUNCE: Duration = Duration::from_secs(15);
const PROBE_ERROR_COOLDOWN: Duration = Duration::from_secs(300);

#[derive(Clone, Debug, PartialEq)]
struct UiSettings {
    dark: bool,
    visual: bool,
    font_scale: f32,
    currency_cny: bool,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            dark: true,
            visual: true,
            font_scale: 1.0,
            currency_cny: false,
        }
    }
}

impl UiSettings {
    fn display_currency(&self) -> DisplayCurrency {
        if self.currency_cny {
            DisplayCurrency {
                code: CurrencyCode::Cny,
                rate_millionths: DisplayCurrency::DEFAULT_CNY_RATE_MILLIONTHS,
                decimal_places: 2,
            }
        } else {
            DisplayCurrency::USD
        }
    }
}

struct CurrentData {
    data: OverviewData,
    selection: RangeSelection,
}

struct RuntimeState {
    controller: Controller,
    selection: RangeSelection,
    scope: DeviceScope,
    current: Option<CurrentData>,
    view: Option<OverviewViewModel>,
    settings: UiSettings,
    mode_label: String,
    current_generation: u64,
    last_probe_request: Option<Instant>,
    last_probe_error: Option<Instant>,
}

pub fn run(mode: DataMode) -> Result<(), String> {
    let (source, mode_label): (Arc<dyn OverviewSource>, String) = match mode {
        DataMode::Demo => (Arc::new(DemoSource::new()), "离线样例".to_owned()),
        DataMode::ReadOnly(path) => (Arc::new(ReadOnlySource::new(path)), "只读数据".to_owned()),
    };
    let controller = Controller::new(Arc::clone(&source));
    let window = AppWindow::new().map_err(|error| error.to_string())?;
    let today = Local::now().date_naive();
    let initial_selection = RangeSelection::today();

    window.set_mode_label(mode_label.as_str().into());
    window.set_range_selected(initial_selection.api_range().into());
    window.set_range_label(initial_selection.label().into());
    window.set_custom_start(
        (today - ChronoDuration::days(6))
            .format("%Y-%m-%d")
            .to_string()
            .into(),
    );
    window.set_custom_end(today.format("%Y-%m-%d").to_string().into());
    window.set_loading(true);
    window.set_has_data(false);
    window.set_refreshing(false);

    let state = Rc::new(RefCell::new(RuntimeState {
        controller,
        selection: initial_selection.clone(),
        scope: DeviceScope::All,
        current: None,
        view: None,
        settings: UiSettings::default(),
        mode_label,
        current_generation: 0,
        last_probe_request: None,
        last_probe_error: None,
    }));

    apply_theme(&window, &state.borrow().settings);
    let generation = state.borrow().controller.request(initial_selection, false);
    state.borrow_mut().current_generation = generation;

    install_callbacks(&window, &state);
    let poll_timer = Timer::default();
    let weak_window = window.as_weak();
    let weak_state = Rc::downgrade(&state);
    poll_timer.start(TimerMode::Repeated, POLL_INTERVAL, move || {
        let (Some(window), Some(state)) = (weak_window.upgrade(), weak_state.upgrade()) else {
            return;
        };
        state.borrow_mut().drain_events(&window);
    });

    let result = window.run().map_err(|error| error.to_string());
    poll_timer.stop();
    result
}

fn install_callbacks(window: &AppWindow, state: &Rc<RefCell<RuntimeState>>) {
    let weak_window = window.as_weak();
    window.on_range_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |range| {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().request_preset(&window, range.as_str());
            }
        }
    });

    window.on_custom_range_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |start, end| {
            if let Some(window) = weak_window.upgrade() {
                state
                    .borrow_mut()
                    .request_custom(&window, start.as_str(), end.as_str());
            }
        }
    });

    window.on_device_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |id| {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().select_device(&window, id.as_str());
            }
        }
    });

    window.on_refresh_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move || {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().refresh(&window);
            }
        }
    });

    window.on_retry_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move || {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().retry(&window);
            }
        }
    });

    window.on_theme_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |dark| {
            if let Some(window) = weak_window.upgrade() {
                let mut state = state.borrow_mut();
                state.settings.dark = dark;
                apply_theme(&window, &state.settings);
            }
        }
    });

    window.on_style_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |visual| {
            if let Some(window) = weak_window.upgrade() {
                let mut state = state.borrow_mut();
                state.settings.visual = visual;
                apply_theme(&window, &state.settings);
            }
        }
    });

    window.on_font_scale_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |scale| {
            if let Some(window) = weak_window.upgrade() {
                let mut state = state.borrow_mut();
                state.settings.font_scale = scale.clamp(0.9, 1.16);
                apply_theme(&window, &state.settings);
            }
        }
    });

    window.on_currency_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |code| {
            if let Some(window) = weak_window.upgrade() {
                let mut state = state.borrow_mut();
                state.settings.currency_cny = code.as_str().eq_ignore_ascii_case("CNY");
                window.set_currency_cny(state.settings.currency_cny);
                if let Err(message) = state.rebuild_view(&window) {
                    state.show_toast(&window, &message, 2);
                }
            }
        }
    });

    window.on_edit_layout_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move || {
            if let Some(window) = weak_window.upgrade() {
                state.borrow().show_toast(
                    &window,
                    "可编辑布局将在下一阶段接入；当前使用默认 24 列布局",
                    0,
                );
            }
        }
    });

    window.on_model_detail_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |index| {
            if let Some(window) = weak_window.upgrade() {
                let state = state.borrow();
                let title = state
                    .view
                    .as_ref()
                    .and_then(|view| view.models.get(index.max(0) as usize))
                    .map(|row| row.accessible_title.clone())
                    .unwrap_or_default();
                window.set_models_detail(title.into());
            }
        }
    });

    window.on_model_detail_cleared({
        let weak_window = weak_window.clone();
        move || {
            if let Some(window) = weak_window.upgrade() {
                window.set_models_detail(SharedString::default());
            }
        }
    });

    window.on_probe_requested({
        let state = Rc::clone(state);
        move || {
            state.borrow_mut().request_probe();
        }
    });
}

impl RuntimeState {
    fn request_preset(&mut self, window: &AppWindow, range: &str) {
        let selection = match RangeSelection::from_ui(range, "", "") {
            Ok(selection) => selection,
            Err(message) => {
                self.show_toast(window, &message, 2);
                return;
            }
        };
        self.start_request(window, selection, false);
    }

    fn request_custom(&mut self, window: &AppWindow, start: &str, end: &str) {
        let selection = match RangeSelection::from_ui("custom", start, end) {
            Ok(selection) => selection,
            Err(message) => {
                self.show_toast(window, &message, 2);
                return;
            }
        };
        self.start_request(window, selection, false);
    }

    fn start_request(&mut self, window: &AppWindow, selection: RangeSelection, force: bool) {
        if !force
            && self.selection == selection
            && self
                .current
                .as_ref()
                .is_some_and(|current| current.selection == selection)
        {
            window.set_range_selected(selection.api_range().into());
            return;
        }
        self.selection = selection.clone();
        window.set_range_selected(selection.api_range().into());
        window.set_range_label(selection.label().into());
        window.set_error_visible(false);
        window.set_error_text(SharedString::default());
        window.set_models_detail(SharedString::default());
        if force {
            self.refresh(window);
            return;
        }
        self.current_generation = self.controller.request(selection.clone(), false);
        window.set_loading(true);
        window.set_has_data(false);
        window.set_refreshing(false);
    }

    fn refresh(&mut self, window: &AppWindow) {
        if window.get_refreshing() {
            return;
        }
        window.set_refreshing(true);
        window.set_error_visible(false);
        self.current_generation = self.controller.request(self.selection.clone(), true);
    }

    fn retry(&mut self, window: &AppWindow) {
        window.set_loading(true);
        window.set_has_data(false);
        window.set_error_visible(false);
        window.set_refreshing(false);
        self.current_generation = self.controller.request(self.selection.clone(), true);
    }

    fn select_device(&mut self, window: &AppWindow, id: &str) {
        let scope = match parse_scope_id(id) {
            Ok(scope) => scope,
            Err(message) => {
                self.show_toast(window, &message, 2);
                return;
            }
        };
        if self.scope == scope {
            return;
        }
        self.scope = scope;
        window.set_selected_device_id(scope_id(&self.scope).into());
        window.set_models_detail(SharedString::default());
        if let Err(message) = self.rebuild_view(window) {
            self.show_toast(window, &message, 2);
        }
    }

    fn request_probe(&mut self) {
        if self.current.is_none()
            || self
                .last_probe_request
                .is_some_and(|instant| instant.elapsed() < PROBE_DEBOUNCE)
        {
            return;
        }
        if self.controller.request_probe().is_some() {
            self.last_probe_request = Some(Instant::now());
        }
    }

    fn drain_events(&mut self, window: &AppWindow) {
        while let Some(event) = self.controller.try_recv() {
            self.handle_event(window, event);
        }
    }

    fn handle_event(&mut self, window: &AppWindow, event: ControllerEvent) {
        match event {
            ControllerEvent::Loaded {
                generation,
                selection,
                data,
                ..
            } => {
                if generation != self.current_generation {
                    return;
                }
                self.current = Some(CurrentData {
                    data,
                    selection: selection.clone(),
                });
                self.selection = selection.clone();
                window.set_range_selected(selection.api_range().into());
                window.set_range_label(selection.label().into());
                if let (Some(start), Some(end)) = selection.custom_strings() {
                    window.set_custom_start(start.into());
                    window.set_custom_end(end.into());
                }
                if let Err(message) = self.rebuild_view(window) {
                    window.set_loading(false);
                    window.set_refreshing(false);
                    window.set_has_data(false);
                    window.set_error_visible(true);
                    window.set_error_text(message.clone().into());
                    self.show_toast(window, &message, 2);
                }
                self.last_probe_error = None;
            }
            ControllerEvent::Unchanged { generation, .. } => {
                if generation == self.current_generation {
                    window.set_refreshing(false);
                }
            }
            ControllerEvent::Failed {
                generation,
                selection,
                message,
                ..
            } => {
                if generation != self.current_generation {
                    return;
                }
                window.set_loading(false);
                window.set_refreshing(false);
                let has_matching_data = self.current.as_ref().is_some_and(|current| {
                    current.selection == self.selection
                        && current.selection.request_key() == self.selection.request_key()
                });
                if selection.is_none() {
                    let should_notify = self
                        .last_probe_error
                        .is_none_or(|instant| instant.elapsed() >= PROBE_ERROR_COOLDOWN);
                    if should_notify {
                        self.last_probe_error = Some(Instant::now());
                        self.show_toast(window, &format!("后台变更检查失败：{message}"), 2);
                    }
                    return;
                }
                if has_matching_data {
                    self.show_toast(window, &format!("刷新失败，保留当前内容：{message}"), 2);
                } else {
                    window.set_has_data(false);
                    window.set_error_visible(true);
                    window.set_error_text(message.as_str().into());
                }
            }
        }
    }

    fn rebuild_view(&mut self, window: &AppWindow) -> Result<(), String> {
        let Some(current) = self.current.as_ref() else {
            return Ok(());
        };
        let now_ms = Local::now().timestamp_millis();
        let view = build_overview_view_parts(
            current.data.snapshot.as_ref(),
            &current.data.supplemental,
            &current.selection,
            &self.scope,
            &self.mode_label,
            self.settings.display_currency(),
            now_ms,
        )?;
        populate_window(
            window,
            &view,
            &self.scope,
            &current.selection,
            &self.settings,
        );
        self.view = Some(view);
        Ok(())
    }

    fn show_toast(&self, window: &AppWindow, message: &str, kind: i32) {
        window.set_toast_text(message.into());
        window.set_toast_kind(kind);
        window.set_toast_visible(true);
    }
}

fn parse_scope_id(id: &str) -> Result<DeviceScope, String> {
    if id == "all" {
        return Ok(DeviceScope::All);
    }
    if id == "local" {
        return Ok(DeviceScope::Local);
    }
    let remote_id = id
        .strip_prefix("device:")
        .ok_or_else(|| "无效的设备范围".to_owned())?;
    if remote_id.is_empty() {
        return Err("无效的远端设备标识".to_owned());
    }
    Ok(DeviceScope::Remote(remote_id.to_owned()))
}

fn scope_id(scope: &DeviceScope) -> String {
    match scope {
        DeviceScope::All => "all".to_owned(),
        DeviceScope::Local => "local".to_owned(),
        DeviceScope::Remote(id) => format!("device:{id}"),
    }
}

fn populate_window(
    window: &AppWindow,
    view: &OverviewViewModel,
    scope: &DeviceScope,
    selection: &RangeSelection,
    settings: &UiSettings,
) {
    window.set_range_label(view.range_label.as_str().into());
    window.set_device_label(view.device_label.as_str().into());
    window.set_selected_device_id(scope_id(scope).into());
    window.set_mode_label(view.mode_label.as_str().into());
    window.set_generated_label(view.generated_label.as_str().into());
    window.set_has_business_data(view.has_business_data);
    window.set_models_detail(SharedString::default());
    window.set_currency_cny(settings.currency_cny);
    window.set_range_selected(selection.api_range().into());

    let devices = view
        .devices
        .iter()
        .map(|device| DeviceOptionData {
            id: device.id.as_str().into(),
            label: device.label.as_str().into(),
            detail: device.detail.as_str().into(),
            tokens_compact: device.tokens_compact.as_str().into(),
        })
        .collect::<Vec<_>>();
    window.set_devices(ModelRc::new(VecModel::from(devices)));

    let metrics = &view.metrics;
    window.set_metrics(MetricsData {
        total_full: metrics.total_full.as_str().into(),
        total_compact: metrics.total_compact.as_str().into(),
        exact_ratio: metrics.exact_ratio.as_str().into(),
        non_cache_full: metrics.non_cache_full.as_str().into(),
        base_cost: metrics.base_cost.as_str().into(),
        input_full: metrics.input_full.as_str().into(),
        input_compact: metrics.input_compact.as_str().into(),
        input_share: metrics.input_share.as_str().into(),
        input_bar: metrics.input_bar,
        output_full: metrics.output_full.as_str().into(),
        output_compact: metrics.output_compact.as_str().into(),
        output_share: metrics.output_share.as_str().into(),
        output_bar: metrics.output_bar,
        reasoning_full: metrics.reasoning_full.as_str().into(),
        reasoning_share: metrics.reasoning_share.as_str().into(),
        cache_full: metrics.cache_full.as_str().into(),
        cache_compact: metrics.cache_compact.as_str().into(),
        cache_rate: metrics.cache_rate.as_str().into(),
        cache_bar: metrics.cache_bar,
        cache_read_full: metrics.cache_read_full.as_str().into(),
        cache_write_full: metrics.cache_write_full.as_str().into(),
        cache_savings: metrics.cache_savings.as_str().into(),
        unpriced_records: metrics.unpriced_records.as_str().into(),
    });

    let models = view
        .models
        .iter()
        .map(|row| ModelRowData {
            key: row.key.as_str().into(),
            name: row.name.as_str().into(),
            provider: row.provider.as_str().into(),
            accessible_title: row.accessible_title.as_str().into(),
            total_compact: row.total_compact.as_str().into(),
            total_full: row.total_full.as_str().into(),
            cost: row.cost.as_str().into(),
            share_label: row.share_label.as_str().into(),
            share_fraction: row.share_fraction,
        })
        .collect::<Vec<_>>();
    window.set_model_rows(ModelRc::new(VecModel::from(models)));

    let sessions = view
        .sessions
        .iter()
        .map(|row| SessionRowData {
            session_id: row.session_id.as_str().into(),
            name: row.name.as_str().into(),
            tool: row.tool.as_str().into(),
            tokens_compact: row.tokens_compact.as_str().into(),
            tokens_full: row.tokens_full.as_str().into(),
            status: row.status.as_str().into(),
            status_kind: row.status_kind,
            speed: row.speed.as_str().into(),
            responses: row.responses.as_str().into(),
        })
        .collect::<Vec<_>>();
    window.set_sessions_title(view.sessions_title.as_str().into());
    window.set_sessions_empty_text(view.sessions_empty_text.as_str().into());
    window.set_session_rows(ModelRc::new(VecModel::from(sessions)));

    let sources = view
        .sources
        .iter()
        .map(|row| SourceRowData {
            tool: row.tool.as_str().into(),
            status: row.status.as_str().into(),
            status_kind: row.status_kind,
            last_scan: row.last_scan.as_str().into(),
            source_count: row.source_count.as_str().into(),
        })
        .collect::<Vec<_>>();
    window.set_sources_empty_text(view.sources_empty_text.as_str().into());
    window.set_source_rows(ModelRc::new(VecModel::from(sources)));

    let trend_points = view
        .trend
        .points
        .iter()
        .map(|point| TrendPointData {
            date: point.date.as_str().into(),
            weekday: point.weekday.as_str().into(),
            total_full: point.total_full.as_str().into(),
            total_compact: point.total_compact.as_str().into(),
            cache_rate: point.cache_rate.as_str().into(),
            cost: point.cost.as_str().into(),
            input_full: point.input_full.as_str().into(),
            output_full: point.output_full.as_str().into(),
            cache_read_full: point.cache_read_full.as_str().into(),
            cache_write_full: point.cache_write_full.as_str().into(),
            unclassified_full: point.unclassified_full.as_str().into(),
            bar_fraction: point.bar_fraction,
        })
        .collect::<Vec<_>>();
    window.set_trend(TrendData {
        points: ModelRc::new(VecModel::from(trend_points)),
        summary: view.trend.summary.as_str().into(),
        has_data: view.trend.has_data,
    });

    window.set_loading(false);
    window.set_refreshing(false);
    window.set_has_data(true);
    window.set_error_visible(false);
    window.set_error_text(SharedString::default());
}

fn rgb(hex: u32) -> slint::Color {
    slint::Color::from_rgb_u8(
        ((hex >> 16) & 0xff) as u8,
        ((hex >> 8) & 0xff) as u8,
        (hex & 0xff) as u8,
    )
}

fn apply_theme(window: &AppWindow, settings: &UiSettings) {
    let theme = window.global::<Theme>();
    theme.set_dark(settings.dark);
    theme.set_visual(settings.visual);
    theme.set_scale(settings.font_scale);
    theme.set_font_family("Microsoft YaHei UI".into());
    theme.set_mono_family("Cascadia Code".into());

    let palette = if settings.dark {
        [
            0x0c0d15, 0x11131f, 0x161925, 0x1b1f2f, 0x22273a, 0x2a2f44, 0x3a405d, 0xf3f4fa,
            0x9ca1bd, 0x707692, 0x8378ff, 0x6c5ce7, 0x28234f, 0xffffff, 0x38c992, 0x173d35,
            0xf0aa45, 0x47351f, 0xf16f80, 0x48242d, 0x24293b, 0x30364e, 0x252a3e,
        ]
    } else {
        [
            0xf5f6fb, 0xffffff, 0xffffff, 0xf8f8fd, 0xf0f0f8, 0xdfe0ec, 0xc5c7da, 0x17182a,
            0x62667e, 0x898da4, 0x6558e8, 0x5648d4, 0xebe8ff, 0xffffff, 0x15875c, 0xdff6eb,
            0xb56b12, 0xfff0d7, 0xc83e57, 0xfde8ec, 0xe7e8f1, 0xf0f1f7, 0xe6e7f0,
        ]
    };
    theme.set_background(rgb(palette[0]));
    theme.set_sidebar(rgb(palette[1]));
    theme.set_surface(rgb(palette[2]));
    theme.set_surface_raised(rgb(palette[3]));
    theme.set_surface_hover(rgb(palette[4]));
    theme.set_border(rgb(palette[5]));
    theme.set_border_strong(rgb(palette[6]));
    theme.set_text(rgb(palette[7]));
    theme.set_text_muted(rgb(palette[8]));
    theme.set_text_faint(rgb(palette[9]));
    theme.set_accent(rgb(palette[10]));
    theme.set_accent_strong(rgb(palette[11]));
    theme.set_accent_soft(rgb(palette[12]));
    theme.set_accent_text(rgb(palette[13]));
    theme.set_success(rgb(palette[14]));
    theme.set_success_soft(rgb(palette[15]));
    theme.set_warning(rgb(palette[16]));
    theme.set_warning_soft(rgb(palette[17]));
    theme.set_danger(rgb(palette[18]));
    theme.set_danger_soft(rgb(palette[19]));
    theme.set_skeleton(rgb(palette[20]));
    theme.set_skeleton_shine(rgb(palette[21]));
    theme.set_grid(rgb(palette[22]));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_supported_device_scope_ids() {
        assert_eq!(parse_scope_id("all").unwrap(), DeviceScope::All);
        assert_eq!(parse_scope_id("local").unwrap(), DeviceScope::Local);
        assert_eq!(
            parse_scope_id("device:device-a").unwrap(),
            DeviceScope::Remote("device-a".into())
        );
        assert!(parse_scope_id("device:").is_err());
        assert!(parse_scope_id("other").is_err());
    }

    #[test]
    fn currency_switch_keeps_integer_conversion_rate() {
        let mut settings = UiSettings::default();
        assert_eq!(settings.display_currency(), DisplayCurrency::USD);
        settings.currency_cny = true;
        let currency = settings.display_currency();
        assert_eq!(currency.code, CurrencyCode::Cny);
        assert_eq!(
            currency.rate_millionths,
            DisplayCurrency::DEFAULT_CNY_RATE_MILLIONTHS
        );
    }
}
