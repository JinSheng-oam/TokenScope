use std::cell::RefCell;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

mod accounts;
mod analysis;
mod calendar;
#[cfg(windows)]
mod desktop;
mod history;
mod instructions;
mod jobs;
mod live;
mod mcp;
mod navigation;
mod prices;
mod quota;
#[cfg(test)]
mod render_tests;
mod settings;
mod sharing;
mod skills;
mod sync;
mod widgets_ui;

use chrono::{Duration as ChronoDuration, Local};
use slint::winit_030::{winit, EventResult, WinitWindowAccessor};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
#[cfg(not(windows))]
use slint::{Timer, TimerMode};

use crate::controller::{Controller, ControllerEvent, OverviewData};
use crate::data::{parse_strict_iso_date, DataMode, RangePreset, RangeSelection};
use crate::format::{CurrencyCode, DisplayCurrency};
use crate::layout::{
    arrange_cards, reset_resize_pair, ArrangedLayout, CardId, CardWidth, LayoutEditSession,
    LayoutPreferences, ReorderSession, ResizeSession,
};
use crate::optional_cards::{OptionalCardsView, SupportCardView};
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
    AppWindow, CardAddOptionData, CardFactData, CardRowData, CardViewData, CurveTickData,
    DeviceOptionData, HeatmapCellData, HeatmapData, HeatmapMonthData, MetricsData, ModelRowData,
    SessionRowData, SourceRowData, SupportCardData, Theme, TooltipFieldOptionData, TooltipRowData,
    TrendData, TrendPointData,
};

const POLL_INTERVAL: Duration = Duration::from_millis(35);
const PROBE_DEBOUNCE: Duration = Duration::from_secs(15);
const PROBE_ERROR_COOLDOWN: Duration = Duration::from_secs(300);
const TOOLTIP_WIDTH: f32 = 196.0;
const TOOLTIP_BASE_HEIGHT: f32 = 34.0;
const TOOLTIP_ROW_HEIGHT: f32 = 20.0;
const HEATMAP_TOOLTIP_HEIGHT: f32 = 204.0;

#[derive(Clone, Debug, PartialEq)]
struct UiSettings {
    dark: bool,
    visual: bool,
    font_scale: f32,
    currency_cny: bool,
    family: &'static str,
    rate_millionths: u64,
    decimals: u8,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self::from_preferences(&Default::default(), false)
    }
}

impl UiSettings {
    fn display_currency(&self) -> DisplayCurrency {
        if self.currency_cny {
            DisplayCurrency {
                code: CurrencyCode::Cny,
                rate_millionths: self.rate_millionths,
                decimal_places: self.decimals,
            }
        } else {
            DisplayCurrency {
                decimal_places: self.decimals,
                ..DisplayCurrency::USD
            }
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
    analysis: analysis::AnalysisState,
    calendar: calendar::CalendarState,
    studio: Option<sharing::Studio>,
    mode: DataMode,
    selection: RangeSelection,
    scope: DeviceScope,
    current: Option<CurrentData>,
    view: Option<OverviewViewModel>,
    settings: UiSettings,
    prices: prices::Prices,
    live: live::Connection,
    account_save: jobs::Job<crate::local_accounts::Accounts>,
    quotas: quota::Quotas,
    history: history::Dialog,
    instructions: instructions::InstructionsState,
    mcp: mcp::McpState,
    skills: skills::SkillsState,
    sync: sync::SyncState,
    widget_host: Option<crate::widgets::WidgetHost>,
    source_selection: Option<settings::SourceSelection>,
    diagnostics_job: jobs::Job<tokenscope_local_ipc::DiagnosticReport>,
    db_watch_last_rev: Option<u64>,
    db_watch_next: Option<Instant>,
    mode_label: String,
    current_generation: u64,
    last_probe_request: Option<Instant>,
    last_probe_error: Option<Instant>,
    preferences: Preferences,
    preferences_path: Option<PathBuf>,
    trend_view_mode: String,
    layout_editing: bool,
    layout_session: Option<LayoutEditSession>,
    preferences_before_edit: Option<Preferences>,
    reorder_session: Option<ReorderSession>,
    resize_session: Option<ResizeSession>,
    reorder_pointer: Option<(f64, f64)>,
    layout_scroll_y: f32,
    grid_width: f32,
    trend_content_width: f32,
    curve_layout: (f32, f32),
    hover: Option<ChartHover>,
    heatmap_focus: Option<usize>,
    heatmap_viewport: (f32, f32),
    return_selection: Option<RangeSelection>,
}

pub fn run(mode: DataMode) -> Result<(), String> {
    #[cfg(windows)]
    {
        desktop::run(mode, false)
    }
    #[cfg(not(windows))]
    {
        run_window(mode)
    }
}

pub fn run_background(mode: DataMode) -> Result<(), String> {
    #[cfg(windows)]
    {
        desktop::run(mode, true)
    }
    #[cfg(not(windows))]
    {
        let _ = mode;
        Err("当前平台暂不支持后台托盘".to_owned())
    }
}

#[cfg(not(windows))]
fn run_window(mode: DataMode) -> Result<(), String> {
    let (window, state) = create_window(mode, preferences::default_path().ok(), None)?;
    install_focus_cancel_handler(&window, &state);
    let poll_timer = Timer::default();
    let weak_window = window.as_weak();
    let weak_state = Rc::downgrade(&state);
    poll_timer.start(TimerMode::Repeated, POLL_INTERVAL, move || {
        let (Some(window), Some(state)) = (weak_window.upgrade(), weak_state.upgrade()) else {
            return;
        };
        state.borrow_mut().drain_events(&window);
    });
    window.show().map_err(|error| error.to_string())?;
    state.borrow_mut().sync_theme(&window);
    let result = slint::run_event_loop().map_err(|error| error.to_string());
    poll_timer.stop();
    result
}

fn create_window(
    mode: DataMode,
    preferences_path: Option<PathBuf>,
    widget_host: Option<crate::widgets::WidgetHost>,
) -> Result<(AppWindow, Rc<RefCell<RuntimeState>>), String> {
    let demo_mode = matches!(&mode, DataMode::Demo);
    let mode_label = mode.label().to_owned();
    let window = AppWindow::new().map_err(|error| error.to_string())?;
    crate::icons::install(&window);
    let load_outcome = preferences_path
        .as_deref()
        .map(preferences::load_from_path)
        .unwrap_or_else(|| preferences::LoadOutcome {
            preferences: Preferences::default(),
            warning: Some("无法确定原生偏好目录，本次使用默认设置".to_owned()),
            preserved_copy: None,
        });
    let controller = Controller::new(crate::finance::source(&mode, &load_outcome.preferences));
    let today = Local::now().date_naive();
    let initial_selection = RangeSelection::preset(RangePreset::All);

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

    let display = &load_outcome.preferences.display;
    let initial_settings = UiSettings::from_preferences(display, demo_mode);
    window.set_currency_cny(initial_settings.currency_cny);
    let trend_mode = if display.heatmap_view {
        "heatmap"
    } else {
        "curve"
    };
    let state = Rc::new(RefCell::new(RuntimeState {
        controller,
        analysis: analysis::AnalysisState::default(),
        calendar: calendar::CalendarState::default(),
        studio: None,
        mode,
        selection: initial_selection.clone(),
        scope: DeviceScope::All,
        current: None,
        view: None,
        settings: initial_settings,
        prices: Default::default(),
        live: Default::default(),
        account_save: None,
        quotas: Default::default(),
        history: Default::default(),
        instructions: Default::default(),
        mcp: Default::default(),
        skills: Default::default(),
        sync: Default::default(),
        widget_host,
        source_selection: None,
        diagnostics_job: None,
        db_watch_last_rev: None,
        db_watch_next: None,
        mode_label,
        current_generation: 0,
        last_probe_request: None,
        last_probe_error: None,
        preferences: load_outcome.preferences,
        preferences_path,
        trend_view_mode: trend_mode.to_owned(),
        layout_editing: false,
        layout_session: None,
        preferences_before_edit: None,
        reorder_session: None,
        resize_session: None,
        reorder_pointer: None,
        layout_scroll_y: 0.0,
        grid_width: 948.0,
        trend_content_width: 640.0,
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
    navigation::install(&window, &state);
    analysis::install(&window, &state);
    history::install(&window, &state);
    instructions::install(&window, &state);
    mcp::install(&window, &state);
    skills::install(&window, &state);
    sync::install(&window, &state);
    sharing::install(&window, &state);
    settings::install(&window, &state);
    prices::install(&window, &state);
    accounts::install(&window, &state);
    widgets_ui::install(&window, &state);
    calendar::install(&window, &state);
    state.borrow_mut().populate_cards(&window);
    if let Some(warning) = load_outcome.warning {
        window.set_toast_text(warning.into());
        window.set_toast_kind(1);
        window.set_toast_visible(true);
    }
    Ok((window, state))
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

    window.on_edit_layout_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move || {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().begin_layout_editing(&window);
            }
        }
    });

    window.on_layout_move_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |id, delta| {
            if let Some(window) = weak_window.upgrade() {
                state
                    .borrow_mut()
                    .move_card_in_draft(&window, id.as_str(), delta);
            }
        }
    });

