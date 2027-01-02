use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;

use slint::{ComponentHandle, ModelRc, VecModel};
use tokenscope_config::agent_customizations::CustomizationId;

use super::analysis::copy_text;
use super::jobs::{receive, spawn, Job};
use super::RuntimeState;
use crate::data::DataMode;
use crate::toolbox::{self, skills as ops, Request, Response};
use crate::{
    AppWindow, SkillAssetRow, SkillCandidateRow, SkillCardRow, SkillDeployRow, SkillPresetRow,
    SkillTrashRow, SkillsUi,
};

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn normalize_lines(value: &str) -> String {
    value.replace("\r\n", "\n").replace('\r', "\n")
}

enum BatchEvent {
    Item {
        key: String,
        name: String,
        result: Result<ops::SummaryDto, String>,
    },
    Done {
        cancelled: bool,
    },
}

#[derive(Default)]
pub(super) struct SkillsState {
    workspace: toolbox::Workspace,
    job: Job<Response>,
    items: Vec<ops::SkillDto>,
    installed_providers: Vec<String>,
    updates: HashMap<String, (String, String)>,
    candidates: Vec<ops::CandidateDto>,
    loaded: bool,
    detail_key: Option<String>,
    detail_original: Option<String>,
    detail_dirty: bool,
    removal_key: String,
    removal_paths: Vec<String>,
    manifest_json: String,
    batch_rx: Option<mpsc::Receiver<BatchEvent>>,
    batch_cancel: Option<Arc<AtomicBool>>,
    batch_total: usize,
    batch_done: usize,
    batch_ok: usize,
    batch_fail: usize,
    batch_errors: Vec<String>,
    batch_failed_keys: Vec<String>,
}

impl SkillsState {
    pub(super) fn reset(&mut self, window: &AppWindow, mode: &DataMode) {
        self.job = None;
        self.items.clear();
        self.installed_providers.clear();
        self.updates.clear();
        self.candidates.clear();
        self.loaded = false;
        self.detail_key = None;
        self.detail_original = None;
        self.detail_dirty = false;
        self.removal_key.clear();
        self.removal_paths.clear();
        self.manifest_json.clear();
        if let Some(cancel) = self.batch_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.batch_rx = None;
        self.batch_total = 0;
        self.batch_done = 0;
        self.batch_ok = 0;
        self.batch_fail = 0;
        self.batch_errors.clear();
        self.batch_failed_keys.clear();
        let ui = window.global::<SkillsUi>();
        ui.set_batch_running(false);
        ui.set_batch_total(0);
        ui.set_batch_done(0);
        ui.set_batch_ok(0);
        ui.set_batch_fail(0);
        ui.set_batch_has_failed(false);
        ui.set_menu_open(false);
        ui.set_batch_status(Default::default());
        ui.set_batch_errors(Default::default());
        ui.set_available(!matches!(mode, DataMode::ReadOnly(_)));
        ui.set_demo(matches!(mode, DataMode::Demo));
        ui.set_busy(false);
        ui.set_loaded(false);
        ui.set_notice(Default::default());
        ui.set_error(Default::default());
        ui.set_panel(Default::default());
        ui.set_detail_open(false);
        ui.set_rows(Default::default());
        ui.set_total_count(0);
        ui.set_enabled_count(0);
    }

    fn dispatch(&mut self, ui: &SkillsUi<'_>, mode: &DataMode, action: ops::Action) {
        if self.job.is_some() {
            return;
        }
        ui.set_error(Default::default());
        ui.set_notice(Default::default());
        let workspace = self.workspace.clone();
        let mode = mode.clone();
        match spawn(move || workspace.run(&mode, Request::Skills(action))) {
            Ok(job) => {
                self.job = Some(job);
                ui.set_busy(true);
            }
            Err(error) => ui.set_error(error.into()),
        }
    }

