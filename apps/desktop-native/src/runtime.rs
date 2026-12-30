use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{Duration as ChronoDuration, Local};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};

use crate::controller::{Controller, ControllerEvent, OverviewData};
use crate::data::{
    parse_strict_iso_date, DataMode, DemoSource, OverviewSource, RangeSelection, ReadOnlySource,
};
use crate::format::{CurrencyCode, DisplayCurrency};
use crate::preferences::{self, Preferences};
use crate::projection::DeviceScope;
use crate::trend::{
    aggregate_curve_points, build_axis_tick_indices, build_monotone_cubic_path,
    close_curve_area_path, curve_plot, ensure_heatmap_column_visible, format_tokens_as_millions,
    heatmap_cell_center, heatmap_cell_from_point, heatmap_keyboard_target, heatmap_palette_hex,
    next_chart_index, normalize_heatmap_config, parse_hex_color, parse_millions_to_tokens,
    position_chart_tooltip, position_heatmap_tooltip, resolve_curve_index_at,
    toggle_tooltip_field as toggle_tooltip_field_value, tooltip_rows, HeatmapColorScheme,
    HeatmapConfig, HeatmapRangeMode, HeatmapThresholdMode, TooltipAnchor, TooltipField,
};
use crate::view_model::{
    build_overview_view_parts_with_charts, ChartBuildContext, OverviewViewModel, TrendPointView,
};
use crate::{
    AppWindow, CurveTickData, DeviceOptionData, HeatmapCellData, HeatmapData, HeatmapMonthData,
    MetricsData, ModelRowData, SessionRowData, SourceRowData, Theme, TooltipFieldOptionData,
    TooltipRowData, TrendData, TrendPointData,
};

const POLL_INTERVAL: Duration = Duration::from_millis(35);
const PROBE_DEBOUNCE: Duration = Duration::from_secs(15);
const PROBE_ERROR_COOLDOWN: Duration = Duration::from_secs(300);
const TOOLTIP_WIDTH: f32 = 196.0;
const TOOLTIP_BASE_HEIGHT: f32 = 34.0;
const TOOLTIP_ROW_HEIGHT: f32 = 20.0;
const HEATMAP_STAGE_HEIGHT: f32 = 136.0;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChartHover {
    Curve(usize),
    Heatmap(usize),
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
    preferences: Preferences,
    preferences_path: Option<PathBuf>,
    trend_view_mode: String,
    layout_editing: bool,
    curve_layout: (f32, f32),
    hover: Option<ChartHover>,
    heatmap_focus: Option<usize>,
    heatmap_viewport: (f32, f32),
    return_selection: Option<RangeSelection>,
}