    window.on_layout_hide_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |id| {
            if let Some(window) = weak_window.upgrade() {
                state
                    .borrow_mut()
                    .set_card_visible_in_draft(&window, id.as_str(), false);
            }
        }
    });

    window.on_layout_add_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |id| {
            if let Some(window) = weak_window.upgrade() {
                state
                    .borrow_mut()
                    .set_card_visible_in_draft(&window, id.as_str(), true);
            }
        }
    });

    window.on_layout_width_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |id, width| {
            if let Some(window) = weak_window.upgrade() {
                state
                    .borrow_mut()
                    .set_card_width_in_draft(&window, id.as_str(), width.as_str());
            }
        }
    });

    window.on_layout_reset_width_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |id| {
            if let Some(window) = weak_window.upgrade() {
                state
                    .borrow_mut()
                    .reset_card_width_in_draft(&window, id.as_str());
            }
        }
    });

    window.on_layout_rows_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |id, rows| {
            if let Some(window) = weak_window.upgrade() {
                state
                    .borrow_mut()
                    .set_card_rows_in_draft(&window, id.as_str(), rows);
            }
        }
    });

    window.on_layout_gap_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |gap| {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().set_layout_gap_in_draft(&window, gap);
            }
        }
    });

    window.on_layout_default_rows_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |rows| {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().set_default_rows_in_draft(&window, rows);
            }
        }
    });

    window.on_layout_reset_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move || {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().reset_layout_draft(&window);
            }
        }
    });

    window.on_layout_save_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move || {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().save_layout_edit(&window);
            }
        }
    });

    window.on_layout_cancel_requested({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move || {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().cancel_layout_edit(&window);
            }
        }
    });

    window.on_layout_reorder_started({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |id, x, y| {
            if let Some(window) = weak_window.upgrade() {
                state
                    .borrow_mut()
                    .reorder_started(&window, id.as_str(), x, y);
            }
        }
    });

    window.on_layout_reorder_moved({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |id, x, y| {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().reorder_moved(&window, id.as_str(), x, y);
            }
        }
    });

    window.on_layout_reorder_finished({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |id| {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().reorder_finished(&window, id.as_str());
            }
        }
    });

    window.on_layout_reorder_canceled({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |id| {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().reorder_canceled(&window, id.as_str());
            }
        }
    });

    window.on_layout_resize_started({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |id, x| {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().resize_started(&window, id.as_str(), x);
            }
        }
    });

    window.on_layout_resize_moved({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |id, x, canvas_width| {
            if let Some(window) = weak_window.upgrade() {
                state
                    .borrow_mut()
                    .resize_moved(&window, id.as_str(), x, canvas_width);
            }
        }
    });

    window.on_layout_resize_finished({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |id| {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().resize_finished(&window, id.as_str());
            }
        }
    });

    window.on_layout_resize_canceled({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |id| {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().resize_canceled(&window, id.as_str());
            }
        }
    });

    window.on_layout_canvas_size_changed({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |width| {
            if let Some(window) = weak_window.upgrade() {
                state.borrow_mut().set_layout_canvas_width(&window, width);
            }
        }
    });

    window.on_layout_scroll_changed({
        let state = Rc::clone(state);
        let weak_window = weak_window.clone();
        move |viewport_y| {
            if let Some(window) = weak_window.upgrade() {
                state
                    .borrow_mut()
                    .layout_scroll_changed(&window, viewport_y);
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

fn install_focus_cancel_handler(window: &AppWindow, state: &Rc<RefCell<RuntimeState>>) {
    let weak_window = window.as_weak();
    let weak_state = Rc::downgrade(state);
    window.window().on_winit_window_event(move |host, event| {
        if let (Some(window), Some(state)) = (weak_window.upgrade(), weak_state.upgrade()) {
            match event {
                winit::event::WindowEvent::Focused(false) => {
                    state.borrow_mut().cancel_layout_edit(&window);
                    window.set_device_menu_open(false);
                    window.set_export_open(false);
                }
                winit::event::WindowEvent::ThemeChanged(_) => {
                    state.borrow_mut().sync_theme(&window)
                }
                winit::event::WindowEvent::Resized(_) => {
                    window
                        .global::<crate::Navigation>()
                        .set_maximized(host.is_maximized());
                    let dark = state.borrow().settings.dark;
                    navigation::apply_native_window_chrome(&window, dark);
                }
                _ => {}
            }
        }
        EventResult::Propagate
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
        self.invalidate_analysis(window, true);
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
        let keep_content = window.get_has_data() && self.current.is_some();
        if keep_content {
            window.set_loading(false);
            window.set_refreshing(true);
        } else {
            window.set_loading(true);
            window.set_has_data(false);
            window.set_refreshing(false);
        }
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
        self.invalidate_analysis(window, true);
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
        self.drain_analysis(window);
        self.poll_share(window);
        self.poll_settings(window);
        self.poll_prices(window);
        self.poll_live(window);
        self.poll_account_save(window);
        self.poll_quotas(window);
        self.poll_history(window);
        self.poll_instructions(window);
        self.poll_mcp(window);
        self.poll_skills(window);
        self.poll_sync(window);
        self.poll_db_watch(window);
    }

    fn poll_db_watch(&mut self, window: &AppWindow) {
        let (DataMode::Live(path) | DataMode::ReadOnly(path)) = &self.mode else {
            return;
        };
        if !window.window().is_visible() {
            return;
        }
        if self.db_watch_next.is_some_and(|at| Instant::now() < at) {
            return;
        }
        self.db_watch_next = Some(Instant::now() + Duration::from_millis(1200));
        if self.current.is_none() || window.get_loading() || window.get_refreshing() {
            return;
        }
        let Ok(store) = tokenscope_local_store::LocalStore::open_readonly(path) else {
            return;
        };
        let Ok((rev, _)) = store.dashboard_revisions() else {
            return;
        };
        if let Some(prev) = self.db_watch_last_rev {
            if rev != prev {
                self.db_watch_last_rev = Some(rev);
                self.request_probe();
            }
        } else {
            self.db_watch_last_rev = Some(rev);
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
                self.invalidate_analysis(window, false);
                self.live.ready();
                let mut data = data;
                self.quotas.apply(&mut data.snapshot);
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
        if window.global::<crate::Navigation>().get_current().id == crate::Page::Settings {
            self.diagnostics(window);
        }
    }

    fn rebuild_view(&mut self, window: &AppWindow) -> Result<(), String> {
        self.clear_chart_hover(window);
        self.heatmap_focus = None;
        let Some(current) = self
            .current
            .as_ref()
            .filter(|data| data.selection == self.selection)
        else {
            return Ok(());
        };
        let now_ms = Local::now().timestamp_millis();
        let today = Local::now().date_naive();
        let navigation = window.global::<crate::Navigation>();
        let quotas = crate::optional_cards::unified_quotas(
            &current.data.snapshot.codex_quota,
            &current.data.snapshot.antigravity_quota,
            now_ms,
        );
        let available = quotas
            .iter()
            .filter(|item| !item.stale)
            .filter_map(|item| item.remaining_basis_points);
        navigation.set_exhausted(
            available
                .clone()
                .filter(|remaining| *remaining == 0)
                .count() as i32,
        );
        navigation.set_warning(
            available
                .filter(|remaining| (1..2000).contains(remaining))
                .count() as i32,
        );
        let charts = ChartBuildContext {
            snapshot: current.data.snapshot.as_ref(),
            heatmap_snapshot: current.data.heatmap_snapshot.as_ref(),
            today,
            heatmap_config: &self.preferences.heatmap,
        };
        let mut view = build_overview_view_parts_with_charts(
            &charts,
            &current
                .data
                .supplemental
                .with_speed_mode(self.preferences.display.wait_inclusive),
            &current.selection,
            &self.scope,
            &self.mode_label,
            self.settings.display_currency(),
            now_ms,
        )?;
        if self.preferences.display.privacy {
            crate::privacy::redact(&mut view, &self.scope);
        }
        populate_window(
            window,
            &view,
            &self.scope,
            &current.selection,
            &self.settings,
        );
        self.view = Some(view);
        self.sync_accounts(window);
        self.populate_trend(window);
        self.populate_cards(window);
        self.populate_page(window);
        Ok(())
    }

    fn clear_return_range(&mut self, window: &AppWindow) {
        self.return_selection = None;
        window.set_return_range_visible(false);
    }

    fn begin_layout_editing(&mut self, window: &AppWindow) {
        if self.layout_editing {
            return;
        }
        self.cancel_active_interactions(window);
        self.preferences_before_edit = Some(self.preferences.clone());
        self.layout_session = Some(LayoutEditSession::begin(&self.preferences.layout));
        self.layout_editing = true;
        window.set_layout_editing(true);
        self.clear_chart_hover(window);
        self.populate_cards(window);
    }

    fn move_card_in_draft(&mut self, window: &AppWindow, id: &str, delta: i32) {
        let Some(card_id) = self.editing_card_id(window, id) else {
            return;
        };
        if delta == 0 {
            return;
        }
        self.cancel_active_interactions(window);
        let changed = self
            .layout_session
            .as_mut()
            .is_some_and(|session| session.draft_mut().move_visible(card_id, delta));
        if changed {
            self.clear_chart_hover(window);
            self.populate_cards(window);
        }
    }

    fn set_card_visible_in_draft(&mut self, window: &AppWindow, id: &str, visible: bool) {
        let Some(card_id) = self.editing_card_id(window, id) else {
            return;
        };
        self.cancel_active_interactions(window);
        let changed = self
            .layout_session
            .as_mut()
            .is_some_and(|session| session.draft_mut().set_visibility(card_id, visible));
        if changed {
            self.clear_chart_hover(window);
            self.populate_cards(window);
        }
    }

    fn set_card_width_in_draft(&mut self, window: &AppWindow, id: &str, value: &str) {
        let Some(card_id) = self.editing_card_id(window, id) else {
            return;
        };
        let Some(width) = CardWidth::parse(value) else {
            self.show_toast(window, "不支持的卡片宽度", 2);
            return;
        };
        self.cancel_active_interactions(window);
        let changed = self
            .layout_session
            .as_mut()
            .is_some_and(|session| session.draft_mut().set_card_width(card_id, &width));
        if changed {
            self.clear_chart_hover(window);
            self.populate_cards(window);
        }
    }

    fn reset_card_width_in_draft(&mut self, window: &AppWindow, id: &str) {
        let Some(card_id) = self.editing_card_id(window, id) else {
            return;
        };
        self.cancel_active_interactions(window);
        let changed = self
            .layout_session
            .as_mut()
            .is_some_and(|session| reset_resize_pair(session.draft_mut(), card_id));
        if changed {
            self.clear_chart_hover(window);
            self.populate_cards(window);
        }
    }

    fn set_card_rows_in_draft(&mut self, window: &AppWindow, id: &str, rows: i32) {
        let Some(card_id) = self.editing_card_id(window, id) else {
            return;
        };
        self.cancel_active_interactions(window);
        let changed = self.layout_session.as_mut().is_some_and(|session| {
            session
                .draft_mut()
                .set_card_rows(card_id, rows.clamp(1, 30))
        });
        if changed {
            self.clear_chart_hover(window);
            self.populate_cards(window);
        }
    }

    fn set_layout_gap_in_draft(&mut self, window: &AppWindow, gap: i32) {
        if !self.require_layout_editing(window) {
            return;
        }
        self.cancel_active_interactions(window);
        let changed = self
            .layout_session
            .as_mut()
            .is_some_and(|session| session.draft_mut().set_gap(gap));
        if changed {
            self.clear_chart_hover(window);
            self.populate_cards(window);
        }
    }

    fn set_default_rows_in_draft(&mut self, window: &AppWindow, rows: i32) {
        if !self.require_layout_editing(window) {
            return;
        }
        self.cancel_active_interactions(window);
        let changed = self
            .layout_session
            .as_mut()
            .is_some_and(|session| session.draft_mut().set_default_rows(rows));
        if changed {
            self.clear_chart_hover(window);
            self.populate_cards(window);
        }
    }

    fn reset_layout_draft(&mut self, window: &AppWindow) {
        if !self.require_layout_editing(window) {
            return;
        }
        self.cancel_active_interactions(window);
        if let Some(session) = self.layout_session.as_mut() {
            session.restore_defaults();
            self.clear_chart_hover(window);
            self.populate_cards(window);
        }
    }

    fn save_layout_edit(&mut self, window: &AppWindow) {
        if !self.require_layout_editing(window) {
            return;
        }
        self.cancel_active_interactions(window);
        let Some(session) = self.layout_session.take() else {
            return;
        };
        self.preferences.layout = session.finish();
        self.preferences = self.preferences.clone().normalized();
        self.preferences_before_edit = None;
        self.layout_editing = false;
        window.set_layout_editing(false);
        self.persist_preferences(window);
        self.populate_chart_settings(window);
        self.clear_chart_hover(window);
        self.populate_cards(window);
    }

    fn cancel_layout_edit(&mut self, window: &AppWindow) {
        if !self.layout_editing {
            return;
        }
        self.cancel_active_interactions(window);
        let saved_layout = self
            .layout_session
            .take()
            .map(LayoutEditSession::cancel)
            .unwrap_or_else(|| self.preferences.layout.clone());
        restore_after_layout_cancel(
            &mut self.preferences,
            self.preferences_before_edit.take(),
            saved_layout,
        );
        self.preferences = self.preferences.clone().normalized();
        self.layout_editing = false;
        window.set_layout_editing(false);
        self.clear_chart_hover(window);
        self.populate_chart_settings(window);
        if let Err(message) = self.rebuild_view(window) {
            self.show_toast(window, &message, 2);
        }
        self.populate_cards(window);
    }

    fn set_layout_canvas_width(&mut self, window: &AppWindow, width: f32) {
        if !width.is_finite() || width <= 1.0 {
            return;
        }
        let next = width.clamp(280.0, 10_000.0);
        if (self.grid_width - next).abs() < 0.5 {
            return;
        }
        self.grid_width = next;
        self.populate_cards(window);
    }

    fn layout_scroll_changed(&mut self, window: &AppWindow, viewport_y: f32) {
        if !viewport_y.is_finite() {
            return;
        }
        let delta = viewport_y - self.layout_scroll_y;
        self.layout_scroll_y = viewport_y;
        if !self
            .reorder_session
            .as_ref()
            .is_some_and(|session| session.active)
        {
            return;
        }
        let Some((x, y)) = self.reorder_pointer else {
            return;
        };
        let (x, y) = reorder_pointer_after_scroll((x, y), delta);
        self.reorder_pointer = Some((x, y));
        let arranged = self.current_arranged_layout();
        let _ = self
            .reorder_session
            .as_mut()
            .is_some_and(|session| session.update(&arranged, x, y));
        self.update_layout_drag_feedback(window);
    }

    fn reorder_started(&mut self, window: &AppWindow, id: &str, x: f32, y: f32) {
        if !self.require_layout_editing(window)
            || self.resize_session.is_some()
            || !x.is_finite()
            || !y.is_finite()
        {
            return;
        }
        let Some(card_id) = self.editing_card_id(window, id) else {
            return;
        };
        if !self.layout_session.as_ref().is_some_and(|session| {
            session
                .draft()
                .card(card_id)
                .is_some_and(|card| card.visible)
        }) {
            return;
        }
        self.reorder_session = Some(ReorderSession::begin(card_id, f64::from(x), f64::from(y)));
        self.reorder_pointer = Some((f64::from(x), f64::from(y)));
        self.clear_layout_drag_feedback(window);
    }

    fn reorder_moved(&mut self, window: &AppWindow, id: &str, x: f32, y: f32) {
        if !self.layout_editing || !x.is_finite() || !y.is_finite() {
            return;
        }
        let Some(card_id) = CardId::from_id(id) else {
            return;
        };
        if self
            .reorder_session
            .as_ref()
            .is_none_or(|session| session.card_id != card_id)
        {
            return;
        }
        self.reorder_pointer = Some((f64::from(x), f64::from(y)));
        let arranged = self.current_arranged_layout();
        let _ = self
            .reorder_session
            .as_mut()
            .is_some_and(|session| session.update(&arranged, f64::from(x), f64::from(y)));
        self.update_layout_drag_feedback(window);
    }

    fn reorder_finished(&mut self, window: &AppWindow, id: &str) {
        let Some(card_id) = CardId::from_id(id) else {
            return;
        };
        let matches = self
            .reorder_session
            .as_ref()
            .is_some_and(|session| session.card_id == card_id);
        if !matches {
            return;
        }
        let Some(session) = self.reorder_session.take() else {
            return;
        };
        let changed = self
            .layout_session
            .as_mut()
            .is_some_and(|edit| session.finish(edit.draft_mut()));
        self.reorder_pointer = None;
        self.clear_layout_drag_feedback(window);
        if changed {
            self.clear_chart_hover(window);
            self.populate_cards(window);
        }
    }

    fn reorder_canceled(&mut self, window: &AppWindow, id: &str) {
        let Some(card_id) = CardId::from_id(id) else {
            return;
        };
        let matches = self
            .reorder_session
            .as_ref()
            .is_some_and(|session| session.card_id == card_id);
        if !matches {
            return;
        }
        if let Some(mut session) = self.reorder_session.take() {
            session.cancel();
        }
        self.reorder_pointer = None;
        self.clear_layout_drag_feedback(window);
    }

    fn resize_started(&mut self, window: &AppWindow, id: &str, x: f32) {
        if !self.require_layout_editing(window) || self.reorder_session.is_some() || !x.is_finite()
        {
            return;
        }
        let Some(card_id) = self.editing_card_id(window, id) else {
            return;
        };
        let layout = self.current_layout();
        if !layout
            .card(card_id)
            .is_some_and(|card| card.visible && card.id.meta().can_resize)
        {
            return;
        }
        let session = ResizeSession::begin(
            layout,
            card_id,
            self.grid_width,
            f32::from(layout.gap as i16),
            x,
        );
        if let Some(session) = session {
            self.resize_session = Some(session);
            self.clear_chart_hover(window);
        }
    }

    fn resize_moved(&mut self, window: &AppWindow, id: &str, x: f32, canvas_width: f32) {
        if !self.layout_editing || !x.is_finite() {
            return;
        }
        let Some(card_id) = CardId::from_id(id) else {
            return;
        };
        if self
            .resize_session
            .as_ref()
            .is_none_or(|session| session.left_id != card_id)
        {
            return;
        }
        let mut width_changed = false;
        if canvas_width.is_finite() && canvas_width > 1.0 {
            let next_width = canvas_width.clamp(280.0, 10_000.0);
            if (self.grid_width - next_width).abs() >= 0.5 {
                self.grid_width = next_width;
                width_changed = true;
            }
        }
        let changed = match (self.layout_session.as_mut(), self.resize_session.as_mut()) {
            (Some(edit), Some(session)) => session.update(edit.draft_mut(), x, false),
            _ => false,
        };
        if changed || width_changed {
            self.clear_chart_hover(window);
            self.populate_cards(window);
        }
    }

    fn resize_finished(&mut self, window: &AppWindow, id: &str) {
        let Some(card_id) = CardId::from_id(id) else {
            return;
        };
        let matches = self
            .resize_session
            .as_ref()
            .is_some_and(|session| session.left_id == card_id);
        if !matches {
            return;
        }
        self.resize_session = None;
        self.clear_chart_hover(window);
        self.populate_cards(window);
    }

    fn resize_canceled(&mut self, window: &AppWindow, id: &str) {
        let Some(card_id) = CardId::from_id(id) else {
            return;
        };
        let matches = self
            .resize_session
            .as_ref()
            .is_some_and(|session| session.left_id == card_id);
        if !matches {
            return;
        }
        if let (Some(edit), Some(mut session)) =
            (self.layout_session.as_mut(), self.resize_session.take())
        {
            session.cancel(edit.draft_mut());
        }
        self.clear_chart_hover(window);
        self.populate_cards(window);
    }

    fn editing_card_id(&mut self, window: &AppWindow, value: &str) -> Option<CardId> {
        if !self.layout_editing {
            return None;
        }
        match CardId::from_id(value) {
            Some(id) => Some(id),
            None => {
                self.show_toast(window, "未知的卡片标识", 2);
                None
            }
        }
    }

    fn require_layout_editing(&mut self, window: &AppWindow) -> bool {
        let editing = self.layout_editing && self.layout_session.is_some();
        if !editing {
            self.show_toast(window, "请先进入布局编辑模式", 0);
        }
        editing
    }

    fn cancel_active_interactions(&mut self, window: &AppWindow) {
        if let Some(mut resize) = self.resize_session.take() {
            if let Some(edit) = self.layout_session.as_mut() {
                resize.cancel(edit.draft_mut());
            }
        }
        if let Some(mut reorder) = self.reorder_session.take() {
            reorder.cancel();
        }
        self.reorder_pointer = None;
        self.clear_layout_drag_feedback(window);
    }

    fn clear_layout_drag_feedback(&self, window: &AppWindow) {
        window.set_layout_drag_id(SharedString::default());
        window.set_layout_drop_target_id(SharedString::default());
    }

    fn update_layout_drag_feedback(&self, window: &AppWindow) {
        let (dragging, target) = self.reorder_session.as_ref().map_or(("", ""), |session| {
            if !session.active {
                ("", "")
            } else {
                (
                    session.card_id.id(),
                    session.target_id.map(CardId::id).unwrap_or(""),
                )
            }
        });
        window.set_layout_drag_id(dragging.into());
        window.set_layout_drop_target_id(target.into());
    }

    fn current_layout(&self) -> &LayoutPreferences {
        self.layout_session
            .as_ref()
            .map_or(&self.preferences.layout, LayoutEditSession::draft)
    }

    fn current_arranged_layout(&self) -> ArrangedLayout {
        arrange_layout(
            self.current_layout(),
            self.grid_width,
            &self.settings,
            self.view.as_ref().map(|view| &view.optional_cards),
            self.layout_editing,
            self.trend_view_mode == "heatmap",
        )
    }

    fn populate_cards(&mut self, window: &AppWindow) {
        let layout = self.current_layout().clone();
        let optional = self.view.as_ref().map(|view| &view.optional_cards);
        let arranged = arrange_layout(
            &layout,
            self.grid_width,
            &self.settings,
            optional,
            self.layout_editing,
            self.trend_view_mode == "heatmap",
        );
        let padding = if self.settings.visual { 18.0 } else { 15.0 };
        self.trend_content_width = arranged
            .cards
            .iter()
            .find(|card| card.id == CardId::Trend)
            .map(|card| (card.width - padding * 2.0).max(1.0))
            .unwrap_or((self.grid_width - padding * 2.0).max(1.0));
        let reorder = self.reorder_session.as_ref();
        let cards = arranged
            .cards
            .iter()
            .map(|rect| {
                let meta = rect.id.meta();
                let config = layout.card(rect.id);
                let support_view = optional_support_card(rect.id, optional);
                let row_limit = rendered_row_limit(rect.id, rect.effective_rows, optional);
                CardViewData {
                    id: rect.id.id().into(),
                    title: meta.title.into(),
                    description: meta.description.into(),
                    kind: rect.id.kind(),
                    x: rect.x,
                    y: rect.y,
                    width: rect.width,
                    height: rect.height,
                    row_limit,
                    width_label: config
                        .map(|card| card.width.as_str())
                        .unwrap_or_default()
                        .into(),
                    rows_label: format!("{} 行", row_limit).into(),
                    can_resize: meta.can_resize,
                    can_set_rows: meta.can_set_rows,
                    resize_enabled: meta.can_resize
                        && !reorder.is_some_and(|session| session.active),
                    drag_active: reorder
                        .is_some_and(|session| session.active && session.card_id == rect.id),
                    drop_target: reorder.is_some_and(|session| {
                        session.active && session.target_id == Some(rect.id)
                    }),
                    support: support_card_data(rect.id, support_view, meta.title),
                }
            })
            .collect::<Vec<_>>();
        let hidden_cards = layout
            .cards
            .iter()
            .filter(|card| !card.visible)
            .map(|card| CardAddOptionData {
                id: card.id.id().into(),
                label: card.id.meta().title.into(),
            })
            .collect::<Vec<_>>();

        let model = window.get_cards();
        if model.row_count() == cards.len() {
            for (index, card) in cards.into_iter().enumerate() {
                if model.row_data(index).as_ref() != Some(&card) {
                    model.set_row_data(index, card);
                }
            }
        } else {
            window.set_cards(ModelRc::new(VecModel::from(cards)));
        }
        window.set_cards_height(arranged.content_height);
        window.set_hidden_cards(ModelRc::new(VecModel::from(hidden_cards)));
        window.set_layout_gap(layout.gap);
        window.set_layout_default_rows(layout.default_rows);
    }

    fn refresh_trend_presentation(&mut self, window: &AppWindow) {
        if self.view.is_some() {
            self.populate_trend(window);
        }
        self.populate_cards(window);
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
                let tick_date = curve.points[index].date.as_str();
                let tick_label = tick_date.get(5..10).unwrap_or(tick_date);
                CurveTickData {
                    date: tick_label.into(),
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
        self.preferences.display.heatmap_view = mode == "heatmap";
        self.save_display(window);
        window.set_trend_view_mode(mode.into());
        window.set_heatmap_scroll_x(0.0);
        self.clear_chart_hover(window);
        if mode == "curve" {
            self.populate_trend(window);
        }
        if self.layout_editing {
            self.populate_cards(window);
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
                if !self.layout_editing {
                    self.persist_preferences(window);
                }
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
        if !self.layout_editing {
            self.persist_preferences(window);
        }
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
        let tooltip_width = responsive_tooltip_width(self.trend_content_width);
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
            f64::from(tooltip_width),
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
        let tooltip_width = responsive_tooltip_width(viewport_width.max(1.0));
        let position = position_heatmap_tooltip(
            TooltipAnchor {
                x: center_x + f64::from(viewport_x),
                y: center_y,
                half_width: 5.5,
                half_height: 5.5,
            },
            f64::from(viewport_width.max(1.0)),
            f64::from(HEATMAP_TOOLTIP_HEIGHT),
            f64::from(tooltip_width),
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

fn arrange_layout(
    layout: &LayoutPreferences,
    grid_width: f32,
    settings: &UiSettings,
    optional: Option<&OptionalCardsView>,
    editing: bool,
    trend_heatmap: bool,
) -> ArrangedLayout {
    let scale = settings.font_scale.clamp(0.75, 2.0);
    let visual = settings.visual;
    arrange_cards(
        layout,
        grid_width,
        layout.gap as f32,
        |card, rows, width| {
            arrange_card_height(
                card.id,
                rows,
                width,
                scale,
                visual,
                editing,
                trend_heatmap,
                optional,
            )
        },
    )
}

fn card_editor_inset(editing: bool, id: CardId, width: f32, scale: f32) -> f32 {
    if !editing {
        return 0.0;
    }
    let meta = id.meta();
    let compact = width < 820.0 * scale;
    let bar_height = if !compact {
        38.0
    } else if meta.can_resize && meta.can_set_rows {
        90.0
    } else if meta.can_resize || meta.can_set_rows {
        62.0
    } else {
        38.0
    };
    bar_height + 6.0
}

fn responsive_tooltip_width(available_width: f32) -> f32 {
    if !available_width.is_finite() {
        return TOOLTIP_WIDTH;
    }
    let available_width = available_width.max(1.0);
    (available_width - 8.0)
        .min(available_width * 0.43)
        .clamp(96.0, TOOLTIP_WIDTH)
}

#[allow(clippy::too_many_arguments)]
fn arrange_card_height(
    id: CardId,
    effective_rows: i32,
    width: f32,
    scale: f32,
    visual: bool,
    editing: bool,
    trend_heatmap: bool,
    optional: Option<&OptionalCardsView>,
) -> f32 {
    let padding = if visual { 18.0 } else { 15.0 };
    let body_height = match id {
        CardId::Metrics => {
            let narrow_threshold = 828.0 * scale;
            let base = if width < narrow_threshold {
                206.0
            } else {
                98.0
            };
            base * scale
        }
        CardId::Trend => {
            let extra = if editing {
                if trend_heatmap {
                    212.0
                } else {
                    108.0
                }
            } else {
                0.0
            };
            (236.0 + extra) * scale.max(1.0)
        }
        CardId::Models | CardId::Projects => {
            (236.0 + (effective_rows.max(5) - 5) as f32 * 36.0) * scale
        }
        CardId::Sessions => (252.0 + (effective_rows.max(5) - 5) as f32 * 38.4) * scale,
        CardId::Sources => (252.0 + (effective_rows.max(5) - 5) as f32 * 36.0) * scale,
        CardId::Unknown => 160.0,
        _ => support_card_height(id, effective_rows, scale, padding, optional),
    }
    .max(96.0);
    body_height + card_editor_inset(editing, id, width, scale)
}

fn support_card_height(
    id: CardId,
    effective_rows: i32,
    scale: f32,
    padding: f32,
    optional: Option<&OptionalCardsView>,
) -> f32 {
    let view = optional_support_card(id, optional);
    let actual_rows = view.map_or(0, |card| card.rows.len());
    let facts = view.map_or(0, |card| card.facts.len());
    let has_hero = view.is_some_and(|card| !card.hero.is_empty());
    let has_note = view.is_some_and(|card| !card.note.is_empty());
    let has_content = has_hero || facts > 0 || actual_rows > 0;
    let can_set_rows = id.meta().can_set_rows;
    let reserved_rows = if can_set_rows {
        effective_rows.clamp(1, 30) as usize
    } else {
        0
    };
    let mut height = padding * 2.0 + 30.0 * scale;

    if has_hero {
        height += 8.0 + 58.0 * scale;
    }
    if facts > 0 {
        height += 8.0 + facts as f32 * 30.0 * scale + facts.saturating_sub(1) as f32 * 4.0;
    }

    let rows = if has_content {
        if can_set_rows {
            reserved_rows
        } else {
            actual_rows
        }
    } else if can_set_rows {
        reserved_rows
    } else {
        0
    };
    let rows_height = if rows > 0 {
        rows as f32 * 42.0 * scale + rows.saturating_sub(1) as f32 * 4.0
    } else {
        0.0
    };
    if has_content {
        if rows > 0 {
            height += 8.0 + rows_height;
            if actual_rows > rows {
                height += 4.0 + 14.0 * scale;
            }
        }
    } else {
        height += 8.0 + 116.0_f32.max(rows_height);
    }
    if has_note {
        height += 8.0 + 22.0 * scale;
    }
    height.ceil()
}

fn reorder_pointer_after_scroll(pointer: (f64, f64), viewport_delta: f32) -> (f64, f64) {
    (pointer.0, pointer.1 - f64::from(viewport_delta))
}

fn restore_after_layout_cancel(
    preferences: &mut Preferences,
    snapshot: Option<Preferences>,
    saved_layout: LayoutPreferences,
) {
    if let Some(snapshot) = snapshot {
        *preferences = snapshot;
    } else {
        preferences.layout = saved_layout;
    }
}

fn optional_support_card(
    id: CardId,
    optional: Option<&OptionalCardsView>,
) -> Option<&SupportCardView> {
    let cards = optional?;
    Some(match id {
        CardId::Integrity => &cards.integrity,
        CardId::Tools => &cards.tools,
        CardId::Projects => &cards.projects,
        CardId::Quotas => &cards.quotas,
        CardId::Cost => &cards.cost,
        CardId::Efficiency => &cards.efficiency,
        CardId::Devices => &cards.devices,
        CardId::Activity => &cards.activity,
        CardId::Resets => &cards.resets,
        CardId::Budget => &cards.budget,
        CardId::SubscriptionRoi => &cards.subscription_roi,
        _ => return None,
    })
}

fn rendered_row_limit(
    id: CardId,
    effective_rows: i32,
    optional: Option<&OptionalCardsView>,
) -> i32 {
    if id.meta().can_set_rows {
        effective_rows
    } else {
        optional_support_card(id, optional).map_or(0, |card| card.rows.len() as i32)
    }
}

fn support_card_action(id: CardId) -> (&'static str, &'static str) {
    match id {
        CardId::Tools => ("查看工具 →", "tools"),
        CardId::Devices => ("设备网络 →", "devices"),
        CardId::Quotas | CardId::Resets => ("刷新额度", "refresh-quota"),
        CardId::Activity => ("查看会话 →", "sessions"),
        CardId::Budget | CardId::SubscriptionRoi => ("预算与订阅 →", "settings"),
        CardId::Cost => ("模型定价 →", "pricing"),
        CardId::Efficiency => ("模型排行 →", "models"),
        CardId::Integrity => ("系统诊断 →", "settings"),
        _ => ("", ""),
    }
}

fn support_card_data(
    id: CardId,
    view: Option<&SupportCardView>,
    fallback_title: &str,
) -> SupportCardData {
    let (action_label, action_target) = support_card_action(id);
    let Some(view) = view else {
        return SupportCardData {
            title: fallback_title.into(),
            action_label: action_label.into(),
            action_target: action_target.into(),
            empty_text: "正在加载卡片内容".into(),
            ..Default::default()
        };
    };
    let facts = view
        .facts
        .iter()
        .map(|fact| CardFactData {
            label: fact.label.as_str().into(),
            value: fact.value.as_str().into(),
        })
        .collect::<Vec<_>>();
    let rows = view
        .rows
        .iter()
        .map(|row| CardRowData {
            label: row.label.as_str().into(),
            detail: row.detail.as_str().into(),
            value: row.value.as_str().into(),
            share: row.share.as_str().into(),
            bar: row.bar,
            status: row.status.as_str().into(),
            status_kind: row.status_kind,
        })
        .collect::<Vec<_>>();
    SupportCardData {
        title: view.title.as_str().into(),
        subtitle: view.subtitle.as_str().into(),
        badge: view.badge.as_str().into(),
        action_label: action_label.into(),
        action_target: action_target.into(),
        hero_label: view.hero_label.as_str().into(),
        hero: view.hero.as_str().into(),
        hero_note: view.hero_note.as_str().into(),
        empty_text: view.empty_text.as_str().into(),
        facts: ModelRc::new(VecModel::from(facts)),
        rows: ModelRc::new(VecModel::from(rows)),
        note: view.note.as_str().into(),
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

fn display_number(full: &str, compact: &str) -> SharedString {
    if !full.is_empty() && full.chars().count() <= 11 {
        full.into()
    } else {
        compact.into()
    }
}

fn arc_polyline_path(
    cx: f32,
    cy: f32,
    radius: f32,
    start_degrees: f32,
    sweep_degrees: f32,
    segments: usize,
) -> String {
    let sweep = sweep_degrees.clamp(0.0, 360.0);
    if sweep <= 0.001 || radius <= 0.0 {
        return String::new();
    }
    let segments = if sweep >= 359.5 {
        segments.max(72)
    } else {
        segments.max(8)
    };
    let mut path = String::new();
    for index in 0..=segments {
        let angle = (start_degrees + sweep * index as f32 / segments as f32).to_radians();
        let x = cx + radius * angle.cos();
        let y = cy + radius * angle.sin();
        if index == 0 {
            let _ = write!(path, "M {x:.2} {y:.2}");
        } else {
            let _ = write!(path, " L {x:.2} {y:.2}");
        }
    }
    path
}

fn sparkline_paths(values: &[u64]) -> (String, String) {
    const WIDTH: f32 = 84.0;
    const HEIGHT: f32 = 30.0;
    const PAD_Y: f32 = 3.0;
    let safe_values: Vec<f64> = if values.len() >= 2 {
        values[values.len().saturating_sub(30)..]
            .iter()
            .map(|value| *value as f64)
            .collect()
    } else {
        vec![0.0, 0.0]
    };
    let min_value = safe_values.iter().copied().fold(f64::INFINITY, f64::min);
    let max_value = safe_values
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    let span = if (max_value - min_value).abs() < f64::EPSILON {
        1.0
    } else {
        max_value - min_value
    };
    let usable_height = (HEIGHT - PAD_Y * 2.0).max(4.0);
    let step_x = WIDTH / (safe_values.len().max(1) - 1).max(1) as f32;
    let points = safe_values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let x = index as f32 * step_x;
            let y = if (max_value - min_value).abs() < f64::EPSILON {
                HEIGHT - PAD_Y - usable_height * 0.3
            } else {
                HEIGHT - PAD_Y - ((*value - min_value) / span) as f32 * usable_height
            };
            (x, y)
        })
        .collect::<Vec<_>>();
    let mut line = format!("M {:.1} {:.1}", points[0].0, points[0].1);
    for index in 1..points.len() {
        let (previous_x, previous_y) = points[index - 1];
        let (current_x, current_y) = points[index];
        let control_x = (previous_x + current_x) / 2.0;
        let _ = write!(
            line,
            " C {control_x:.1} {previous_y:.1}, {control_x:.1} {current_y:.1}, {current_x:.1} {current_y:.1}"
        );
    }
    let area = format!("{line} L {WIDTH:.1} {HEIGHT:.1} L 0.0 {HEIGHT:.1} Z");
    (line, area)
}

fn donut_sector_path(
    cx: f32,
    cy: f32,
    outer_radius: f32,
    inner_radius: f32,
    start_degrees: f32,
    sweep_degrees: f32,
) -> String {
    let sweep = sweep_degrees.clamp(0.0, 360.0);
    if sweep <= 0.05 {
        return String::new();
    }
    let steps = ((sweep / 4.0).ceil() as usize).clamp(4, 96);
    let mut path = String::new();
    for index in 0..=steps {
        let angle = (start_degrees + sweep * index as f32 / steps as f32).to_radians();
        let x = cx + outer_radius * angle.cos();
        let y = cy + outer_radius * angle.sin();
        if index == 0 {
            let _ = write!(path, "M {x:.2} {y:.2}");
        } else {
            let _ = write!(path, " L {x:.2} {y:.2}");
        }
    }
    for index in (0..=steps).rev() {
        let angle = (start_degrees + sweep * index as f32 / steps as f32).to_radians();
        let x = cx + inner_radius * angle.cos();
        let y = cy + inner_radius * angle.sin();
        let _ = write!(path, " L {x:.2} {y:.2}");
    }
    path.push_str(" Z");
    path
}

const MODEL_DONUT_LIMIT: usize = 5;
const MODEL_PALETTE: [u32; 5] = [0x5b7cfa, 0x7c6af7, 0xb06ce8, 0xe87c9a, 0xf29a72];

fn tool_badge(tool: &str) -> (&'static str, u32, u32, u32) {
    let key = tool.to_ascii_lowercase();
    if key.contains("codex") {
        ("CX", 0x2563eb, 0xeaf1fe, 0xc7d7fb)
    } else if key.contains("claude") {
        ("CL", 0xc2591a, 0xfaeee3, 0xefc9a9)
    } else if key.contains("antigravity") || key.contains("gemini") {
        ("AG", 0x4f46e5, 0xebebfd, 0xc9c9f7)
    } else if key.contains("deepseek") {
        ("DS", 0x0d9488, 0xe7f5f3, 0xb3e1db)
    } else if key.contains("pi") {
        ("PI", 0x9333ea, 0xf3e8ff, 0xd9b8f8)
    } else {
        let label = tool
            .chars()
            .filter(|character| character.is_ascii_alphanumeric())
            .take(2)
            .collect::<String>()
            .to_ascii_uppercase();
        let fallback: &'static str = match label.as_str() {
            "CO" => "CX",
            _ => "AI",
        };
        (fallback, 0x64748b, 0xeef1f5, 0xcbd5e1)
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
    let gauge_track = arc_polyline_path(32.0, 32.0, 24.0, 180.0, 180.0, 40);
    let gauge_path = arc_polyline_path(
        32.0,
        32.0,
        24.0,
        180.0,
        180.0 * metrics.exact_fraction.clamp(0.0, 1.0),
        40,
    );
    let input_values = view
        .trend
        .curve
        .points
        .iter()
        .map(|point| point.input_tokens)
        .collect::<Vec<_>>();
    let output_values = view
        .trend
        .curve
        .points
        .iter()
        .map(|point| point.output_tokens)
        .collect::<Vec<_>>();
    let (input_spark_path, input_spark_fill) = sparkline_paths(&input_values);
    let (output_spark_path, output_spark_fill) = sparkline_paths(&output_values);
    let ring_track = arc_polyline_path(22.0, 22.0, 17.0, -90.0, 360.0, 72);
    let ring_path = arc_polyline_path(
        22.0,
        22.0,
        17.0,
        -90.0,
        360.0 * metrics.cache_bar.clamp(0.0, 1.0),
        72,
    );
    window.set_metrics(MetricsData {
        total_full: metrics.total_full.as_str().into(),
        total_compact: metrics.total_compact.as_str().into(),
        total_display: display_number(&metrics.total_full, &metrics.total_compact),
        exact_ratio: metrics.exact_ratio.as_str().into(),
        exact_bar: metrics.exact_fraction,
        non_cache_full: metrics.non_cache_full.as_str().into(),
        non_cache_compact: metrics.non_cache_compact.as_str().into(),
        base_cost: metrics.base_cost.as_str().into(),
        input_full: metrics.input_full.as_str().into(),
        input_compact: metrics.input_compact.as_str().into(),
        input_display: display_number(&metrics.input_full, &metrics.input_compact),
        input_share: metrics.input_share.as_str().into(),
        input_bar: metrics.input_bar,
        output_full: metrics.output_full.as_str().into(),
        output_compact: metrics.output_compact.as_str().into(),
        output_display: display_number(&metrics.output_full, &metrics.output_compact),
        output_share: metrics.output_share.as_str().into(),
        output_bar: metrics.output_bar,
        reasoning_full: metrics.reasoning_full.as_str().into(),
        reasoning_compact: metrics.reasoning_compact.as_str().into(),
        reasoning_display: display_number(&metrics.reasoning_full, &metrics.reasoning_compact),
        reasoning_share: metrics.reasoning_share.as_str().into(),
        reasoning_bar: metrics.reasoning_bar,
        cache_full: metrics.cache_full.as_str().into(),
        cache_compact: metrics.cache_compact.as_str().into(),
        cache_display: display_number(&metrics.cache_full, &metrics.cache_compact),
        cache_rate: metrics.cache_rate.as_str().into(),
        cache_bar: metrics.cache_bar,
        cache_share_bar: metrics.cache_share_bar,
        cache_read_full: metrics.cache_read_full.as_str().into(),
        cache_read_compact: metrics.cache_read_compact.as_str().into(),
        cache_write_full: metrics.cache_write_full.as_str().into(),
        cache_write_compact: metrics.cache_write_compact.as_str().into(),
        cache_savings: metrics.cache_savings.as_str().into(),
        unpriced_records: metrics.unpriced_records.as_str().into(),
        gauge_track: gauge_track.into(),
        gauge_path: gauge_path.into(),
        input_spark_path: input_spark_path.into(),
        input_spark_fill: input_spark_fill.into(),
        output_spark_path: output_spark_path.into(),
        output_spark_fill: output_spark_fill.into(),
        ring_track: ring_track.into(),
        ring_path: ring_path.into(),
    });

    let donut_total = view
        .models
        .iter()
        .take(MODEL_DONUT_LIMIT)
        .map(|row| row.share_fraction.max(0.0))
        .sum::<f32>();
    let positive_donut_segments = view
        .models
        .iter()
        .take(MODEL_DONUT_LIMIT)
        .filter(|row| row.share_fraction > 0.0)
        .count();
    let segment_gap = if positive_donut_segments > 1 {
        1.8 / (2.0 * std::f32::consts::PI * 36.0) * 360.0
    } else {
        0.0
    };
    let first_share = view
        .models
        .first()
        .map_or(0.0, |row| row.share_fraction.max(0.0));
    let mut donut_cursor = -90.0_f32;
    let models = view
        .models
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let swatch = rgb(MODEL_PALETTE[index % MODEL_PALETTE.len()]);
            let donut_path =
                if index < MODEL_DONUT_LIMIT && donut_total > 0.0 && row.share_fraction > 0.0 {
                    let raw_sweep = row.share_fraction.max(0.0) / donut_total * 360.0;
                    let start = donut_cursor;
                    donut_cursor += raw_sweep;
                    donut_sector_path(
                        50.0,
                        50.0,
                        43.0,
                        29.0,
                        start,
                        (raw_sweep - segment_gap).max(0.0),
                    )
                } else {
                    String::new()
                };
            ModelRowData {
                key: row.key.as_str().into(),
                name: row.name.as_str().into(),
                provider: row.provider.as_str().into(),
                accessible_title: row.accessible_title.as_str().into(),
                display_value: row.total_full.as_str().into(),
                total_compact: row.total_compact.as_str().into(),
                total_full: row.total_full.as_str().into(),
                cost: row.cost.as_str().into(),
                share_label: row.share_label.as_str().into(),
                share_fraction: row.share_fraction,
                bar_fraction: if first_share > 0.0 {
                    (row.share_fraction / first_share).clamp(0.0, 1.0)
                } else {
                    0.0
                },
                swatch,
                donut_path: donut_path.into(),
            }
        })
        .collect::<Vec<_>>();
    window.set_model_rows(ModelRc::new(VecModel::from(models)));

    let project_rows = view.optional_cards.projects.rows.as_slice();
    let project_donut_total = project_rows
        .iter()
        .take(MODEL_DONUT_LIMIT)
        .map(|row| row.share_fraction.max(0.0))
        .sum::<f32>();
    let positive_project_segments = project_rows
        .iter()
        .take(MODEL_DONUT_LIMIT)
        .filter(|row| row.share_fraction > 0.0)
        .count();
    let project_segment_gap = if positive_project_segments > 1 {
        1.8 / (2.0 * std::f32::consts::PI * 36.0) * 360.0
    } else {
        0.0
    };
    let mut project_donut_cursor = -90.0_f32;
    let projects = project_rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let swatch = rgb(MODEL_PALETTE[index % MODEL_PALETTE.len()]);
            let donut_path = if index < MODEL_DONUT_LIMIT
                && project_donut_total > 0.0
                && row.share_fraction > 0.0
            {
                let raw_sweep = row.share_fraction.max(0.0) / project_donut_total * 360.0;
                let start = project_donut_cursor;
                project_donut_cursor += raw_sweep;
                donut_sector_path(
                    50.0,
                    50.0,
                    43.0,
                    29.0,
                    start,
                    (raw_sweep - project_segment_gap).max(0.0),
                )
            } else {
                String::new()
            };
            let full = if row.tokens_full.is_empty() {
                row.value.as_str()
            } else {
                row.tokens_full.as_str()
            };
            let display_value = full;
            ModelRowData {
                key: row.key.as_str().into(),
                name: row.label.as_str().into(),
                provider: SharedString::default(),
                accessible_title: format!("{} · {}", row.label, row.detail).into(),
                display_value: display_value.into(),
                total_compact: row.tokens_compact.as_str().into(),
                total_full: full.into(),
                cost: SharedString::default(),
                share_label: row.share.as_str().into(),
                share_fraction: row.share_fraction,
                bar_fraction: row.bar,
                swatch,
                donut_path: donut_path.into(),
            }
        })
        .collect::<Vec<_>>();
    window.set_project_rows(ModelRc::new(VecModel::from(projects)));

    let sessions = view
        .sessions
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let (badge, badge_color, badge_bg, badge_border) = tool_badge(&row.tool);
            SessionRowData {
                session_id: row.session_id.as_str().into(),
                name: row.name.as_str().into(),
                tool: row.tool.as_str().into(),
                meta: row.meta.as_str().into(),
                rank_label: format!("{:02}", index + 1).into(),
                badge: badge.into(),
                badge_color: rgb(badge_color),
                badge_bg: rgb(badge_bg),
                badge_border: rgb(badge_border),
                tokens_display: display_number(&row.tokens_full, &row.tokens_compact),
                tokens_compact: row.tokens_compact.as_str().into(),
                tokens_full: row.tokens_full.as_str().into(),
                status: row.status.as_str().into(),
                status_kind: row.status_kind,
                speed: row.speed.as_str().into(),
                rate_label: row.rate_label.as_str().into(),
                responses: row.responses.as_str().into(),
            }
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
    theme.set_font_family(settings.family.into());
    theme.set_mono_family("Cascadia Code".into());

    let palette = if settings.dark {
        [
            0x0b0d11, 0x101319, 0x151921, 0x212734, 0x1b202b, 0x232732, 0x2d3240, 0xf3f5f8,
            0xa2abb8, 0x7c8795, 0x8e99f3, 0x5e6ad2, 0x20263c, 0xffffff, 0x34d399, 0x14342d,
            0x256b57, 0xa78bfa, 0xf5b851, 0x3d2e17, 0xf87171, 0x3b1f22, 0x242a36, 0x2d3443,
            0x252a35,
        ]
    } else {
        [
            0xf6f7f9, 0xeff1f5, 0xffffff, 0xffffff, 0xfafbfd, 0xe1e5ec, 0xc6cedb, 0x0f172a,
            0x526071, 0x7c8795, 0x4f5bd5, 0x424ec0, 0xeef0fc, 0xffffff, 0x047857, 0xe8f5ef,
            0xb7dfce, 0x6d28d9, 0xb45309, 0xfff4e5, 0xb91c1c, 0xfdecec, 0xe7ebf0, 0xf1f4f8,
            0xe8ecf2,
        ]
    };
    theme.set_brand_border(if settings.dark {
        slint::Color::from_argb_u8(82, 117, 129, 245)
    } else {
        slint::Color::from_argb_u8(66, 79, 91, 213)
    });
    theme.set_text_secondary(rgb(if settings.dark { 0xa2abb8 } else { 0x334155 }));
    theme.set_aggregate_soft(if settings.dark {
        slint::Color::from_argb_u8(36, 139, 92, 246)
    } else {
        slint::Color::from_argb_u8(26, 109, 40, 217)
    });
    theme.set_aggregate_border(if settings.dark {
        slint::Color::from_argb_u8(64, 139, 92, 246)
    } else {
        slint::Color::from_argb_u8(61, 109, 40, 217)
    });
    theme.set_quota(rgb(if settings.dark { 0x38bdf8 } else { 0x0369a1 }));
    theme.set_quota_soft(if settings.dark {
        slint::Color::from_argb_u8(36, 14, 165, 233)
    } else {
        rgb(0xe0f2fe)
    });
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
    theme.set_success_border(rgb(palette[16]));
    theme.set_aggregate(rgb(palette[17]));
    theme.set_warning(rgb(palette[18]));
    theme.set_warning_soft(rgb(palette[19]));
    theme.set_danger(rgb(palette[20]));
    theme.set_danger_soft(rgb(palette[21]));
    theme.set_skeleton(rgb(palette[22]));
    theme.set_skeleton_shine(rgb(palette[23]));
    theme.set_grid(rgb(palette[24]));
    crate::widgets::notify_theme_changed();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titled_card(title: &str) -> SupportCardView {
        SupportCardView {
            title: title.to_owned(),
            ..Default::default()
        }
    }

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

    #[test]
    fn sparklines_accept_short_and_empty_date_ranges() {
        for length in [0, 1, 2, 7, 14, 23, 24, 30, 93, 287] {
            let daily = (0..length).collect::<Vec<u64>>();
            let (line, area) = sparkline_paths(&daily);
            assert!(line.starts_with("M 0.0"));
            assert!(line.contains("84.0"));
            assert!(!line.contains("NaN"));
            assert!(area.starts_with(&line));
            assert!(area.ends_with(" Z"));
        }
    }

    #[test]
    fn layout_heights_reserve_rows_and_follow_font_scale() {
        let one_row = arrange_card_height(CardId::Models, 1, 300.0, 1.0, true, false, false, None);
        let five_rows =
            arrange_card_height(CardId::Models, 5, 300.0, 1.0, true, false, false, None);
        let ten_rows =
            arrange_card_height(CardId::Models, 10, 300.0, 1.0, true, false, false, None);
        let scaled_rows =
            arrange_card_height(CardId::Models, 5, 300.0, 1.16, true, false, false, None);
        assert_eq!(one_row, 236.0);
        assert_eq!(five_rows, 236.0);
        assert!(ten_rows - five_rows >= 5.0 * 29.0);
        assert!(scaled_rows > five_rows);

        let editing_models =
            arrange_card_height(CardId::Models, 5, 450.0, 1.0, true, true, false, None);
        assert_eq!(editing_models, five_rows + 96.0);

        let compact_metrics =
            arrange_card_height(CardId::Metrics, 5, 700.0, 1.0, true, false, false, None);
        let wide_metrics =
            arrange_card_height(CardId::Metrics, 5, 900.0, 1.0, true, false, false, None);
        assert_eq!(compact_metrics, 206.0);
        assert_eq!(wide_metrics, 98.0);
        let wide_metrics_edit =
            arrange_card_height(CardId::Metrics, 5, 900.0, 1.0, true, true, false, None);
        assert_eq!(wide_metrics_edit, wide_metrics + 44.0);

        let normal_trend =
            arrange_card_height(CardId::Trend, 5, 600.0, 1.0, true, false, false, None);
        let curve_editing_trend =
            arrange_card_height(CardId::Trend, 5, 600.0, 1.0, true, true, false, None);
        let heatmap_editing_trend =
            arrange_card_height(CardId::Trend, 5, 600.0, 1.0, true, true, true, None);
        assert_eq!(normal_trend, 236.0);
        assert_eq!(curve_editing_trend, 236.0 + 108.0 + 68.0);
        assert_eq!(heatmap_editing_trend, 236.0 + 212.0 + 68.0);
    }

    #[test]
    fn support_cards_reserve_configured_rows_without_hiding_fixed_rows() {
        let mut tools = titled_card("工具用量分布");
        tools.rows.push(crate::optional_cards::CardRowView {
            label: "Codex".into(),
            value: "10".into(),
            ..Default::default()
        });
        let mut activity = titled_card("日均与峰值统计");
        activity.rows = (0..14)
            .map(|index| crate::optional_cards::CardRowView {
                label: format!("12-{:02}", index + 1),
                ..Default::default()
            })
            .collect();
        let optional = OptionalCardsView {
            tools: tools.clone(),
            activity,
            ..Default::default()
        };

        let one = support_card_height(CardId::Tools, 1, 1.0, 18.0, Some(&optional));
        let five = support_card_height(CardId::Tools, 5, 1.0, 18.0, Some(&optional));

        let mut tools_with_overflow = tools.clone();
        tools_with_overflow
            .rows
            .extend((1..6).map(|index| crate::optional_cards::CardRowView {
                label: format!("工具 {index}"),
                ..Default::default()
            }));
        let overflow_optional = OptionalCardsView {
            tools: tools_with_overflow,
            ..Default::default()
        };
        let five_with_overflow =
            support_card_height(CardId::Tools, 5, 1.0, 18.0, Some(&overflow_optional));

        assert!(five - one >= 4.0 * (42.0 + 4.0));
        assert_eq!(five_with_overflow - five, 4.0 + 14.0);
        assert_eq!(
            rendered_row_limit(CardId::Tools, 5, Some(&overflow_optional)),
            5
        );
        assert_eq!(rendered_row_limit(CardId::Activity, 5, Some(&optional)), 14);
        assert!(
            support_card_height(CardId::Activity, 5, 1.0, 18.0, Some(&optional))
                > support_card_height(CardId::Tools, 5, 1.0, 18.0, Some(&optional))
        );
    }

    #[test]
    fn reorder_pointer_tracks_content_when_negative_viewport_scrolls() {
        assert_eq!(
            reorder_pointer_after_scroll((24.0, 350.0), -100.0),
            (24.0, 450.0)
        );
        assert_eq!(
            reorder_pointer_after_scroll((24.0, 450.0), 100.0),
            (24.0, 350.0)
        );
        assert_eq!(
            reorder_pointer_after_scroll((24.0, 350.0), 0.0),
            (24.0, 350.0)
        );
    }

    #[test]
    fn layout_cancel_restores_chart_tooltip_and_layout_snapshot_together() {
        let saved = Preferences::default();
        let mut current = saved.clone();
        let mut edit = LayoutEditSession::begin(&saved.layout);
        edit.draft_mut().set_gap(22);
        edit.draft_mut().set_card_rows(CardId::Models, 8);
        current.layout = edit.draft().clone();
        current.heatmap.range = crate::trend::HeatmapRangeMode::Weeks12;
        current.heatmap.color_scheme = crate::trend::HeatmapColorScheme::Cyan;
        current.tooltip_fields = vec![TooltipField::Cost];

        restore_after_layout_cancel(&mut current, Some(saved.clone()), edit.cancel());
        assert_eq!(current, saved);
    }

    #[test]
    fn every_optional_card_maps_to_a_support_model() {
        let optional = OptionalCardsView {
            integrity: titled_card("integrity"),
            tools: titled_card("tools"),
            projects: titled_card("projects"),
            quotas: titled_card("quotas"),
            cost: titled_card("cost"),
            efficiency: titled_card("efficiency"),
            devices: titled_card("devices"),
            activity: titled_card("activity"),
            resets: titled_card("resets"),
            budget: titled_card("budget"),
            subscription_roi: titled_card("subscription_roi"),
        };
        for id in [
            CardId::Integrity,
            CardId::Tools,
            CardId::Projects,
            CardId::Quotas,
            CardId::Cost,
            CardId::Efficiency,
            CardId::Devices,
            CardId::Activity,
            CardId::Resets,
            CardId::Budget,
            CardId::SubscriptionRoi,
        ] {
            assert_eq!(
                optional_support_card(id, Some(&optional))
                    .expect("optional card mapping")
                    .title,
                id.id()
            );
        }
        for id in [
            CardId::Metrics,
            CardId::Trend,
            CardId::Models,
            CardId::Sessions,
            CardId::Sources,
        ] {
            assert!(optional_support_card(id, Some(&optional)).is_none());
        }
    }

    #[test]
    fn support_model_preserves_facts_rows_and_status() {
        let mut view = titled_card("额度");
        view.badge = "最新".into();
        view.hero_label = "剩余".into();
        view.hero = "42%".into();
        view.facts.push(crate::optional_cards::CardFactView {
            label: "范围".into(),
            value: "全部".into(),
        });
        view.rows.push(crate::optional_cards::CardRowView {
            label: "Codex".into(),
            detail: "5 小时".into(),
            value: "42%".into(),
            share: "42%".into(),
            bar: 0.42,
            status: "预警".into(),
            status_kind: 2,
            ..Default::default()
        });

        let data = support_card_data(CardId::Quotas, Some(&view), "fallback");
        assert_eq!(data.title, "额度");
        assert_eq!(data.badge, "最新");
        assert_eq!(data.action_target, "refresh-quota");
        assert_eq!(data.facts.row_count(), 1);
        assert_eq!(data.rows.row_count(), 1);
        let row = data.rows.row_data(0).expect("row data");
        assert_eq!(row.label, "Codex");
        assert_eq!(row.status_kind, 2);
        assert!((row.bar - 0.42).abs() < 0.001);

        let loading = support_card_data(CardId::Tools, None, "工具用量");
        assert_eq!(loading.title, "工具用量");
        assert!(loading.empty_text.contains("加载"));
    }
}