    fn render_list(&self, ui: &SkillsUi<'_>) {
        let query = ui.get_search().trim().to_lowercase();
        let status = ui.get_status_filter();
        let source = ui.get_source_filter();
        let provider_filter = ui.get_provider_filter();
        let show_builtin = ui.get_show_builtin();

        let total = self
            .items
            .iter()
            .filter(|i| show_builtin || !i.builtin)
            .count();
        let enabled_total = self
            .items
            .iter()
            .filter(|i| (show_builtin || !i.builtin) && i.enabled)
            .count();

        let provider_key = match provider_filter {
            1 => Some("codex"),
            2 => Some("claude"),
            3 => Some("antigravity"),
            4 => Some("pi"),
            5 => Some("deepseek"),
            _ => None,
        };

        let mut rows: Vec<SkillCardRow> = self
            .items
            .iter()
            .filter(|item| {
                if !show_builtin && item.builtin {
                    return false;
                }
                if status == 1 && !item.enabled {
                    return false;
                }
                if status == 2 && item.enabled {
                    return false;
                }
                if source == 1 && item.source.source_type != "git" {
                    return false;
                }
                if source == 2 && item.source.source_type != "local" {
                    return false;
                }
                if source == 3 && !item.builtin {
                    return false;
                }
                if let Some(p) = provider_key {
                    if !item
                        .deployments
                        .iter()
                        .any(|d| d.provider == p && d.enabled)
                    {
                        return false;
                    }
                }
                if !query.is_empty() {
                    let hay_name = item.name.to_lowercase();
                    let hay_desc = item.description.to_lowercase();
                    let hay_brief = item
                        .summary
                        .as_ref()
                        .map(|s| s.brief.to_lowercase())
                        .unwrap_or_default();
                    let hay_tags = item.tags.join(" ").to_lowercase();
                    if !hay_name.contains(&query)
                        && !hay_desc.contains(&query)
                        && !hay_brief.contains(&query)
                        && !hay_tags.contains(&query)
                    {
                        return false;
                    }
                }
                true
            })
            .map(|item| {
                let is_on = |p: &str| {
                    item.deployments
                        .iter()
                        .any(|d| d.provider == p && d.enabled)
                };
                let summary = item
                    .summary
                    .as_ref()
                    .map(|s| s.brief.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(item.description.as_str());
                let (update_status, update_detail) =
                    self.updates.get(&item.key).cloned().unwrap_or_default();
                SkillCardRow {
                    key: item.key.as_str().into(),
                    name: item.name.as_str().into(),
                    summary: if summary.is_empty() {
                        "暂无描述"
                    } else {
                        summary
                    }
                    .into(),
                    source_group: item.source.source_group.as_str().into(),
                    source_type: item.source.source_type.as_str().into(),
                    token_label: format!("~{} tok", item.total_tokens).into(),
                    enabled: item.enabled,
                    builtin: item.builtin,
                    editable: item.editable,
                    linked: item.linked,
                    has_diag: item.diagnostics_count > 0,
                    diag_text: item.diagnostics_text.as_str().into(),
                    update_status: update_status.into(),
                    update_detail: update_detail.into(),
                    version: item.version.as_deref().unwrap_or_default().into(),
                    codex: is_on("codex"),
                    claude: is_on("claude"),
                    antigravity: is_on("antigravity"),
                    pi: is_on("pi"),
                    deepseek: is_on("deepseek"),
                }
            })
            .collect();

        match ui.get_sort_index() {
            1 => rows.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            2 => {
                let tok = |k: &str| {
                    self.items
                        .iter()
                        .find(|i| i.key == k)
                        .map(|i| i.total_tokens)
                        .unwrap_or(0)
                };
                rows.sort_by(|a, b| {
                    tok(b.key.as_str())
                        .cmp(&tok(a.key.as_str()))
                        .then_with(|| a.name.cmp(&b.name))
                });
            }
            3 => rows.sort_by(|a, b| b.enabled.cmp(&a.enabled).then_with(|| a.name.cmp(&b.name))),
            _ => {}
        }

        ui.set_total_count(total as i32);
        ui.set_enabled_count(enabled_total as i32);
        ui.set_rows(model(rows));
    }

    fn render_detail(&mut self, ui: &SkillsUi<'_>) {
        let Some(key) = self.detail_key.clone() else {
            ui.set_detail_open(false);
            return;
        };
        let Some(item) = self.items.iter().find(|i| i.key == key) else {
            self.detail_key = None;
            ui.set_detail_open(false);
            return;
        };
        ui.set_detail_open(true);
        ui.set_detail_key(item.key.as_str().into());
        ui.set_detail_name(item.name.as_str().into());
        ui.set_detail_path(item.path.as_str().into());
        ui.set_detail_source(item.source.source_group.as_str().into());
        ui.set_detail_diag(item.diagnostics_text.as_str().into());
        ui.set_detail_editable(item.editable);
        ui.set_detail_builtin(item.builtin);
        if let Some(summary) = &item.summary {
            ui.set_detail_summary_brief(summary.brief.as_str().into());
            ui.set_detail_summary_overview(summary.overview.as_str().into());
            ui.set_detail_summary_scenarios(summary.scenarios.as_str().into());
            ui.set_detail_summary_usage(summary.usage_guide.as_str().into());
        } else {
            ui.set_detail_summary_brief(Default::default());
            ui.set_detail_summary_overview(Default::default());
            ui.set_detail_summary_scenarios(Default::default());
            ui.set_detail_summary_usage(Default::default());
        }
        let deploys: Vec<SkillDeployRow> = toolbox::PROVIDERS
            .iter()
            .filter_map(|(pid, label)| {
                let installed = self.installed_providers.iter().any(|p| p == pid);
                let found = item.deployments.iter().find(|d| d.provider == *pid);
                if !installed && found.is_none() {
                    return None;
                }
                Some(if let Some(d) = found {
                    SkillDeployRow {
                        provider: (*pid).into(),
                        label: (*label).into(),
                        enabled: d.enabled,
                        linked: d.linked,
                        sync_mode: d.sync_mode.as_str().into(),
                        editable: d.editable,
                        builtin: d.builtin,
                        path: d.path.as_str().into(),
                    }
                } else {
                    SkillDeployRow {
                        provider: (*pid).into(),
                        label: (*label).into(),
                        enabled: false,
                        linked: false,
                        sync_mode: "copy".into(),
                        editable: true,
                        builtin: item.builtin,
                        path: String::new().into(),
                    }
                })
            })
            .collect();
        ui.set_detail_deployments(model(deploys));
    }

    fn apply_response(&mut self, ui: &SkillsUi<'_>, view: ops::View) {
        self.items = view.items;
        self.installed_providers = view.installed_providers;
        self.loaded = true;
        ui.set_loaded(true);
        if !view.notice.is_empty() {
            ui.set_notice(view.notice.as_str().into());
        }
        for u in view.updates {
            self.updates.insert(u.key, (u.status, u.detail));
        }
        if !view.candidates.is_empty() {
            self.candidates = view.candidates;
            ui.set_candidates(model(
                self.candidates
                    .iter()
                    .map(|c| SkillCandidateRow {
                        path: c.path.as_str().into(),
                        name: c.name.as_str().into(),
                        preview: c.preview.as_str().into(),
                    })
                    .collect(),
            ));
        }
        if !view.trashed.is_empty() || ui.get_panel() == "trash" {
            ui.set_trashed(model(
                view.trashed
                    .iter()
                    .map(|t| SkillTrashRow {
                        slot_path: t.slot_path.as_str().into(),
                        skill_name: t.skill_name.as_str().into(),
                        original_root: t.original_root_path.as_str().into(),
                        is_link: t.is_link,
                        conflict: t.exists_conflict,
                    })
                    .collect(),
            ));
        }
        if !view.removal_paths.is_empty() {
            self.removal_key = view.removal_key;
            self.removal_paths = view.removal_paths;
            ui.set_removal_key(self.removal_key.as_str().into());
            ui.set_removal_paths(model(
                self.removal_paths
                    .iter()
                    .map(|s| s.as_str().into())
                    .collect(),
            ));
            ui.set_panel("delete".into());
        }
        if !view.manifest_json.is_empty() {
            self.manifest_json = view.manifest_json;
            ui.set_manifest_json(self.manifest_json.as_str().into());
            ui.set_panel("manifest".into());
        }
        if !view.manifest_preview.is_empty() {
            ui.set_manifest_preview(view.manifest_preview.as_str().into());
        }
        if !view.presets.is_empty() || ui.get_panel() == "presets" {
            ui.set_presets(model(
                view.presets
                    .iter()
                    .map(|p| SkillPresetRow {
                        name: p.name.as_str().into(),
                        count: p.count as i32,
                    })
                    .collect(),
            ));
        }
        if let Some(content) = view.selected_content {
            let norm = normalize_lines(&content);
            self.detail_original = Some(content);
            self.detail_dirty = false;
            ui.set_detail_content(norm.into());
            ui.set_detail_dirty(false);
        }
        if let Some(selected_id) = view.selected_id {
            if let Some(matched) = self.items.iter().find(|i| {
                (i.primary_id.provider == selected_id.provider
                    && i.primary_id.root == selected_id.root
                    && i.primary_id.name == selected_id.name)
                    || i.name == selected_id.name
            }) {
                self.detail_key = Some(matched.key.clone());
            }
        }
        if !view.assets.is_empty() || ui.get_detail_tab() == 1 {
            ui.set_detail_assets(model(
                view.assets
                    .iter()
                    .map(|a| SkillAssetRow {
                        path: a.path.as_str().into(),
                        size_label: format_bytes(a.size_bytes).into(),
                        previewable: a.text_previewable,
                    })
                    .collect(),
            ));
        }
        if !view.asset_path.is_empty() {
            ui.set_asset_path(view.asset_path.as_str().into());
            ui.set_asset_content(view.asset_content.as_str().into());
        }
        self.render_list(ui);
        if self.detail_key.is_some() {
            self.render_detail(ui);
        }
    }
}

pub(super) fn install(window: &AppWindow, state: &Rc<RefCell<RuntimeState>>) {
    let ui = window.global::<SkillsUi>();
    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_command(move |action, arg| {
        if let Some(window) = weak.upgrade() {
            shared
                .borrow_mut()
                .skills_command(&window, action.as_str(), arg.as_str());
        }
    });

    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_toggle_provider(move |key, provider, enabled| {
        if let Some(window) = weak.upgrade() {
            shared.borrow_mut().skills_toggle_provider(
                &window,
                key.as_str(),
                provider.as_str(),
                enabled,
            );
        }
    });

    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_search_edited(move |_text| {
        if let Some(window) = weak.upgrade() {
            let ui = window.global::<SkillsUi>();
            shared.borrow().skills.render_list(&ui);
        }
    });

    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_content_edited(move |text| {
        if let Some(window) = weak.upgrade() {
            let ui = window.global::<SkillsUi>();
            let mut st = shared.borrow_mut();
            let base = st
                .skills
                .detail_original
                .as_deref()
                .map(normalize_lines)
                .unwrap_or_default();
            st.skills.detail_dirty = normalize_lines(text.as_str()) != base;
            ui.set_detail_dirty(st.skills.detail_dirty);
        }
    });
}

impl RuntimeState {
    pub(super) fn enter_skills(&mut self, window: &AppWindow) {
        let ui = window.global::<SkillsUi>();
        let available = !matches!(self.mode, DataMode::ReadOnly(_));
        ui.set_available(available);
        ui.set_demo(matches!(self.mode, DataMode::Demo));
        if available && !self.skills.loaded {
            self.skills.dispatch(&ui, &self.mode, ops::Action::List);
        }
    }

