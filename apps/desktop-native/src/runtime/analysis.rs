use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use chrono::Local;
use copypasta::{ClipboardContext, ClipboardProvider};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use tokenscope_local_store::{DashboardSnapshot, SessionFilterOptions};

use super::{CurrentData, RuntimeState};
use crate::data::{DataMode, RangeSelection, SupplementalData};
use crate::format::DisplayCurrency;
use crate::projection::DeviceScope;
use crate::report::{save_download, Report};
use crate::view_model::OverviewViewModel;
use crate::{
    Analysis, AppWindow, Fact, Navigation, Page, PageInfo, PrecisionPill, SessionDetailData,
    SessionModelDetail,
};
use worker::{Filters, Queries};

mod rankings;
mod sessions;
pub(in crate::runtime) mod status;
mod worker;

pub(super) fn model<Item: Clone + 'static>(rows: Vec<Item>) -> ModelRc<Item> {
    ModelRc::new(VecModel::from(rows))
}

fn strings(values: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    model(values.into_iter().map(Into::into).collect())
}

pub(super) fn fact(
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    note: impl Into<SharedString>,
) -> Fact {
    Fact {
        label: label.into(),
        value: value.into(),
        note: note.into(),
    }
}

fn int(value: usize) -> i32 {
    value.min(i32::MAX as usize) as i32
}

#[derive(Default)]
pub(super) struct Table {
    search: String,
    sort: i32,
    ascending: bool,
    pub(super) page: usize,
    pub(super) size: usize,
}

impl Table {
    pub(super) fn new(size: usize) -> Self {
        Self {
            page: 1,
            size,
            ..Self::default()
        }
    }

    pub(super) fn bounds(&mut self, total: usize) -> PageInfo {
        let pages = total.div_ceil(self.size).max(1);
        self.page = self.page.clamp(1, pages);
        let offset = self.offset();
        PageInfo {
            offset: int(offset),
            count: int((total - offset).min(self.size)),
            size: int(self.size),
            total: int(total),
            page: int(self.page),
            pages: int(pages),
        }
    }

    fn offset(&self) -> usize {
        self.page.saturating_sub(1).saturating_mul(self.size)
    }

    pub(super) fn select_size(&mut self, value: usize, options: &[usize]) {
        if options.contains(&value) {
            self.size = value;
            self.page = 1;
        }
    }
}

#[derive(Default)]
struct Details {
    key: String,
    label: String,
    name: String,
    identifier: String,
    items: Vec<Fact>,
    filter: Option<Filters>,
    session: Option<SessionDetailData>,
}

struct Context<'view> {
    snapshot: &'view DashboardSnapshot,
    supplemental: &'view SupplementalData,
    selection: &'view RangeSelection,
    mode: &'view DataMode,
    scope: &'view DeviceScope,
    view: &'view OverviewViewModel,
    currency: DisplayCurrency,
    privacy: bool,
    now: i64,
}

pub(super) struct AnalysisState {
    models: Table,
    projects: Table,
    tools: Table,
    sessions: Table,
    activity: Table,
    filters: Filters,
    options: SessionFilterOptions,
    queries: Queries,
    report: Option<Report>,
    details: Vec<Details>,
    pub(super) session_targets: std::collections::BTreeMap<String, super::history::Target>,
    focus: Option<String>,
    linked: Option<Filters>,
    search_due: Option<Instant>,
    last_tick: Instant,
}

impl Default for AnalysisState {
    fn default() -> Self {
        Self {
            models: Table::new(4),
            projects: Table::new(12),
            tools: Table::new(12),
            sessions: Table::new(7),
            activity: Table::new(4),
            filters: Filters::default(),
            options: SessionFilterOptions::default(),
            queries: Queries::default(),
            report: None,
            details: Vec::new(),
            session_targets: Default::default(),
            focus: None,
            linked: None,
            search_due: None,
            last_tick: Instant::now(),
        }
    }
}

impl AnalysisState {
    fn table(&mut self, page: Page) -> Option<&mut Table> {
        match page {
            Page::Models => Some(&mut self.models),
            Page::Projects => Some(&mut self.projects),
            Page::Tools => Some(&mut self.tools),
            Page::Sessions => Some(&mut self.sessions),
            _ => None,
        }
    }

