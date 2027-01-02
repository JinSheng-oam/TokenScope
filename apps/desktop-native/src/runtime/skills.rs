use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;

use chrono::{Local, TimeZone};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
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

fn strip_frontmatter(raw: &str) -> String {
    let norm = normalize_lines(raw);
    let trimmed = norm.trim_start();
    if let Some(rest) = trimmed.strip_prefix("---\n") {
        if let Some(idx) = rest.find("\n---") {
            let body = &rest[idx + 4..];
            return body.trim_start_matches(['\n', '\r']).trim().to_owned();
        }
    }
    norm.trim().to_owned()
}

fn format_trashed_time(ms: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|dt| dt.format("%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

fn is_remote_source(source_type: &str, source_ref: Option<&str>) -> bool {
    matches!(source_type, "git" | "skills.sh") || source_ref.is_some_and(|s| !s.trim().is_empty())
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
    selected_keys: HashSet<String>,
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
        self.selected_keys.clear();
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
        ui.set_select_mode(false);
        ui.set_selected_count(0);
        ui.set_detail_confirm_close(false);
        ui.set_purge_confirm_slot(Default::default());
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
        let ai_filter = ui.get_ai_filter();
        let provider_filter = ui.get_provider_filter();
        let show_builtin = ui.get_show_builtin();

        let has_tool = |pid: &str| self.installed_providers.iter().any(|p| p == pid);
        ui.set_has_codex(has_tool("codex"));
        ui.set_has_claude(has_tool("claude"));
        ui.set_has_antigravity(has_tool("antigravity"));
        ui.set_has_pi(has_tool("pi"));
        ui.set_has_deepseek(has_tool("deepseek"));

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
        let updatable_total = self
            .items
            .iter()
            .filter(|i| {
                !i.builtin
                    && self
                        .updates
                        .get(&i.key)
                        .is_some_and(|(s, _)| s == "update_available")
            })
            .count();
        let diag_total = self
            .items
            .iter()
            .filter(|i| (show_builtin || !i.builtin) && i.diagnostics_count > 0)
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
                if source == 2 && item.source.source_type != "skills.sh" {
                    return false;
                }
                if source == 3 && item.source.source_type != "import" {
                    return false;
                }
                if source == 4 && item.source.source_type != "local" {
                    return false;
                }
                if source == 5 && !item.builtin {
                    return false;
                }
                let has_sum = item
                    .summary
                    .as_ref()
                    .is_some_and(|s| !s.brief.trim().is_empty());
                if ai_filter == 1 && !has_sum {
                    return false;
                }
                if ai_filter == 2 && (item.builtin || has_sum) {
                    return false;
                }
                if ai_filter == 3 && item.diagnostics_count == 0 {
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
                let has_summary = item
                    .summary
                    .as_ref()
                    .is_some_and(|s| !s.brief.trim().is_empty());
                let summary_stale = item.summary.as_ref().is_some_and(|s| s.stale);
                let summary = item
                    .summary
                    .as_ref()
                    .map(|s| s.brief.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(item.description.as_str());
                let (update_status, update_detail) =
                    self.updates.get(&item.key).cloned().unwrap_or_default();
                let can_check_update = !item.builtin
                    && is_remote_source(
                        &item.source.source_type,
                        item.source.source_ref.as_deref(),
                    );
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
                    has_summary,
                    summary_stale,
                    update_status: update_status.into(),
                    update_detail: update_detail.into(),
                    can_check_update,
                    version: item.version.as_deref().unwrap_or_default().into(),
                    selected: self.selected_keys.contains(&item.key),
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
            2 => rows.sort_by(|a, b| b.name.to_lowercase().cmp(&a.name.to_lowercase())),
            3 => {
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
            4 => rows.sort_by(|a, b| b.enabled.cmp(&a.enabled).then_with(|| a.name.cmp(&b.name))),
            5 => rows.sort_by(|a, b| a.enabled.cmp(&b.enabled).then_with(|| a.name.cmp(&b.name))),
            _ => {}
        }

        ui.set_total_count(total as i32);
        ui.set_enabled_count(enabled_total as i32);
        ui.set_updatable_count(updatable_total as i32);
        ui.set_diag_count(diag_total as i32);
        ui.set_selected_count(self.selected_keys.len() as i32);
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
        let mut meta_parts = Vec::new();
        meta_parts.push(format!("类型 {}", item.source.source_type));
        if let Some(url) = item
            .source
            .resolved_url
            .as_deref()
            .or(item.source.source_ref.as_deref())
        {
            if !url.is_empty() {
                meta_parts.push(url.to_owned());
            }
        }
        if let Some(sub) = item.source.subpath.as_deref().filter(|s| !s.is_empty()) {
            meta_parts.push(format!("子路径 {sub}"));
        }
        if let Some(rev) = item.source.revision.as_deref().filter(|s| !s.is_empty()) {
            let short = if rev.len() > 10 { &rev[..10] } else { rev };
            meta_parts.push(format!("修订 {short}"));
        }
        ui.set_detail_source_meta(if meta_parts.len() > 1 {
            meta_parts.join(" · ").into()
        } else {
            Default::default()
        });
        ui.set_detail_token_label(format!("~{} tok", item.total_tokens).into());
        let (update_status, update_detail) =
            self.updates.get(&item.key).cloned().unwrap_or_default();
        ui.set_detail_update_status(update_status.into());
        ui.set_detail_update_detail(update_detail.into());
        ui.set_detail_can_update(
            !item.builtin
                && is_remote_source(&item.source.source_type, item.source.source_ref.as_deref()),
        );
        ui.set_detail_diag(item.diagnostics_text.as_str().into());
        ui.set_detail_editable(item.editable);
        ui.set_detail_builtin(item.builtin);
        if let Some(summary) = &item.summary {
            ui.set_detail_summary_brief(summary.brief.as_str().into());
            ui.set_detail_summary_overview(summary.overview.as_str().into());
            ui.set_detail_summary_scenarios(summary.scenarios.as_str().into());
            ui.set_detail_summary_usage(summary.usage_guide.as_str().into());
            ui.set_detail_summary_model(summary.model.as_str().into());
            ui.set_detail_summary_stale(summary.stale);
        } else {
            ui.set_detail_summary_brief(Default::default());
            ui.set_detail_summary_overview(Default::default());
            ui.set_detail_summary_scenarios(Default::default());
            ui.set_detail_summary_usage(Default::default());
            ui.set_detail_summary_model(Default::default());
            ui.set_detail_summary_stale(false);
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
                        installed,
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
                        installed,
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
                        trashed_at: format_trashed_time(t.trashed_at_ms).into(),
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
            self.detail_original = Some(content.clone());
            self.detail_dirty = false;
            ui.set_detail_preview_text(strip_frontmatter(&content).into());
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
        if !view.assets.is_empty() || ui.get_detail_tab() == 2 {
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
            "ai-filter" => {
                if let Ok(v) = arg.parse() {
                    ui.set_ai_filter(v);
                    self.skills.render_list(&ui);
                }
            }
            "toggle-select-mode" => {
                let next = !ui.get_select_mode();
                ui.set_select_mode(next);
                if !next {
                    self.skills.selected_keys.clear();
                }
                self.skills.render_list(&ui);
            }
            "toggle-select" => {
                if self.skills.selected_keys.contains(arg) {
                    self.skills.selected_keys.remove(arg);
                } else {
                    self.skills.selected_keys.insert(arg.to_owned());
                }
                self.skills.render_list(&ui);
            }
            "select-all" => {
                for row in ui.get_rows().iter() {
                    if !row.builtin {
                        self.skills.selected_keys.insert(row.key.to_string());
                    }
                }
                self.skills.render_list(&ui);
            }
            "select-clear" => {
                self.skills.selected_keys.clear();
                self.skills.render_list(&ui);
            }
            "bulk-enable" | "bulk-disable" => {
                let enabled = action == "bulk-enable";
                let first = self
                    .skills
                    .selected_keys
                    .iter()
                    .find_map(|k| self.skills.items.iter().find(|i| &i.key == k && !i.builtin))
                    .map(|i| i.primary_id.clone());
                if let Some(id) = first {
                    let count = self.skills.selected_keys.len();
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
                    if count > 1 {
                        ui.set_notice(
                            format!(
                                "已发起批量{}（当前先处理首个，逐项操作更稳妥）",
                                if enabled { "启用" } else { "停用" }
                            )
                            .into(),
                        );
                    }
                }
            }
            "bulk-ai" => {
                ui.set_batch_scope(1);
                ui.set_panel("batch".into());
                self.skills_command(window, "batch-start", "");
            }
            "copy-path" => self.notify(window, copy_text(arg.to_owned())),
            "copy-skill-path" => {
                if let Some(item) = self.skills.items.iter().find(|i| i.key == arg) {
                    self.notify(window, copy_text(item.path.clone()));
                }
            }
            "menu-check-update" => {
                if let Some(item) = self.skills.items.iter().find(|i| i.key == arg) {
                    let targets = vec![(item.key.clone(), item.primary_id.clone())];
                    self.skills
                        .dispatch(&ui, &self.mode, ops::Action::CheckUpdates { targets });
                }
            }
            "check-single-update" => {
                if let Some(item) = self
                    .skills
                    .detail_key
                    .as_deref()
                    .and_then(|k| self.skills.items.iter().find(|i| i.key == k))
                {
                    let targets = vec![(item.key.clone(), item.primary_id.clone())];
                    self.skills
                        .dispatch(&ui, &self.mode, ops::Action::CheckUpdates { targets });
                }
            }
            "update-key" => {
                if let Some(id) = self
                    .skills
                    .items
                    .iter()
                    .find(|i| i.key == arg)
                    .map(|i| i.primary_id.clone())
                {
                    self.skills
                        .dispatch(&ui, &self.mode, ops::Action::UpdateSkill { id });
                }
            }
            "update-all" => {
                if let Some(id) = self
                    .skills
                    .items
                    .iter()
                    .find(|i| {
                        !i.builtin
                            && self
                                .skills
                                .updates
                                .get(&i.key)
                                .is_some_and(|(s, _)| s == "update_available")
                    })
                    .map(|i| i.primary_id.clone())
                {
                    self.skills
                        .dispatch(&ui, &self.mode, ops::Action::UpdateSkill { id });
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
                    ui.set_create_codex(ui.get_has_codex());
                    ui.set_create_claude(ui.get_has_claude());
                    ui.set_create_ag(ui.get_has_antigravity());
                    ui.set_create_pi(ui.get_has_pi());
                    ui.set_create_dsh(ui.get_has_deepseek());
                } else if arg == "install" {
                    ui.set_install_name(Default::default());
                    ui.set_install_codex(ui.get_has_codex());
                    ui.set_install_claude(ui.get_has_claude());
                    ui.set_install_ag(ui.get_has_antigravity());
                    ui.set_install_pi(ui.get_has_pi());
                    ui.set_install_dsh(ui.get_has_deepseek());
                }
            }
            "close-detail" => {
                if self.skills.detail_dirty {
                    ui.set_detail_confirm_close(true);
                    return;
                }
                self.skills_command(window, "close-detail-force", "");
            }
            "close-detail-force" => {
                self.skills.detail_key = None;
                self.skills.detail_original = None;
                self.skills.detail_dirty = false;
                ui.set_detail_confirm_close(false);
                ui.set_detail_open(false);
                ui.set_detail_dirty(false);
                ui.set_renaming(false);
                ui.set_asset_path(Default::default());
                ui.set_asset_content(Default::default());
            }
            "detail-tab" => {
                let tab = match arg {
                    "1" => 1,
                    "2" => 2,
                    _ => 0,
                };
                ui.set_detail_tab(tab);
                if tab == 0 {
                    let draft = ui.get_detail_content().to_string();
                    ui.set_detail_preview_text(strip_frontmatter(&draft).into());
                } else if tab == 2 {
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
                let mut providers = Vec::new();
                for (pid, on) in [
                    ("codex", ui.get_create_codex() && ui.get_has_codex()),
                    ("claude", ui.get_create_claude() && ui.get_has_claude()),
                    (
                        "antigravity",
                        ui.get_create_ag() && ui.get_has_antigravity(),
                    ),
                    ("pi", ui.get_create_pi() && ui.get_has_pi()),
                    ("deepseek", ui.get_create_dsh() && ui.get_has_deepseek()),
                ] {
                    if on {
                        providers.push(pid.to_owned());
                    }
                }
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
                ui.set_purge_confirm_slot(Default::default());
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
                let mut providers = Vec::new();
                for (pid, on) in [
                    ("codex", ui.get_install_codex() && ui.get_has_codex()),
                    ("claude", ui.get_install_claude() && ui.get_has_claude()),
                    (
                        "antigravity",
                        ui.get_install_ag() && ui.get_has_antigravity(),
                    ),
                    ("pi", ui.get_install_pi() && ui.get_has_pi()),
                    ("deepseek", ui.get_install_dsh() && ui.get_has_deepseek()),
                ] {
                    if on {
                        providers.push(pid.to_owned());
                    }
                }
                let custom = ui.get_install_name().trim().to_owned();
                let name = if custom.is_empty() {
                    cand.name.clone()
                } else {
                    custom
                };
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
                    .filter(|i| {
                        !i.builtin
                            && is_remote_source(
                                &i.source.source_type,
                                i.source.source_ref.as_deref(),
                            )
                    })
                    .map(|i| (i.key.clone(), i.primary_id.clone()))
                    .collect();
                if targets.is_empty() {
                    ui.set_notice("当前没有可检查更新的远端技能（Git / skills.sh）".into());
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
                let batch_scope = ui.get_batch_scope();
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
                        } else if batch_scope == 1 {
                            self.skills.selected_keys.contains(&item.key)
                        } else {
                            batch_scope == 2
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
                let workers = (ui.get_batch_concurrency().clamp(1, 8) as usize).min(total);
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