    pub(super) fn poll_skills(&mut self, window: &AppWindow) {
        let ui = window.global::<SkillsUi>();
        if let Some(result) = receive(&mut self.skills.job) {
            ui.set_busy(false);
            match result {
                Ok(Response::Skills(view)) => self.skills.apply_response(&ui, *view),
                Ok(_) => {}
                Err(error) => ui.set_error(error.into()),
            }
        }
        let mut drained = Vec::new();
        if let Some(rx) = &self.skills.batch_rx {
            while let Ok(ev) = rx.try_recv() {
                drained.push(ev);
            }
        }
        if drained.is_empty() {
            return;
        }
        let mut changed = false;
        let mut finished = None;
        for ev in drained {
            match ev {
                BatchEvent::Item { key, name, result } => {
                    self.skills.batch_done += 1;
                    match result {
                        Ok(summary) => {
                            self.skills.batch_ok += 1;
                            if let Some(item) = self.skills.items.iter_mut().find(|i| i.key == key)
                            {
                                item.summary = Some(summary);
                                changed = true;
                            }
                        }
                        Err(err) => {
                            self.skills.batch_fail += 1;
                            self.skills.batch_failed_keys.push(key);
                            self.skills.batch_errors.push(format!("{name}: {err}"));
                        }
                    }
                    ui.set_batch_done(self.skills.batch_done as i32);
                    ui.set_batch_ok(self.skills.batch_ok as i32);
                    ui.set_batch_fail(self.skills.batch_fail as i32);
                    ui.set_batch_has_failed(!self.skills.batch_failed_keys.is_empty());
                    ui.set_batch_errors(self.skills.batch_errors.join("\n").into());
                    ui.set_batch_status(
                        format!(
                            "分析中 {} / {}（成功 {} · 失败 {}）",
                            self.skills.batch_done,
                            self.skills.batch_total,
                            self.skills.batch_ok,
                            self.skills.batch_fail
                        )
                        .into(),
                    );
                }
                BatchEvent::Done { cancelled } => finished = Some(cancelled),
            }
        }
        if changed {
            self.skills.render_list(&ui);
            if self.skills.detail_key.is_some() {
                self.skills.render_detail(&ui);
            }
        }
        if let Some(cancelled) = finished {
            self.skills.batch_rx = None;
            self.skills.batch_cancel = None;
            ui.set_batch_running(false);
            let status = if cancelled {
                format!(
                    "已停止：{} / {}（成功 {} · 失败 {}）",
                    self.skills.batch_done,
                    self.skills.batch_total,
                    self.skills.batch_ok,
                    self.skills.batch_fail
                )
            } else {
                format!(
                    "分析完成：{} / {}（成功 {} · 失败 {}）",
                    self.skills.batch_done,
                    self.skills.batch_total,
                    self.skills.batch_ok,
                    self.skills.batch_fail
                )
            };
            ui.set_batch_status(status.as_str().into());
            self.show_toast(window, &status, i32::from(self.skills.batch_fail > 0));
        }
    }