    fn change(&mut self, page: Page, action: &str, value: i32) {
        let index = value.max(0) as usize;
        match action {
            "secondary" => self.activity.page = index.max(1),
            "secondary-size" => self.activity.select_size(index, &[4, 8, 15, 30]),
            "tool" | "model" | "project" | "clear" if page == Page::Sessions => {
                let option = |values: &[tokenscope_local_store::SessionFilterOption]| {
                    index
                        .checked_sub(1)
                        .and_then(|position| values.get(position))
                        .map(|option| option.key.clone())
                        .unwrap_or_default()
                };
                match action {
                    "tool" => self.filters.tool = option(&self.options.tools),
                    "model" => self.filters.model = option(&self.options.models),
                    "project" => self.filters.project = option(&self.options.projects),
                    _ => {
                        self.filters = Filters::default();
                        self.sessions.search.clear();
                    }
                }
                self.sessions.page = 1;
            }
            _ => {
                let Some(table) = self.table(page) else {
                    return;
                };
                match action {
                    "page" => table.page = index.max(1),
                    "size" => table.select_size(
                        index,
                        match page {
                            Page::Sessions => &[7, 10, 15, 20, 50, 100],
                            Page::Models => &[4, 8, 15, 30],
                            _ => &[12, 20, 30, 50],
                        },
                    ),
                    "sort" if page == Page::Sessions && (0..=4).contains(&value) => {
                        table.ascending = table.sort == value && !table.ascending;
                        table.sort = value;
                    }
                    "sort" if (0..=1).contains(&value) => {
                        table.sort = value;
                        table.page = 1;
                    }
                    _ => {}
                }
            }
        }
    }

    fn show(&mut self, page: Page, context: &Context<'_>, ui: &Analysis<'_>) -> Result<(), String> {
        self.details.clear();
        self.session_targets.clear();
        self.report = None;
        ui.set_pending(false);
        ui.set_message("暂无记录".into());
        ui.set_empty("当前范围没有匹配的数据".into());
        ui.set_summary(ModelRc::default());
        ui.set_extra(ModelRc::default());
        if let Some(table) = self.table(page) {
            ui.set_query(table.search.as_str().into());
            ui.set_sort(table.sort);
            ui.set_ascending(table.ascending);
        }
        match page {
            Page::Projects | Page::Models | Page::Tools => self.rankings(page, context, ui)?,
            Page::Sessions => self.session_page(context, ui)?,
            Page::Quota => status::quotas(context, ui),
            Page::Devices => status::devices(context, ui),
            _ => {}
        }
        if !ui.get_pending() || page != Page::Sessions {
            if let Some(key) = self.focus.take() {
                if let Some(detail) = self.details.iter().find(|detail| detail.key == key) {
                    ui.set_detail_name(detail.name.as_str().into());
                    ui.set_detail_label(detail.label.as_str().into());
                    ui.set_detail_key(detail.identifier.as_str().into());
                    ui.set_detail_items(model(detail.items.clone()));
                    ui.set_session_detail(detail.session.clone().unwrap_or_default());
                    self.linked.clone_from(&detail.filter);
                    ui.set_detail_action(
                        if self.linked.is_some() {
                            "查看关联会话"
                        } else {
                            ""
                        }
                        .into(),
                    );
                    ui.set_details(true);
                } else {
                    return Err("当前范围内未找到该条目".into());
                }
            }
        }
        Ok(())
    }
}