pub fn run(mode: DataMode) -> Result<(), String> {
    let (source, mode_label): (Arc<dyn OverviewSource>, String) = match mode {
        DataMode::Demo => (Arc::new(DemoSource::new()), "离线样例".to_owned()),
        DataMode::ReadOnly(path) => (Arc::new(ReadOnlySource::new(path)), "只读数据".to_owned()),
    };
    let controller = Controller::new(Arc::clone(&source));
    let window = AppWindow::new().map_err(|error| error.to_string())?;
    let preferences_path = preferences::default_path().ok();
    let load_outcome = preferences_path
        .as_deref()
        .map(preferences::load_from_path)
        .unwrap_or_else(|| preferences::LoadOutcome {
            preferences: Preferences::default(),
            warning: Some("无法确定原生偏好目录，本次使用默认设置".to_owned()),
            preserved_copy: None,
        });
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
        preferences: load_outcome.preferences,
        preferences_path,
        trend_view_mode: "curve".to_owned(),
        layout_editing: false,
        curve_layout: (800.0, 190.0),
        hover: None,
        heatmap_focus: None,
        heatmap_viewport: (0.0, 600.0),
        return_selection: None,
    }));

    apply_theme(&window, &state.borrow().settings);
    state.borrow().populate_chart_settings(&window);
    let generation = state.borrow().controller.request(initial_selection, false);
    state.borrow_mut().current_generation = generation;

    install_callbacks(&window, &state);
    if let Some(warning) = load_outcome.warning {
        window.set_toast_text(warning.into());
        window.set_toast_kind(1);
        window.set_toast_visible(true);
    }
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
                state.refresh_trend_presentation(&window);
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
                state.refresh_trend_presentation(&window);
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
                state.refresh_trend_presentation(&window);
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
                state.borrow_mut().toggle_layout_editing(&window);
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

    window.on_return_range_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move || {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().return_to_previous_range(&window);
            }
        }
    });

    window.on_trend_view_mode_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |mode| {
            if let Some(window) = weak_window.upgrade() {
                state
                    .borrow_mut()
                    .set_trend_view_mode(&window, mode.as_str());
            }
        }
    });

    window.on_tooltip_field_toggled({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |id, enabled| {
            if let Some(window) = weak_window.upgrade() {
                state
                    .borrow_mut()
                    .toggle_tooltip_field(&window, id.as_str(), enabled);
            }
        }
    });

    window.on_heatmap_setting_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |key, value| {
            if let Some(window) = weak_window.upgrade() {
                state
                    .borrow_mut()
                    .update_heatmap_setting(&window, key.as_str(), value.as_str());
            }
        }
    });

    window.on_curve_layout_changed({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |width, height| {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().set_curve_layout(&window, width, height);
            }
        }
    });

    window.on_curve_pointer_moved({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |x, y, width, height| {
            if let Some(window) = weak_window.upgrade() {
                state
                    .borrow_mut()
                    .move_curve_pointer(&window, x, y, width, height);
            }
        }
    });

    window.on_curve_pointer_clicked({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |x, y, width, height| {
            if let Some(window) = weak_window.upgrade() {
                state
                    .borrow_mut()
                    .click_curve_pointer(&window, x, y, width, height);
            }
        }
    });

    window.on_heatmap_pointer_moved({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |x, y, viewport_x, viewport_width| {
            if let Some(window) = weak_window.upgrade() {
                state
                    .borrow_mut()
                    .move_heatmap_pointer(&window, x, y, viewport_x, viewport_width);
            }
        }
    });

    window.on_heatmap_pointer_clicked({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |x, y, viewport_x, viewport_width| {
            if let Some(window) = weak_window.upgrade() {
                state
                    .borrow_mut()
                    .click_heatmap_pointer(&window, x, y, viewport_x, viewport_width);
            }
        }
    });

    window.on_heatmap_viewport_changed({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |viewport_x| {
            if let Some(window) = weak_window.upgrade() {
                state
                    .borrow_mut()
                    .heatmap_viewport_changed(&window, viewport_x);
            }
        }
    });

    window.on_heatmap_focus_gained({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |viewport_width| {
            if let Some(window) = weak_window.upgrade() {
                state
                    .borrow_mut()
                    .heatmap_focus_gained(&window, viewport_width);
            }
        }
    });

    window.on_heatmap_key_pressed({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |key, viewport_width| {
            if let Some(window) = weak_window.upgrade() {
                state
                    .borrow_mut()
                    .heatmap_key_pressed(&window, key.as_str(), viewport_width);
            }
        }
    });

    window.on_curve_focus_gained({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move || {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().curve_focus_gained(&window);
            }
        }
    });

    window.on_curve_key_pressed({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |key| {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().curve_key_pressed(&window, key.as_str());
            }
        }
    });

    window.on_chart_pointer_left({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move || {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().clear_chart_hover(&window);
            }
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
        self.clear_return_range(window);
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
        self.clear_return_range(window);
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
        self.clear_chart_hover(window);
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
        self.clear_chart_hover(window);
        self.current_generation = self.controller.request(self.selection.clone(), true);
    }

    fn retry(&mut self, window: &AppWindow) {
        window.set_loading(true);
        window.set_has_data(false);
        window.set_error_visible(false);
        window.set_refreshing(false);
        self.clear_chart_hover(window);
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
        self.clear_chart_hover(window);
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
        self.clear_chart_hover(window);
        self.heatmap_focus = None;
        let Some(current) = self.current.as_ref() else {
            return Ok(());
        };
        let now_ms = Local::now().timestamp_millis();
        let today = Local::now().date_naive();
        let charts = ChartBuildContext {
            snapshot: current.data.snapshot.as_ref(),
            heatmap_snapshot: current.data.heatmap_snapshot.as_ref(),
            today,
            heatmap_config: &self.preferences.heatmap,
        };
        let view = build_overview_view_parts_with_charts(
            &charts,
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
        self.populate_trend(window);
        Ok(())
    }

    fn clear_return_range(&mut self, window: &AppWindow) {
        self.return_selection = None;
        window.set_return_range_visible(false);
    }

    fn toggle_layout_editing(&mut self, window: &AppWindow) {
        self.layout_editing = !self.layout_editing;
        window.set_layout_editing(self.layout_editing);
        self.clear_chart_hover(window);
    }

    fn refresh_trend_presentation(&mut self, window: &AppWindow) {
        if self.view.is_some() {
            self.populate_trend(window);
        }
    }

    fn populate_chart_settings(&self, window: &AppWindow) {
        let config = &self.preferences.heatmap;
        window.set_trend_view_mode(self.trend_view_mode.as_str().into());
        window.set_heatmap_range(config.range.id().into());
        window.set_heatmap_custom_days(config.custom_days.to_string().into());
        window.set_heatmap_threshold_mode(
            match config.threshold_mode {
                HeatmapThresholdMode::Auto => "auto",
                HeatmapThresholdMode::Custom => "custom",
            }
            .into(),
        );
        let threshold_minus_one =
            |index: usize| format_tokens_as_millions(config.custom_thresholds_tokens[index]);
        window.set_heatmap_threshold_2(threshold_minus_one(0).into());
        window.set_heatmap_threshold_3(threshold_minus_one(1).into());
        window.set_heatmap_threshold_4(threshold_minus_one(2).into());
        window.set_heatmap_color_scheme(config.color_scheme.id().into());
        window.set_heatmap_custom_color(config.custom_color.as_str().into());

        let enabled_count = self.preferences.tooltip_fields.len();
        let options = TooltipField::ALL
            .into_iter()
            .map(|field| {
                let enabled = self.preferences.tooltip_fields.contains(&field);
                TooltipFieldOptionData {
                    id: field.id().into(),
                    label: field.label().into(),
                    enabled,
                    disabled: enabled && enabled_count <= 1,
                }
            })
            .collect::<Vec<_>>();
        window.set_tooltip_field_options(ModelRc::new(VecModel::from(options)));
    }

    fn populate_trend(&self, window: &AppWindow) {
        let Some(view) = self.view.as_ref() else {
            return;
        };
        let curve = &view.trend.curve;
        let (stage_width, stage_height) = self.curve_layout;
        let plot = curve_plot(f64::from(stage_width), f64::from(stage_height));
        let daily = curve
            .points
            .iter()
            .map(TrendPointView::as_daily_usage)
            .collect::<Vec<_>>();
        let rendered_points = aggregate_curve_points(&daily, curve.axis_max, plot);
        let curve_path = build_monotone_cubic_path(&rendered_points);
        let curve_fill_path = close_curve_area_path(&curve_path, &rendered_points, plot.bottom);

        let tick_indices = build_axis_tick_indices(curve.points.len(), plot.width);
        let ticks = tick_indices
            .into_iter()
            .map(|index| {
                let x_fraction = if curve.points.len() <= 1 {
                    0.5
                } else {
                    index as f32 / (curve.points.len() - 1) as f32
                };
                CurveTickData {
                    date: curve.points[index].date.as_str().into(),
                    x_fraction,
                    align: if curve.points.len() <= 1 {
                        1
                    } else if index == 0 {
                        0
                    } else if index + 1 == curve.points.len() {
                        2
                    } else {
                        1
                    },
                }
            })
            .collect::<Vec<_>>();

        let curve_points = curve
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
                x_fraction: point.x_fraction,
                y_fraction: point.y_fraction,
            })
            .collect::<Vec<_>>();

        let show_dots = curve.points.len() <= 12;
        let peak_index = curve
            .points
            .iter()
            .enumerate()
            .max_by_key(|(_, point)| point.total_tokens)
            .map(|(index, point)| (index, point.total_tokens))
            .filter(|(_, tokens)| *tokens > 0)
            .map(|(index, _)| index);
        let peak_visible = curve.peak.is_some() && plot.width >= 180.0;
        let show_peak_dot = !show_dots && peak_index.is_some() && curve.points.len() > 1;
        let (peak_x, peak_y) = curve
            .peak
            .as_ref()
            .map_or((0.5, 0.5), |peak| (peak.x_fraction, peak.y_fraction));

        let heatmap = &view.trend.heatmap;
        let heatmap_cells = heatmap
            .cells
            .iter()
            .map(|cell| HeatmapCellData {
                col_index: cell.col_index as i32,
                row_index: cell.row_index as i32,
                date: cell.date.as_str().into(),
                state_kind: cell.state_kind,
                level: cell.level,
                is_today: cell.is_today,
                actionable: cell.actionable,
            })
            .collect::<Vec<_>>();
        let heatmap_months = heatmap
            .months
            .iter()
            .map(|month| HeatmapMonthData {
                col_index: month.col_index as i32,
                label: month.label.as_str().into(),
                align_end: month.align_end,
            })
            .collect::<Vec<_>>();

        let background = if self.settings.dark {
            0x24293b
        } else {
            0xe7e8f1
        };
        let palette = heatmap_palette_hex(&self.preferences.heatmap, background);
        window.set_trend(TrendData {
            curve_points: ModelRc::new(VecModel::from(curve_points)),
            curve_ticks: ModelRc::new(VecModel::from(ticks)),
            curve_path: curve_path.into(),
            curve_fill_path: curve_fill_path.into(),
            curve_summary: curve.summary.as_str().into(),
            curve_has_points: curve.has_points,
            curve_has_data: curve.has_data,
            axis_top_label: curve.axis_top_label.as_str().into(),
            axis_mid_label: curve.axis_mid_label.as_str().into(),
            date_range_label: curve.date_range_label.as_str().into(),
            input_legend: curve.input_legend.as_str().into(),
            output_legend: curve.output_legend.as_str().into(),
            cache_legend: curve.cache_legend.as_str().into(),
            peak_visible,
            peak_label: curve
                .peak
                .as_ref()
                .map_or("", |peak| peak.label.as_str())
                .into(),
            peak_x,
            peak_y,
            show_dots,
            show_peak_dot,
            heatmap: HeatmapData {
                week_count: heatmap.week_count as i32,
                content_width: heatmap.content_width,
                content_height: heatmap.content_height,
                cells: ModelRc::new(VecModel::from(heatmap_cells)),
                months: ModelRc::new(VecModel::from(heatmap_months)),
                summary: heatmap.summary.as_str().into(),
                active_label: heatmap.active_label.as_str().into(),
                peak_label: heatmap.peak_label.as_str().into(),
                threshold_2_label: heatmap.threshold_labels[0].as_str().into(),
                threshold_3_label: heatmap.threshold_labels[1].as_str().into(),
                threshold_4_label: heatmap.threshold_labels[2].as_str().into(),
            },
            heatmap_level_0: rgb(palette[0]),
            heatmap_level_1: rgb(palette[1]),
            heatmap_level_2: rgb(palette[2]),
            heatmap_level_3: rgb(palette[3]),
            heatmap_level_4: rgb(palette[4]),
        });
    }

    fn clear_chart_hover(&mut self, window: &AppWindow) {
        self.hover = None;
        window.set_chart_tooltip_visible(false);
        window.set_hover_curve(false);
        window.set_heatmap_focus_visible(false);
    }

    fn set_curve_layout(&mut self, window: &AppWindow, width: f32, height: f32) {
        if !width.is_finite() || !height.is_finite() || width <= 1.0 || height <= 1.0 {
            return;
        }
        let next = (width.min(10_000.0), height.min(500.0));
        if (self.curve_layout.0 - next.0).abs() < 0.5 && (self.curve_layout.1 - next.1).abs() < 0.5
        {
            return;
        }
        self.curve_layout = next;
        self.clear_chart_hover(window);
        if self.trend_view_mode == "curve" {
            self.populate_trend(window);
        }
    }

    fn set_trend_view_mode(&mut self, window: &AppWindow, mode: &str) {
        if mode != "curve" && mode != "heatmap" {
            self.show_toast(window, "不支持的图表显示模式", 2);
            return;
        }
        if self.trend_view_mode == mode {
            return;
        }
        self.trend_view_mode = mode.to_owned();
        window.set_trend_view_mode(mode.into());
        window.set_heatmap_scroll_x(0.0);
        self.clear_chart_hover(window);
        if mode == "curve" {
            self.populate_trend(window);
        }
    }

    fn toggle_tooltip_field(&mut self, window: &AppWindow, id: &str, enabled: bool) {
        let Some(field) = TooltipField::from_id(id) else {
            self.show_toast(window, "未知的悬浮数据字段", 2);
            return;
        };
        match toggle_tooltip_field_value(&self.preferences.tooltip_fields, field, enabled) {
            Ok(fields) => {
                self.preferences.tooltip_fields = fields;
                self.preferences = self.preferences.clone().normalized();
                self.persist_preferences(window);
                self.populate_chart_settings(window);
                if self.hover.is_some() {
                    self.refresh_hover_tooltip(window);
                }
            }
            Err(message) => self.show_toast(window, &message, 2),
        }
    }

    fn update_heatmap_setting(&mut self, window: &AppWindow, key: &str, value: &str) {
        let mut next = self.preferences.heatmap.clone();
        let result = match key {
            "range" => HeatmapRangeMode::from_id(value)
                .map(|range| next.range = range)
                .ok_or_else(|| "不支持的热力图范围".to_owned()),
            "custom-days" => value
                .trim()
                .parse::<i64>()
                .map_err(|_| "自定义天数必须是 7 到 730 的整数".to_owned())
                .and_then(|days| {
                    if (7..=730).contains(&days) {
                        next.range = HeatmapRangeMode::Custom;
                        next.custom_days = days;
                        Ok(())
                    } else {
                        Err("自定义天数必须在 7 到 730 之间".to_owned())
                    }
                }),
            "threshold-mode" => match value {
                "auto" => {
                    next.threshold_mode = HeatmapThresholdMode::Auto;
                    Ok(())
                }
                "custom" => {
                    next.threshold_mode = HeatmapThresholdMode::Custom;
                    Ok(())
                }
                _ => Err("不支持的阈值模式".to_owned()),
            },
            "threshold-2" | "threshold-3" | "threshold-4" => {
                let index = match key {
                    "threshold-2" => 0,
                    "threshold-3" => 1,
                    _ => 2,
                };
                parse_millions_to_tokens(value).map(|tokens| {
                    next.threshold_mode = HeatmapThresholdMode::Custom;
                    next.custom_thresholds_tokens[index] = tokens;
                })
            }
            "color-scheme" => HeatmapColorScheme::from_id(value)
                .map(|scheme| next.color_scheme = scheme)
                .ok_or_else(|| "不支持的热力图配色".to_owned()),
            "custom-color" => parse_hex_color(value)
                .map(|_| {
                    next.color_scheme = HeatmapColorScheme::Custom;
                    next.custom_color = value.trim().to_owned();
                })
                .ok_or_else(|| "自定义颜色必须为 #RRGGBB".to_owned()),
            "reset" => {
                next = HeatmapConfig::default();
                Ok(())
            }
            _ => Err("未知的热力图设置".to_owned()),
        };
        if let Err(message) = result {
            self.populate_chart_settings(window);
            self.show_toast(window, &message, 2);
            return;
        }
        next = normalize_heatmap_config(next);
        self.preferences.heatmap = next;
        self.persist_preferences(window);
        self.populate_chart_settings(window);
        self.clear_chart_hover(window);
        if let Err(message) = self.rebuild_view(window) {
            self.show_toast(window, &message, 2);
        }
    }

    fn persist_preferences(&self, window: &AppWindow) {
        let Some(path) = self.preferences_path.as_deref() else {
            self.show_toast(window, "无法确定原生偏好目录，设置仅在本次运行有效", 1);
            return;
        };
        if let Err(message) = preferences::save_to_path(path, &self.preferences) {
            self.show_toast(window, &format!("偏好保存失败：{message}"), 2);
        }
    }

    fn move_curve_pointer(&mut self, window: &AppWindow, x: f32, _y: f32, width: f32, height: f32) {
        if self.trend_view_mode != "curve" {
            return;
        }
        self.set_curve_layout(window, width, height);
        let Some(view) = self.view.as_ref() else {
            return;
        };
        let point_count = view.trend.curve.points.len();
        match resolve_curve_index_at(
            f64::from(x),
            f64::from(width),
            f64::from(height),
            point_count,
        ) {
            Some(index) => self.set_curve_hover(window, index),
            None => self.clear_chart_hover(window),
        }
    }

    fn set_curve_hover(&mut self, window: &AppWindow, index: usize) {
        let Some(point) = self
            .view
            .as_ref()
            .and_then(|view| view.trend.curve.points.get(index))
            .cloned()
        else {
            self.clear_chart_hover(window);
            return;
        };
        let rows = tooltip_rows(
            &point.as_daily_usage(),
            &self.preferences.tooltip_fields,
            self.settings.display_currency(),
        );
        let tooltip_height = TOOLTIP_BASE_HEIGHT + rows.len() as f32 * TOOLTIP_ROW_HEIGHT;
        let plot = curve_plot(
            f64::from(self.curve_layout.0),
            f64::from(self.curve_layout.1),
        );
        let anchor_x = plot.left + f64::from(point.x_fraction) * plot.width;
        let anchor_y = plot.top + f64::from(point.y_fraction) * plot.height;
        let position = position_chart_tooltip(
            anchor_x,
            anchor_y,
            f64::from(self.curve_layout.0),
            f64::from(self.curve_layout.1),
            f64::from(TOOLTIP_WIDTH),
            f64::from(tooltip_height),
        );
        self.hover = Some(ChartHover::Curve(index));
        window.set_hover_curve(true);
        window.set_hover_curve_x(point.x_fraction);
        window.set_hover_curve_y(point.y_fraction);
        window.set_chart_tooltip_date(point.date.as_str().into());
        window.set_chart_tooltip_weekday(point.weekday.as_str().into());
        window.set_chart_tooltip_rows(ModelRc::new(VecModel::from(tooltip_model(rows))));
        window.set_chart_tooltip_left(position.left as f32);
        window.set_chart_tooltip_top(position.top as f32);
        window.set_chart_tooltip_visible(true);
    }

    fn move_heatmap_pointer(
        &mut self,
        window: &AppWindow,
        x: f32,
        y: f32,
        viewport_x: f32,
        viewport_width: f32,
    ) {
        if self.trend_view_mode != "heatmap" {
            return;
        }
        let Some(week_count) = self.view.as_ref().map(|view| view.trend.heatmap.week_count) else {
            return;
        };
        let Some((col, row)) = heatmap_cell_from_point(f64::from(x), f64::from(y), week_count)
        else {
            self.clear_chart_hover(window);
            return;
        };
        let index = col * 7 + row;
        let valid = self
            .view
            .as_ref()
            .and_then(|view| view.trend.heatmap.cells.get(index))
            .is_some_and(|cell| cell.state_kind != 0);
        if !valid {
            self.clear_chart_hover(window);
            return;
        }
        self.heatmap_focus = Some(index);
        self.heatmap_viewport = (viewport_x, viewport_width);
        self.set_heatmap_hover(window, index);
    }

    fn set_heatmap_hover(&mut self, window: &AppWindow, index: usize) {
        let Some(cell) = self
            .view
            .as_ref()
            .and_then(|view| view.trend.heatmap.cells.get(index))
            .cloned()
        else {
            self.clear_chart_hover(window);
            return;
        };
        let rows = tooltip_rows(
            &cell.as_daily_usage(),
            &self.preferences.tooltip_fields,
            self.settings.display_currency(),
        );
        let tooltip_height = TOOLTIP_BASE_HEIGHT + rows.len() as f32 * TOOLTIP_ROW_HEIGHT;
        let (center_x, center_y) = heatmap_cell_center(cell.col_index, cell.row_index);
        let (viewport_x, viewport_width) = self.heatmap_viewport;
        let position = position_heatmap_tooltip(
            TooltipAnchor {
                x: center_x + f64::from(viewport_x),
                y: center_y,
                half_width: 5.5,
                half_height: 5.5,
            },
            f64::from(viewport_width.max(1.0)),
            f64::from(HEATMAP_STAGE_HEIGHT),
            f64::from(TOOLTIP_WIDTH),
            f64::from(tooltip_height),
        );
        self.hover = Some(ChartHover::Heatmap(index));
        window.set_hover_curve(false);
        window.set_heatmap_focus_visible(true);
        window.set_heatmap_focus_col(cell.col_index as i32);
        window.set_heatmap_focus_row(cell.row_index as i32);
        window.set_chart_tooltip_date(cell.date.as_str().into());
        window.set_chart_tooltip_weekday(cell.weekday.as_str().into());
        window.set_chart_tooltip_rows(ModelRc::new(VecModel::from(tooltip_model(rows))));
        window.set_chart_tooltip_left(position.left as f32);
        window.set_chart_tooltip_top(position.top as f32);
        window.set_chart_tooltip_visible(true);
    }

    fn refresh_hover_tooltip(&mut self, window: &AppWindow) {
        match self.hover {
            Some(ChartHover::Curve(index)) => self.set_curve_hover(window, index),
            Some(ChartHover::Heatmap(index)) => self.set_heatmap_hover(window, index),
            None => {}
        }
    }

    fn click_curve_pointer(
        &mut self,
        window: &AppWindow,
        x: f32,
        _y: f32,
        width: f32,
        height: f32,
    ) {
        let point = self.view.as_ref().and_then(|view| {
            resolve_curve_index_at(
                f64::from(x),
                f64::from(width),
                f64::from(height),
                view.trend.curve.points.len(),
            )
            .and_then(|index| view.trend.curve.points.get(index))
            .filter(|point| point.is_actionable())
            .cloned()
        });
        if let Some(point) = point {
            self.filter_to_date(window, &point.date);
        }
    }

    fn click_heatmap_pointer(
        &mut self,
        window: &AppWindow,
        x: f32,
        y: f32,
        _viewport_x: f32,
        _viewport_width: f32,
    ) {
        let cell = self.view.as_ref().and_then(|view| {
            let (col, row) =
                heatmap_cell_from_point(f64::from(x), f64::from(y), view.trend.heatmap.week_count)?;
            let index = col.checked_mul(7)?.checked_add(row)?;
            view.trend.heatmap.cells.get(index).cloned()
        });
        if let Some(cell) = cell {
            if cell.actionable {
                self.filter_to_date(window, &cell.date);
            }
        }
    }

    fn filter_to_date(&mut self, window: &AppWindow, date: &str) {
        let Ok(parsed) = parse_strict_iso_date(date) else {
            self.show_toast(window, "无法筛选到无效日期", 2);
            return;
        };
        let selection = match RangeSelection::custom(parsed, parsed) {
            Ok(selection) => selection,
            Err(message) => {
                self.show_toast(window, &message, 2);
                return;
            }
        };
        if self.selection == selection && self.return_selection.is_some() {
            return;
        }
        if self.return_selection.is_none() {
            self.return_selection = Some(self.selection.clone());
        }
        window.set_return_range_visible(true);
        self.clear_chart_hover(window);
        self.start_request(window, selection, false);
    }

    fn return_to_previous_range(&mut self, window: &AppWindow) {
        let Some(previous) = self.return_selection.take() else {
            return;
        };
        window.set_return_range_visible(false);
        self.clear_chart_hover(window);
        self.start_request(window, previous, false);
    }

    fn curve_focus_gained(&mut self, window: &AppWindow) {
        if matches!(self.hover, Some(ChartHover::Curve(_))) {
            return;
        }
        let Some(last) = self
            .view
            .as_ref()
            .map(|view| view.trend.curve.points.len())
            .filter(|length| *length > 0)
            .map(|length| length - 1)
        else {
            return;
        };
        self.set_curve_hover(window, last);
    }

    fn curve_key_pressed(&mut self, window: &AppWindow, key: &str) {
        let Some(length) = self.view.as_ref().map(|view| view.trend.curve.points.len()) else {
            return;
        };
        if length == 0 {
            return;
        }
        if key == "enter" {
            let Some(ChartHover::Curve(index)) = self.hover else {
                return;
            };
            let point = self
                .view
                .as_ref()
                .and_then(|view| view.trend.curve.points.get(index))
                .filter(|point| point.is_actionable())
                .cloned();
            if let Some(point) = point {
                self.filter_to_date(window, &point.date);
            }
            return;
        }
        let current = match self.hover {
            Some(ChartHover::Curve(index)) => Some(index),
            _ => None,
        };
        if let Some(index) = next_chart_index(current, key, length) {
            self.set_curve_hover(window, index);
        }
    }

    fn heatmap_focus_gained(&mut self, window: &AppWindow, viewport_width: f32) {
        if matches!(self.hover, Some(ChartHover::Heatmap(_))) {
            return;
        }
        let Some(index) = self
            .heatmap_focus
            .filter(|index| self.heatmap_cell_is_valid(*index))
            .or_else(|| self.last_heatmap_cell())
        else {
            return;
        };
        self.select_heatmap_cell(window, index, viewport_width);
    }

    fn heatmap_key_pressed(&mut self, window: &AppWindow, key: &str, viewport_width: f32) {
        if key == "enter" {
            let Some(index) = self.heatmap_focus else {
                return;
            };
            let cell = self
                .view
                .as_ref()
                .and_then(|view| view.trend.heatmap.cells.get(index))
                .filter(|cell| cell.actionable)
                .cloned();
            if let Some(cell) = cell {
                self.filter_to_date(window, &cell.date);
            }
            return;
        }
        let current = self
            .heatmap_focus
            .filter(|index| self.heatmap_cell_is_valid(*index))
            .or_else(|| self.last_heatmap_cell());
        let Some(next) = self.heatmap_neighbor(current, key) else {
            return;
        };
        self.select_heatmap_cell(window, next, viewport_width);
    }

    fn select_heatmap_cell(&mut self, window: &AppWindow, index: usize, viewport_width: f32) {
        let Some((col, content_width)) = self.view.as_ref().and_then(|view| {
            view.trend
                .heatmap
                .cells
                .get(index)
                .map(|cell| (cell.col_index, view.trend.heatmap.content_width))
        }) else {
            return;
        };
        self.heatmap_focus = Some(index);
        let viewport_width = viewport_width.max(1.0);
        let cell_x = 24.0 + col as f32 * 14.0 + 5.5;
        let scroll_x = ensure_heatmap_column_visible(
            f64::from(content_width),
            f64::from(viewport_width),
            f64::from(window.get_heatmap_scroll_x()),
            f64::from(cell_x),
        ) as f32;
        window.set_heatmap_scroll_x(scroll_x);
        self.heatmap_viewport = (scroll_x, viewport_width);
        self.set_heatmap_hover(window, index);
    }

    fn heatmap_viewport_changed(&mut self, window: &AppWindow, viewport_x: f32) {
        if !viewport_x.is_finite() {
            return;
        }
        self.heatmap_viewport.0 = viewport_x;
        if let Some(ChartHover::Heatmap(index)) = self.hover {
            self.set_heatmap_hover(window, index);
        }
    }

    fn heatmap_cell_is_valid(&self, index: usize) -> bool {
        self.view
            .as_ref()
            .and_then(|view| view.trend.heatmap.cells.get(index))
            .is_some_and(|cell| cell.state_kind != 0)
    }

    fn last_heatmap_cell(&self) -> Option<usize> {
        self.view.as_ref().and_then(|view| {
            view.trend
                .heatmap
                .cells
                .iter()
                .rposition(|cell| cell.state_kind != 0)
        })
    }

    fn heatmap_neighbor(&self, current: Option<usize>, key: &str) -> Option<usize> {
        let cells = &self.view.as_ref()?.trend.heatmap.cells;
        heatmap_keyboard_target(
            current,
            cells.len(),
            |index| cells.get(index).is_some_and(|cell| cell.state_kind != 0),
            key,
        )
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

    window.set_loading(false);
    window.set_refreshing(false);
    window.set_has_data(true);
    window.set_error_visible(false);
    window.set_error_text(SharedString::default());
}

fn tooltip_model(rows: Vec<crate::trend::TooltipRow>) -> Vec<TooltipRowData> {
    rows.into_iter()
        .map(|row| TooltipRowData {
            label: row.label.into(),
            value: row.value.into(),
            total: row.field == TooltipField::Total,
        })
        .collect()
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