    fn skills_toggle_provider(
        &mut self,
        window: &AppWindow,
        key: &str,
        provider: &str,
        enabled: bool,
    ) {
        let ui = window.global::<SkillsUi>();
        let Some(item) = self.skills.items.iter().find(|i| i.key == key) else {
            return;
        };
        let sync_mode = item
            .deployments
            .iter()
            .find(|d| d.provider == provider)
            .map(|d| d.sync_mode.clone())
            .unwrap_or_else(|| "copy".into());
        let id = item.primary_id.clone();
        self.skills.dispatch(
            &ui,
            &self.mode,
            ops::Action::ToggleProvider {
                id,
                provider: provider.to_owned(),
                enabled,
                sync_mode,
            },
        );
    }

    fn skills_command(&mut self, window: &AppWindow, action: &str, arg: &str) {
        let ui = window.global::<SkillsUi>();
        if matches!(self.mode, DataMode::ReadOnly(_)) {
            return;
        }
        match action {
            "status-filter" => {
                if let Ok(v) = arg.parse() {
                    ui.set_status_filter(v);
                    self.skills.render_list(&ui);
                }
            }
            "source-filter" => {
                if let Ok(v) = arg.parse() {
                    ui.set_source_filter(v);
                    self.skills.render_list(&ui);
                }
            }
            "provider-filter" => {
                if let Ok(v) = arg.parse() {
                    ui.set_provider_filter(v);
                    self.skills.render_list(&ui);
                }
            }
            "sort" => {
                if let Ok(v) = arg.parse() {
                    ui.set_sort_index(v);
                    self.skills.render_list(&ui);
                }
            }
            "menu-enable-all" | "menu-disable-all" => {
                let enabled = action == "menu-enable-all";
                let Some(id) = self
                    .skills
                    .items
                    .iter()
                    .find(|i| i.key == arg)
                    .map(|i| i.primary_id.clone())
                else {
                    return;
                };
                let providers = self.skills.installed_providers.clone();
                self.skills.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::ToggleAll {
                        id,
                        enabled,
                        providers,
                    },
                );
            }
            "menu-ai" => {
                let Some(id) = self
                    .skills
                    .items
                    .iter()
                    .find(|i| i.key == arg)
                    .map(|i| i.primary_id.clone())
                else {
                    return;
                };
                self.skills
                    .dispatch(&ui, &self.mode, ops::Action::GenerateSummary { id });
            }
            "toggle-builtin" => {
                ui.set_show_builtin(!ui.get_show_builtin());
                self.skills.render_list(&ui);
            }
            "view-mode" => {
                ui.set_list_view(arg == "1");
            }
            "panel" => {
                ui.set_panel(arg.into());
                ui.set_error(Default::default());
                if arg == "create" {
                    ui.set_create_name(Default::default());
                    ui.set_create_desc(Default::default());
                }
            }
            "close-detail" => {
                self.skills.detail_key = None;
                self.skills.detail_original = None;
                self.skills.detail_dirty = false;
                ui.set_detail_open(false);
                ui.set_detail_dirty(false);
                ui.set_renaming(false);
                ui.set_asset_path(Default::default());
                ui.set_asset_content(Default::default());
            }
            "detail-tab" => {
                let tab = if arg == "1" { 1 } else { 0 };
                ui.set_detail_tab(tab);
                if tab == 1 {
                    if let Some(id) = self
                        .skills
                        .detail_key
                        .as_deref()
                        .and_then(|k| self.skills.items.iter().find(|i| i.key == k))
                        .map(|i| i.primary_id.clone())
                    {
                        self.skills
                            .dispatch(&ui, &self.mode, ops::Action::ListAssets { id });
                    }
                }
            }
            "refresh" => {
                self.skills.dispatch(&ui, &self.mode, ops::Action::List);
            }
            "open" => {
                let Some((key, id)) = self
                    .skills
                    .items
                    .iter()
                    .find(|i| i.key == arg)
                    .map(|i| (i.key.clone(), i.primary_id.clone()))
                else {
                    return;
                };
                self.skills.detail_key = Some(key);
                ui.set_detail_tab(0);
                ui.set_renaming(false);
                ui.set_asset_path(Default::default());
                ui.set_asset_content(Default::default());
                self.skills.render_detail(&ui);
                self.skills
                    .dispatch(&ui, &self.mode, ops::Action::Read { id });
            }
            "save" => {
                let Some(id) = self
                    .skills
                    .detail_key
                    .as_deref()
                    .and_then(|k| self.skills.items.iter().find(|i| i.key == k))
                    .map(|i| i.primary_id.clone())
                else {
                    return;
                };
                let expected = self.skills.detail_original.clone();
                let content = ui.get_detail_content().to_string();
                self.skills.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::Save {
                        id,
                        expected,
                        content,
                    },
                );
            }
            "create-save" => {
                let name = ui.get_create_name().trim().to_owned();
                let desc = ui.get_create_desc().trim().to_owned();
                if name.is_empty() {
                    ui.set_error("请输入技能名".into());
                    return;
                }
                ui.set_panel(Default::default());
                let providers = self.skills.installed_providers.clone();
                self.skills.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::Create {
                        name,
                        description: desc,
                        providers,
                    },
                );
            }
            "rename-begin" => {
                ui.set_renaming(true);
                ui.set_rename_name(ui.get_detail_name());
            }
            "rename-cancel" => {
                ui.set_renaming(false);
            }
            "rename-save" => {
                let Some(id) = self
                    .skills
                    .detail_key
                    .as_deref()
                    .and_then(|k| self.skills.items.iter().find(|i| i.key == k))
                    .map(|i| i.primary_id.clone())
                else {
                    return;
                };
                let name = ui.get_rename_name().trim().to_owned();
                if name.is_empty() {
                    return;
                }
                ui.set_renaming(false);
                self.skills
                    .dispatch(&ui, &self.mode, ops::Action::Rename { id, name });
            }
            "preview-remove" => {
                self.skills.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::PreviewRemove {
                        key: arg.to_owned(),
                    },
                );
            }
            "delete-confirm" => {
                ui.set_panel(Default::default());
                self.skills.detail_key = None;
                ui.set_detail_open(false);
                let key = self.skills.removal_key.clone();
                let expected_paths = self.skills.removal_paths.clone();
                self.skills.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::Delete {
                        key,
                        expected_paths,
                    },
                );
            }
            "open-trash" => {
                ui.set_panel("trash".into());
                self.skills
                    .dispatch(&ui, &self.mode, ops::Action::ListTrashed);
            }
            "open-presets" => {
                ui.set_panel("presets".into());
                self.skills
                    .dispatch(&ui, &self.mode, ops::Action::ListPresets);
            }
            "save-preset" => {
                let name = ui.get_preset_name().trim().to_owned();
                if name.is_empty() {
                    return;
                }
                ui.set_preset_name(Default::default());
                self.skills
                    .dispatch(&ui, &self.mode, ops::Action::SavePreset { name });
            }
            "apply-preset" => {
                self.skills.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::ApplyPreset {
                        name: arg.to_owned(),
                    },
                );
            }
            "delete-preset" => {
                self.skills.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::DeletePreset {
                        name: arg.to_owned(),
                    },
                );
            }
            "restore-trash" => {
                self.skills.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::RestoreTrashed {
                        slot_path: arg.to_owned(),
                    },
                );
            }
            "purge-trash" => {
                self.skills.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::PurgeTrashed {
                        slot_path: arg.to_owned(),
                    },
                );
            }
            "read-asset" => {
                let Some(id) = self
                    .skills
                    .detail_key
                    .as_deref()
                    .and_then(|k| self.skills.items.iter().find(|i| i.key == k))
                    .map(|i| i.primary_id.clone())
                else {
                    return;
                };
                self.skills.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::ReadAsset {
                        id,
                        relative_path: arg.to_owned(),
                    },
                );
            }
            "import-local" => {
                if let Some(dir) = rfd::FileDialog::new()
                    .set_title("选择包含 SKILL.md 的本地技能目录")
                    .pick_folder()
                {
                    let path = dir.to_string_lossy().to_string();
                    self.skills.dispatch(
                        &ui,
                        &self.mode,
                        ops::Action::ImportLocal {
                            path,
                            name: String::new(),
                        },
                    );
                }
            }
            "inspect-source" => {
                let input = ui.get_install_input().trim().to_owned();
                if input.is_empty() {
                    return;
                }
                self.skills
                    .dispatch(&ui, &self.mode, ops::Action::InspectSource { input });
            }
            "install-candidate" => {
                let Some(cand) = self.skills.candidates.iter().find(|c| c.path == arg) else {
                    return;
                };
                let input = ui.get_install_input().trim().to_owned();
                let providers = self.skills.installed_providers.clone();
                let name = cand.name.clone();
                let candidate_path = cand.path.clone();
                ui.set_panel(Default::default());
                self.skills.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::InstallSource {
                        input,
                        candidate_path,
                        name,
                        providers,
                    },
                );
            }
            "check-updates" => {
                let targets: Vec<_> = self
                    .skills
                    .items
                    .iter()
                    .filter(|i| !i.builtin && i.source.source_type == "git")
                    .map(|i| (i.key.clone(), i.primary_id.clone()))
                    .collect();
                if targets.is_empty() {
                    ui.set_notice("当前没有可检查更新的 Git 来源技能".into());
                    return;
                }
                self.skills
                    .dispatch(&ui, &self.mode, ops::Action::CheckUpdates { targets });
            }
            "export-manifest" => {
                ui.set_manifest_preview(Default::default());
                self.skills
                    .dispatch(&ui, &self.mode, ops::Action::ExportManifest);
            }
            "preview-manifest" => {
                let raw_json = ui.get_manifest_json().to_string();
                self.skills
                    .dispatch(&ui, &self.mode, ops::Action::PreviewManifest { raw_json });
            }
            "ai-summary" => {
                let Some(id) = self
                    .skills
                    .detail_key
                    .as_deref()
                    .and_then(|k| self.skills.items.iter().find(|i| i.key == k))
                    .map(|i| i.primary_id.clone())
                else {
                    return;
                };
                self.skills
                    .dispatch(&ui, &self.mode, ops::Action::GenerateSummary { id });
            }
            "batch-stop" => {
                if let Some(cancel) = &self.skills.batch_cancel {
                    cancel.store(true, Ordering::Relaxed);
                }
                ui.set_batch_status("正在停止…".into());
            }
            "batch-start" | "batch-retry-failed" => {
                if self.skills.batch_rx.is_some() || matches!(self.mode, DataMode::Demo) {
                    return;
                }
                let retry_only = action == "batch-retry-failed";
                let only_missing = ui.get_batch_scope() == 0;
                let failed_set: Vec<String> = if retry_only {
                    self.skills.batch_failed_keys.clone()
                } else {
                    Vec::new()
                };
                let targets: Vec<(String, CustomizationId, String)> = self
                    .skills
                    .items
                    .iter()
                    .filter(|item| !item.builtin && item.exists)
                    .filter(|item| {
                        if retry_only {
                            failed_set.iter().any(|k| k == &item.key)
                        } else {
                            !only_missing
                                || item
                                    .summary
                                    .as_ref()
                                    .is_none_or(|s| s.brief.trim().is_empty() || s.stale)
                        }
                    })
                    .map(|item| (item.key.clone(), item.primary_id.clone(), item.name.clone()))
                    .collect();
                if targets.is_empty() {
                    ui.set_batch_status("没有需要分析的技能。".into());
                    return;
                }
                let total = targets.len();
                let workers = (ui.get_batch_concurrency().clamp(1, 4) as usize).min(total);
                let queue = Arc::new(Mutex::new(VecDeque::from(targets)));
                let cancel = Arc::new(AtomicBool::new(false));
                let (tx, rx) = mpsc::channel();
                self.skills.batch_rx = Some(rx);
                self.skills.batch_cancel = Some(Arc::clone(&cancel));
                self.skills.batch_total = total;
                self.skills.batch_done = 0;
                self.skills.batch_ok = 0;
                self.skills.batch_fail = 0;
                self.skills.batch_errors.clear();
                self.skills.batch_failed_keys.clear();
                ui.set_batch_running(true);
                ui.set_batch_total(total as i32);
                ui.set_batch_done(0);
                ui.set_batch_ok(0);
                ui.set_batch_fail(0);
                ui.set_batch_has_failed(false);
                ui.set_batch_errors(Default::default());
                ui.set_batch_status(format!("分析中 0 / {total}（并发 {workers}）").into());
                thread::spawn(move || {
                    let mut handles = Vec::with_capacity(workers);
                    for _ in 0..workers {
                        let q = Arc::clone(&queue);
                        let stop = Arc::clone(&cancel);
                        let out = tx.clone();
                        handles.push(thread::spawn(move || loop {
                            if stop.load(Ordering::Relaxed) {
                                break;
                            }
                            let next = q.lock().ok().and_then(|mut guard| guard.pop_front());
                            let Some((key, id, name)) = next else {
                                break;
                            };
                            let result = crate::ai_ops::generate_skill_summary(&id).map(|s| {
                                ops::SummaryDto {
                                    brief: s.brief,
                                    overview: s.overview,
                                    scenarios: s.scenarios,
                                    usage_guide: s.usage_guide,
                                    model: s.model,
                                    stale: s.stale,
                                }
                            });
                            if out.send(BatchEvent::Item { key, name, result }).is_err() {
                                break;
                            }
                        }));
                    }
                    for h in handles {
                        let _ = h.join();
                    }
                    let _ = tx.send(BatchEvent::Done {
                        cancelled: cancel.load(Ordering::Relaxed),
                    });
                });
            }
            "copy-manifest" => {
                if !self.skills.manifest_json.is_empty() {
                    self.notify(window, copy_text(self.skills.manifest_json.clone()));
                }
            }
            "toggle-all" => {
                let enabled = arg == "1";
                let Some(id) = self
                    .skills
                    .detail_key
                    .as_deref()
                    .and_then(|k| self.skills.items.iter().find(|i| i.key == k))
                    .map(|i| i.primary_id.clone())
                else {
                    return;
                };
                let providers = self.skills.installed_providers.clone();
                self.skills.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::ToggleAll {
                        id,
                        enabled,
                        providers,
                    },
                );
            }
            "sync-mode" => {
                let Some((provider, mode)) = arg.split_once(':') else {
                    return;
                };
                let Some(key) = self.skills.detail_key.clone() else {
                    return;
                };
                self.skills.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::ChangeSyncMode {
                        provider: provider.to_owned(),
                        sync_mode: mode.to_owned(),
                        keys: vec![key],
                    },
                );
            }
            "update-skill" => {
                let Some(id) = self
                    .skills
                    .detail_key
                    .as_deref()
                    .and_then(|k| self.skills.items.iter().find(|i| i.key == k))
                    .map(|i| i.primary_id.clone())
                else {
                    return;
                };
                self.skills
                    .dispatch(&ui, &self.mode, ops::Action::UpdateSkill { id });
            }
            _ => {}
        }
    }
}