pub(super) fn install(window: &AppWindow, state: &Rc<RefCell<RuntimeState>>) {
    {
        let mut st = state.borrow_mut();
        let ap = st.preferences.analysis.clone();
        st.analysis.models.size = ap.models_size;
        st.analysis.projects.size = ap.projects_size;
        st.analysis.tools.size = ap.tools_size;
        st.analysis.sessions.size = ap.sessions_size;
        st.analysis.activity.size = ap.activity_size;
    }
    let ui = window.global::<Analysis>();
    let weak = window.as_weak();
    let shared = Rc::clone(state);
    window.global::<Navigation>().on_inspect(move |page, key| {
        let Some(window) = weak.upgrade() else { return };
        let mut state = shared.borrow_mut();
        if state.layout_editing {
            return;
        }
        let current = window.global::<Navigation>().get_current().id;
        if current != page {
            if let Some(table) = state.analysis.table(page) {
                table.page = 1;
                table.search.clear();
            }
            if page == Page::Sessions {
                state.analysis.filters = Filters::default();
                let position = state
                    .view
                    .as_ref()
                    .and_then(|view| {
                        view.sessions
                            .iter()
                            .position(|item| item.session_id == key.as_str())
                    })
                    .unwrap_or(0);
                state.analysis.sessions.page = position / state.analysis.sessions.size + 1;
            }
        }
        state.analysis.focus = Some(key.to_string());
        state.navigate(&window, page);
    });
    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_change(move |action, value| {
        let Some(window) = weak.upgrade() else { return };
        let mut state = shared.borrow_mut();
        let page = window.global::<Navigation>().get_current().id;
        state.analysis.search_due = None;
        state.analysis.change(page, action.as_str(), value);
        if matches!(action.as_str(), "size" | "secondary-size") {
            state.preferences.analysis.models_size = state.analysis.models.size;
            state.preferences.analysis.projects_size = state.analysis.projects.size;
            state.preferences.analysis.tools_size = state.analysis.tools.size;
            state.preferences.analysis.sessions_size = state.analysis.sessions.size;
            state.preferences.analysis.activity_size = state.analysis.activity.size;
            state.persist_preferences(&window);
        }
        state.populate_page(&window);
    });
    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_search(move |query| {
        let Some(window) = weak.upgrade() else { return };
        let page = window.global::<Navigation>().get_current().id;
        let mut state = shared.borrow_mut();
        if let Some(table) = state.analysis.table(page) {
            table.search = query
                .chars()
                .filter(|character| !character.is_control())
                .take(120)
                .collect();
            table.page = 1;
        }
        state.analysis.activity.page = 1;
        if page == Page::Sessions && !query.is_empty() && !matches!(state.mode, DataMode::Demo) {
            state.analysis.search_due = Some(Instant::now() + Duration::from_millis(180));
            window.global::<Analysis>().set_pending(true);
            state.analysis.report = None;
        } else {
            state.analysis.search_due = None;
            state.populate_page(&window);
        }
    });
    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_command(move |action, value| {
        let Some(window) = weak.upgrade() else { return };
        let mut state = shared.borrow_mut();
        match action.as_str() {
            "scope" => {
                state.select_device(&window, value.as_str());
                state.navigate(&window, Page::Overview);
            }
            "detail" => {
                if let Some(filters) = state.analysis.linked.take() {
                    state.analysis.filters = filters;
                    state.analysis.sessions.page = 1;
                    state.analysis.sessions.search.clear();
                    state.navigate(&window, Page::Sessions);
                }
            }
            "copy" => state.notify(&window, copy_text(value.to_string())),
            "all-dates" => {
                state.analysis.filters = Filters::default();
                state.analysis.sessions.search.clear();
                state.analysis.sessions.page = 1;
                state.request_preset(&window, "all");
            }
            _ => {}
        }
    });
}

pub(super) fn copy_text(value: String) -> Result<String, String> {
    if value.is_empty() {
        return Err("没有可复制的内容".into());
    }
    ClipboardContext::new()
        .and_then(|mut clipboard| clipboard.set_contents(value))
        .map(|_| "已复制到剪贴板".to_owned())
        .map_err(|_| "无法写入剪贴板".to_owned())
}

impl RuntimeState {
    pub(super) fn notify(&self, window: &AppWindow, result: Result<String, String>) {
        match result {
            Ok(message) => self.show_toast(window, &message, 0),
            Err(message) => self.show_toast(window, &message, 2),
        }
    }

    pub(super) fn invalidate_analysis(&mut self, window: &AppWindow, reset_pages: bool) {
        self.analysis.queries.invalidate();
        self.analysis.focus = None;
        self.analysis.report = None;
        self.analysis.details.clear();
        self.analysis.session_targets.clear();
        self.analysis.linked = None;
        self.analysis.search_due = None;
        window.global::<Analysis>().set_details(false);
        if reset_pages {
            self.analysis.models.page = 1;
            self.analysis.activity.page = 1;
            self.analysis.sessions.page = 1;
            self.analysis.projects.page = 1;
            self.analysis.tools.page = 1;
        }
    }

    pub(super) fn reset_private_filters(&mut self, window: &AppWindow) {
        self.history.close(window);
        self.invalidate_analysis(window, true);
        self.analysis.sessions.search.clear();
        self.analysis.projects.search.clear();
        self.analysis.filters = Filters::default();
        let ui = window.global::<Analysis>();
        ui.set_detail_items(ModelRc::default());
        ui.set_detail_key(Default::default());
        ui.set_detail_name(Default::default());
        ui.set_session_detail(SessionDetailData::default());
        ui.set_rows(ModelRc::default());
        ui.set_sessions(ModelRc::default());
        ui.set_projects(ModelRc::default());
        ui.set_query(Default::default());
    }

    pub(super) fn drain_analysis(&mut self, window: &AppWindow) {
        let page = window.global::<Navigation>().get_current().id;
        let due = self
            .analysis
            .search_due
            .is_some_and(|when| Instant::now() >= when);
        if due {
            self.analysis.search_due = None;
        }
        let refresh = match page {
            Page::Quota => self.analysis.last_tick.elapsed() >= Duration::from_secs(1),
            Page::Sessions => self.analysis.last_tick.elapsed() >= Duration::from_secs(30),
            _ => false,
        };
        if refresh {
            self.analysis.last_tick = Instant::now();
        }
        if (self.analysis.queries.poll() || due || refresh) && self.analysis.search_due.is_none() {
            self.populate_page(window);
        }
    }

    pub(super) fn populate_page(&mut self, window: &AppWindow) {
        let page = window.global::<Navigation>().get_current().id;
        if page == Page::Settings {
            self.diagnostics(window);
        }
        if !matches!(
            page,
            Page::Models
                | Page::Projects
                | Page::Sessions
                | Page::Quota
                | Page::Tools
                | Page::Devices
        ) {
            self.analysis.focus = None;
            return;
        }
        let Some(CurrentData { data, selection }) = self
            .current
            .as_ref()
            .filter(|current| current.selection == self.selection)
        else {
            return;
        };
        let Some(view) = &self.view else { return };
        let supplemental = data
            .supplemental
            .with_speed_mode(self.preferences.display.wait_inclusive);
        let context = Context {
            snapshot: &data.snapshot,
            supplemental: &supplemental,
            selection,
            mode: &self.mode,
            scope: &self.scope,
            view,
            currency: self.settings.display_currency(),
            privacy: self.preferences.display.privacy,
            now: Local::now().timestamp_millis(),
        };
        let ui = window.global::<Analysis>();
        if page == Page::Devices {
            let sync_ui = window.global::<crate::SyncUi>();
            status::refresh_remote_drilldown(
                context.snapshot,
                sync_ui.get_remote_device_index(),
                &sync_ui,
            );
        }
        if let Err(error) = self.analysis.show(page, &context, &ui) {
            ui.set_pending(false);
            if self.analysis.report.is_none() {
                ui.set_paging(PageInfo::default());
                ui.set_rows(ModelRc::default());
                ui.set_sessions(ModelRc::default());
                ui.set_activity(ModelRc::default());
                ui.set_empty("读取失败，请刷新重试".into());
            }
            self.show_toast(
                window,
                if context.privacy {
                    "加载明细失败，请刷新重试"
                } else {
                    &error
                },
                2,
            );
        }
    }

    pub(super) fn export_report(&self, window: &AppWindow, format: &str) {
        window.set_export_open(false);
        let result = (|| {
            let view = self
                .view
                .as_ref()
                .filter(|_| window.get_has_data())
                .ok_or("数据尚未就绪")?;
            let page = window.global::<Navigation>().get_current().id;
            let overview;
            let report = if page == Page::Overview {
                overview = Report::overview(view);
                &overview
            } else if matches!(page, Page::Sessions | Page::Models | Page::Projects) {
                self.analysis.report.as_ref().ok_or("请等待分析完成")?
            } else {
                return Err("当前页面不支持导出".into());
            };
            let privacy = self.preferences.display.privacy;
            let content = report.serialize(
                format,
                self.selection.api_range(),
                view,
                self.settings.display_currency(),
                privacy,
            )?;
            if format == "copy" {
                return copy_text(content);
            }
            let saved =
                save_download(report.kind, format, content.as_bytes()).map_err(|error| {
                    if privacy {
                        "保存失败，请检查下载目录权限".to_owned()
                    } else {
                        error
                    }
                })?;
            Ok(if privacy {
                "报告已脱敏并保存".to_owned()
            } else {
                format!("报告已保存至 {}", saved.display())
            })
        })();
        self.notify(window, result);
    }
}
