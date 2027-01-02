use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, VecModel};

use super::analysis::copy_text;
use super::jobs::{receive, spawn, Job};
use super::RuntimeState;
use crate::data::DataMode;
use crate::toolbox::{self, instructions as local_ops, shared as shared_ops, Request, Response};
use crate::{AppWindow, InstructionEntry, InstructionsUi, Page, SharedChangeRow, SharedTargetRow};

#[derive(Clone)]
enum PendingAction {
    LeaveSubtab(bool),
    LeaveProvider(usize),
    LeaveFile(String),
    LeavePage(Page),
    Delete,
    Restore(String),
}

#[derive(Default)]
pub(super) struct InstructionsState {
    workspace: toolbox::Workspace,
    job: Job<Response>,
    local: local_ops::View,
    shared: shared_ops::View,
    provider_index: usize,
    root_index: usize,
    loaded_local: bool,
    loaded_shared: bool,
    local_dirty: bool,
    shared_dirty: bool,
    replace_local_content: bool,
    replace_shared_draft: bool,
    import_local_pending: bool,
    last_poll: Option<std::time::Instant>,
    pending: Option<PendingAction>,
}

fn root_label(root_id: &str) -> &str {
    match root_id {
        "codex-instructions" => "Codex 全局目录",
        "claude-instructions" => "Claude Code 全局目录",
        "gemini-instructions" => "Antigravity 用户目录",
        "gemini-config-instructions" => "Antigravity 配置目录",
        "dsh-instructions" => "DeepSeek Harness 用户目录",
        "dsh-shared-instructions" => "共享 Agent 目录",
        "pi-instructions" => "Pi Agent 全局目录",
        _ => root_id,
    }
}

fn normalize_lines(value: &str) -> String {
    value.replace("\r\n", "\n").replace('\r', "\n")
}

fn entry_key(id: &tokenscope_config::agent_customizations::CustomizationId) -> String {
    format!("{}\n{}\n{}", id.provider, id.root, id.name)
}

fn count_lines(text: &str) -> i32 {
    if text.is_empty() {
        0
    } else {
        text.split('\n').count() as i32
    }
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

impl InstructionsState {
    pub(super) fn has_unsaved(&self, ui: &InstructionsUi<'_>) -> bool {
        if ui.get_shared_tab() {
            self.shared_dirty
        } else {
            self.local_dirty
        }
    }

    pub(super) fn reset(&mut self, window: &AppWindow, mode: &DataMode) {
        self.job = None;
        self.local = local_ops::View::default();
        self.shared = shared_ops::View::default();
        self.loaded_local = false;
        self.loaded_shared = false;
        self.local_dirty = false;
        self.shared_dirty = false;
        self.pending = None;
        self.replace_local_content = false;
        self.replace_shared_draft = false;
        let ui = window.global::<InstructionsUi>();
        ui.set_available(!matches!(mode, DataMode::ReadOnly(_)));
        ui.set_demo(matches!(mode, DataMode::Demo));
        ui.set_busy(false);
        ui.set_notice(Default::default());
        ui.set_error(Default::default());
        ui.set_confirm_kind(Default::default());
        ui.set_creating(false);
        ui.set_renaming(false);
        ui.set_dirty(false);
        ui.set_shared_dirty(false);
        ui.set_shared_loaded(false);
        ui.set_entries(Default::default());
        ui.set_filtered_count(0);
        ui.set_selected_key(Default::default());
        ui.set_selected_name(Default::default());
        ui.set_selected_path(Default::default());
        ui.set_selected_exists(false);
        ui.set_selected_editable(false);
        ui.set_content(Default::default());
        ui.set_shared_draft(Default::default());
        ui.set_shared_targets(Default::default());
        ui.set_shared_changes(Default::default());
        ui.set_shared_has_conflict(false);
        ui.set_shared_conflict(Default::default());
    }

    fn set_confirm(
        &mut self,
        ui: &InstructionsUi<'_>,
        action: PendingAction,
        kind: &str,
        title: &str,
        message: &str,
        button: &str,
    ) {
        self.pending = Some(action);
        ui.set_confirm_kind(kind.into());
        ui.set_confirm_title(title.into());
        ui.set_confirm_message(message.into());
        ui.set_confirm_button(button.into());
    }

    fn clear_confirm(&mut self, ui: &InstructionsUi<'_>) {
        self.pending = None;
        ui.set_confirm_kind(Default::default());
        ui.set_confirm_title(Default::default());
        ui.set_confirm_message(Default::default());
    }

    fn dispatch(&mut self, ui: &InstructionsUi<'_>, mode: &DataMode, request: Request) {
        if self.job.is_some() {
            return;
        }
        ui.set_error(Default::default());
        ui.set_notice(Default::default());
        let workspace = self.workspace.clone();
        let mode = mode.clone();
        match spawn(move || workspace.run(&mode, request)) {
            Ok(job) => {
                self.job = Some(job);
                ui.set_busy(true);
            }
            Err(error) => ui.set_error(error.into()),
        }
    }

    fn render_local_entries(&self, ui: &InstructionsUi<'_>) {
        let query = ui.get_search().trim().to_lowercase();
        let rows: Vec<InstructionEntry> = self
            .local
            .entries
            .iter()
            .filter(|item| {
                query.is_empty()
                    || item.id.name.to_lowercase().contains(&query)
                    || item.id.root.to_lowercase().contains(&query)
            })
            .map(|item| InstructionEntry {
                key: entry_key(&item.id).into(),
                name: item.id.name.as_str().into(),
                root: root_label(&item.id.root).into(),
                path: item.path.as_str().into(),
                exists: item.exists,
                editable: item.editable,
                primary: item.primary,
                linked: item.linked,
            })
            .collect();
        ui.set_filtered_count(rows.len() as i32);
        ui.set_entries(model(rows));
    }

    fn render_local(&mut self, ui: &InstructionsUi<'_>, view: local_ops::View) {
        self.local = view;
        self.loaded_local = true;
        if !self.local.notice.is_empty() {
            ui.set_notice(self.local.notice.as_str().into());
        }
        let roots: Vec<_> = self
            .local
            .roots
            .iter()
            .map(|s| root_label(s).into())
            .collect();
        if self.root_index >= roots.len() {
            self.root_index = 0;
        }
        ui.set_roots(model(roots));
        ui.set_root_index(self.root_index as i32);
        ui.set_entry_presets(model(
            self.local
                .entry_presets
                .iter()
                .map(|s| s.as_str().into())
                .collect(),
        ));
        self.render_local_entries(ui);

        if let Some(selected) = self.local.selected.clone() {
            ui.set_selected_key(entry_key(&selected.id).into());
            ui.set_selected_name(selected.id.name.as_str().into());
            ui.set_selected_root(root_label(&selected.id.root).into());
            ui.set_selected_path(selected.path.as_str().into());
            ui.set_selected_exists(selected.exists);
            ui.set_selected_editable(selected.editable);
            ui.set_selected_primary(selected.primary);
            ui.set_selected_linked(selected.linked);
            let mains: Vec<_> = self
                .local
                .available_mains
                .iter()
                .map(|s| s.as_str().into())
                .collect();
            let main_idx = self
                .local
                .main
                .as_deref()
                .and_then(|m| self.local.available_mains.iter().position(|x| x == m))
                .unwrap_or(0);
            ui.set_available_mains(model(mains));
            ui.set_selected_main_index(main_idx as i32);
            ui.set_main_name(self.local.main.as_deref().unwrap_or_default().into());
            ui.set_referenced(self.local.referenced);
            if self.replace_local_content {
                let text = self
                    .local
                    .content
                    .as_deref()
                    .map(normalize_lines)
                    .unwrap_or_else(|| {
                        if !selected.exists {
                            format!("# {}\n\n", selected.id.name)
                        } else {
                            String::new()
                        }
                    });
                ui.set_local_lines(count_lines(&text));
                ui.set_local_chars(text.chars().count() as i32);
                ui.set_content(text.into());
                self.local_dirty = !selected.exists;
                ui.set_dirty(self.local_dirty);
            }
        } else {
            ui.set_selected_key(Default::default());
            ui.set_selected_name(Default::default());
            ui.set_selected_root(Default::default());
            ui.set_selected_path(Default::default());
            ui.set_selected_exists(false);
            ui.set_selected_editable(false);
            ui.set_selected_primary(false);
            ui.set_selected_linked(false);
            ui.set_main_name(Default::default());
            ui.set_referenced(false);
            if self.replace_local_content {
                ui.set_content(Default::default());
                self.local_dirty = false;
                ui.set_dirty(false);
            }
        }
        self.replace_local_content = false;
    }

    fn render_shared(&mut self, ui: &InstructionsUi<'_>, view: shared_ops::View) {
        let mut notices = Vec::new();
        if !view.message.is_empty() {
            notices.push(view.message.clone());
        }
        notices.extend(view.results.iter().cloned());
        if !notices.is_empty() {
            ui.set_notice(notices.join(" · ").into());
        }
        let replace = self.replace_shared_draft;
        self.replace_shared_draft = false;
        self.shared = view;
        self.loaded_shared = true;
        ui.set_shared_loaded(true);
        if replace {
            let normalized = self
                .shared
                .draft
                .as_deref()
                .map(normalize_lines)
                .unwrap_or_default();
            ui.set_shared_lines(count_lines(&normalized));
            ui.set_shared_chars(normalized.chars().count() as i32);
            ui.set_shared_draft(normalized.into());
            self.shared_dirty = false;
            ui.set_shared_dirty(false);
        }
        ui.set_shared_has_draft(self.shared.draft.is_some());
        ui.set_shared_enabled(self.shared.enabled);
        ui.set_shared_auto_apply(self.shared.auto_apply);
        let targets: Vec<SharedTargetRow> = self
            .shared
            .targets
            .iter()
            .map(|item| SharedTargetRow {
                key: item.key.as_str().into(),
                label: item.label.as_str().into(),
                path: item.path.as_str().into(),
                initialized: item.initialized,
                selected: self.shared.selected.contains(&item.key),
            })
            .collect();
        let selected_count = targets.iter().filter(|t| t.selected).count();
        let all_selected = !targets.is_empty() && selected_count == targets.len();
        let has_init_selected = targets.iter().any(|t| t.selected && t.initialized);
        ui.set_shared_selected_count(selected_count as i32);
        ui.set_shared_all_selected(all_selected);
        ui.set_shared_has_initialized_selected(has_init_selected);
        ui.set_shared_targets(model(targets));

        let changes: Vec<SharedChangeRow> = self
            .shared
            .changes
            .iter()
            .map(|c| SharedChangeRow {
                key: c.key.as_str().into(),
                path: c.path.as_str().into(),
                before: c.before.as_deref().unwrap_or("文件尚不存在").into(),
                after: c.after.as_deref().unwrap_or_default().into(),
                error: c.error.as_deref().unwrap_or_default().into(),
                has_token: c.token.is_some(),
            })
            .collect();
        ui.set_shared_has_applicable(changes.iter().any(|c| c.has_token));
        ui.set_shared_changes(model(changes));

        let has_conflict = self.shared.conflict.is_some() && self.shared.conflict_token.is_some();
        ui.set_shared_has_conflict(has_conflict);
        ui.set_shared_conflict(self.shared.conflict.as_deref().unwrap_or_default().into());
    }

    fn update_local_dirty(&mut self, ui: &InstructionsUi<'_>, text: &str) {
        let base = self
            .local
            .content
            .as_deref()
            .map(normalize_lines)
            .unwrap_or_default();
        let norm = normalize_lines(text);
        self.local_dirty = norm != base || self.local.selected.as_ref().is_some_and(|s| !s.exists);
        ui.set_local_lines(count_lines(&norm));
        ui.set_local_chars(norm.chars().count() as i32);
        ui.set_dirty(self.local_dirty);
    }

    fn update_shared_dirty(&mut self, ui: &InstructionsUi<'_>, text: &str) {
        let base = self
            .shared
            .draft
            .as_deref()
            .map(normalize_lines)
            .unwrap_or_default();
        let norm = normalize_lines(text);
        self.shared_dirty = norm != base;
        ui.set_shared_dirty(self.shared_dirty);
        ui.set_shared_lines(count_lines(&norm));
        ui.set_shared_chars(norm.chars().count() as i32);
    }
}

pub(super) fn install(window: &AppWindow, state: &Rc<RefCell<RuntimeState>>) {
    let ui = window.global::<InstructionsUi>();
    ui.set_providers(model(
        toolbox::PROVIDERS
            .iter()
            .map(|(_, label)| (*label).into())
            .collect(),
    ));

    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_command(move |action, arg| {
        if let Some(window) = weak.upgrade() {
            shared
                .borrow_mut()
                .instructions_command(&window, action.as_str(), arg.as_str());
        }
    });

    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_shared_command(move |action, arg| {
        if let Some(window) = weak.upgrade() {
            shared
                .borrow_mut()
                .shared_instructions_command(&window, action.as_str(), arg.as_str());
        }
    });

    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_draft_edited(move |text| {
        if let Some(window) = weak.upgrade() {
            let ui = window.global::<InstructionsUi>();
            shared
                .borrow_mut()
                .instructions
                .update_shared_dirty(&ui, text.as_str());
        }
    });

    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_content_edited(move |text| {
        if let Some(window) = weak.upgrade() {
            let ui = window.global::<InstructionsUi>();
            shared
                .borrow_mut()
                .instructions
                .update_local_dirty(&ui, text.as_str());
        }
    });

    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_search_edited(move |_text| {
        if let Some(window) = weak.upgrade() {
            let ui = window.global::<InstructionsUi>();
            shared.borrow().instructions.render_local_entries(&ui);
        }
    });
}

impl RuntimeState {
    pub(super) fn enter_instructions(&mut self, window: &AppWindow) {
        let ui = window.global::<InstructionsUi>();
        let available = !matches!(self.mode, DataMode::ReadOnly(_));
        ui.set_available(available);
        ui.set_demo(matches!(self.mode, DataMode::Demo));
        if !available {
            return;
        }
        if ui.get_shared_tab() {
            if !self.instructions.loaded_shared {
                self.instructions.replace_shared_draft = true;
                self.instructions.dispatch(
                    &ui,
                    &self.mode,
                    Request::Shared(shared_ops::Action::Load),
                );
            }
        } else if !self.instructions.loaded_local {
            let provider = toolbox::PROVIDERS[self.instructions.provider_index]
                .0
                .to_owned();
            self.instructions.replace_local_content = true;
            self.instructions.dispatch(
                &ui,
                &self.mode,
                Request::Instructions(local_ops::Action::List { provider }),
            );
        }
    }

    pub(super) fn guard_leave_instructions(&mut self, window: &AppWindow, target: Page) -> bool {
        let ui = window.global::<InstructionsUi>();
        if !self.instructions.has_unsaved(&ui) {
            return true;
        }
        self.instructions.set_confirm(
            &ui,
            PendingAction::LeavePage(target),
            "leave-page",
            "未保存的指令修改",
            "当前页面有未保存的指令内容，离开后将放弃这些更改，确定继续？",
            "放弃并离开",
        );
        false
    }

    pub(super) fn poll_instructions(&mut self, window: &AppWindow) {
        let ui = window.global::<InstructionsUi>();
        if let Some(result) = receive(&mut self.instructions.job) {
            ui.set_busy(false);
            match result {
                Ok(Response::Instructions(view)) => {
                    let pending_import = self.instructions.import_local_pending;
                    self.instructions.import_local_pending = false;
                    self.instructions.render_local(&ui, view);
                    if pending_import {
                        if let Some(content) = self.instructions.local.content.as_deref() {
                            let text = normalize_lines(content);
                            ui.set_shared_draft(text.as_str().into());
                            self.instructions.update_shared_dirty(&ui, &text);
                            ui.set_notice("已从本机当前指令文件导入内容".into());
                        } else {
                            ui.set_error("当前工具尚未存在可导入的指令文件".into());
                        }
                    }
                }
                Ok(Response::Shared(view)) => {
                    self.instructions.last_poll = Some(std::time::Instant::now());
                    self.instructions.render_shared(&ui, view);
                }
                Ok(_) => {}
                Err(error) => {
                    self.instructions.import_local_pending = false;
                    self.instructions.replace_local_content = false;
                    self.instructions.replace_shared_draft = false;
                    ui.set_error(error.into());
                }
            }
            return;
        }
        // Background poll for remote WebDAV master doc updates when enabled.
        if !matches!(self.mode, DataMode::Demo | DataMode::ReadOnly(_))
            && self.instructions.loaded_shared
            && self.instructions.shared.enabled
            && !self.instructions.shared_dirty
            && self.instructions.job.is_none()
            && self
                .instructions
                .last_poll
                .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(120))
        {
            self.instructions.last_poll = Some(std::time::Instant::now());
            self.instructions.replace_shared_draft = true;
            self.instructions
                .dispatch(&ui, &self.mode, Request::Shared(shared_ops::Action::Poll));
        }
    }

    fn instructions_command(&mut self, window: &AppWindow, action: &str, arg: &str) {
        let ui = window.global::<InstructionsUi>();
        if matches!(self.mode, DataMode::ReadOnly(_)) {
            return;
        }
        match action {
            "confirm-cancel" => {
                self.instructions.clear_confirm(&ui);
                return;
            }
            "confirm-accept" => {
                let Some(pending) = self.instructions.pending.take() else {
                    self.instructions.clear_confirm(&ui);
                    return;
                };
                self.instructions.clear_confirm(&ui);
                self.run_confirmed_instruction(window, pending);
                return;
            }
            "subtab" => {
                let want_shared = arg == "0";
                if want_shared == ui.get_shared_tab() {
                    return;
                }
                if self.instructions.has_unsaved(&ui) {
                    self.instructions.set_confirm(
                        &ui,
                        PendingAction::LeaveSubtab(want_shared),
                        "leave-subtab",
                        "未保存的指令修改",
                        "当前标签页有未保存的指令内容，切换后将放弃这些更改，确定继续？",
                        "放弃并切换",
                    );
                    return;
                }
                self.switch_instruction_subtab(window, want_shared);
                return;
            }
            _ => {}
        }

        if self.instructions.job.is_some() {
            return;
        }

        match action {
            "provider" => {
                let Ok(index) = arg.parse::<usize>() else {
                    return;
                };
                if index >= toolbox::PROVIDERS.len() || index == self.instructions.provider_index {
                    return;
                }
                if self.instructions.local_dirty {
                    self.instructions.set_confirm(
                        &ui,
                        PendingAction::LeaveProvider(index),
                        "leave-provider",
                        "未保存的指令修改",
                        "切换工具将放弃当前未保存的指令内容，确定继续？",
                        "放弃并切换",
                    );
                    return;
                }
                self.switch_instruction_provider(window, index);
            }
            "refresh" => {
                let provider = toolbox::PROVIDERS[self.instructions.provider_index]
                    .0
                    .to_owned();
                self.instructions.replace_local_content = true;
                ui.set_creating(false);
                ui.set_renaming(false);
                self.instructions.dispatch(
                    &ui,
                    &self.mode,
                    Request::Instructions(local_ops::Action::List { provider }),
                );
            }
            "select" => {
                let Some(entry) = self
                    .instructions
                    .local
                    .entries
                    .iter()
                    .find(|item| entry_key(&item.id) == arg)
                    .cloned()
                else {
                    return;
                };
                if self.instructions.local_dirty && ui.get_selected_key().as_str() != arg {
                    self.instructions.set_confirm(
                        &ui,
                        PendingAction::LeaveFile(arg.to_owned()),
                        "leave-file",
                        "未保存的指令修改",
                        "切换文件将放弃当前未保存的指令内容，确定继续？",
                        "放弃并切换",
                    );
                    return;
                }
                ui.set_creating(false);
                ui.set_renaming(false);
                self.instructions.replace_local_content = true;
                self.instructions.dispatch(
                    &ui,
                    &self.mode,
                    Request::Instructions(local_ops::Action::Select(entry.id)),
                );
            }
            "root" => {
                if let Ok(index) = arg.parse::<usize>() {
                    if index < self.instructions.local.roots.len() {
                        self.instructions.root_index = index;
                        ui.set_root_index(index as i32);
                    }
                }
            }
            "new-begin" => {
                ui.set_creating(true);
                ui.set_renaming(false);
                ui.set_new_name(Default::default());
                ui.set_error(Default::default());
                ui.set_notice(Default::default());
            }
            "new-cancel" => {
                ui.set_creating(false);
                ui.set_new_name(Default::default());
            }
            "new-create" => {
                let mut name = ui.get_new_name().trim().to_owned();
                if name.is_empty() {
                    ui.set_error("请输入文件名".into());
                    return;
                }
                if !name.to_lowercase().ends_with(".md") {
                    name.push_str(".md");
                }
                let provider = toolbox::PROVIDERS[self.instructions.provider_index]
                    .0
                    .to_owned();
                let root = self
                    .instructions
                    .local
                    .roots
                    .get(self.instructions.root_index)
                    .cloned()
                    .unwrap_or_else(|| format!("{provider}-instructions"));
                ui.set_creating(false);
                self.instructions.replace_local_content = true;
                self.instructions.dispatch(
                    &ui,
                    &self.mode,
                    Request::Instructions(local_ops::Action::Prepare {
                        provider,
                        root,
                        name,
                    }),
                );
            }
            "save" => {
                let Some(selected) = self.instructions.local.selected.clone() else {
                    return;
                };
                let content = ui.get_content().to_string();
                let expected = self.instructions.local.content.clone();
                self.instructions.replace_local_content = true;
                self.instructions.dispatch(
                    &ui,
                    &self.mode,
                    Request::Instructions(local_ops::Action::Save {
                        id: selected.id,
                        expected,
                        content,
                    }),
                );
            }
            "toggle-ref" => {
                let Some(selected) = self.instructions.local.selected.clone() else {
                    return;
                };
                let content = ui.get_content().to_string();
                let expected = self.instructions.local.content.clone();
                let enabled = !self.instructions.local.referenced;
                let target_main = self
                    .instructions
                    .local
                    .available_mains
                    .get(ui.get_selected_main_index().max(0) as usize)
                    .cloned();
                self.instructions.replace_local_content = true;
                self.instructions.dispatch(
                    &ui,
                    &self.mode,
                    Request::Instructions(local_ops::Action::Reference {
                        id: selected.id,
                        expected,
                        content,
                        enabled,
                        target_main,
                    }),
                );
            }
            "rename-begin" => {
                let Some(selected) = self.instructions.local.selected.as_ref() else {
                    return;
                };
                ui.set_renaming(true);
                ui.set_rename_name(selected.id.name.as_str().into());
            }
            "rename-cancel" => {
                ui.set_renaming(false);
            }
            "rename-save" => {
                let Some(selected) = self.instructions.local.selected.clone() else {
                    return;
                };
                let Some(expected) = self.instructions.local.content.clone() else {
                    ui.set_error("请先保存文件后再重命名".into());
                    return;
                };
                let mut name = ui.get_rename_name().trim().to_owned();
                if !name.to_lowercase().ends_with(".md") {
                    name.push_str(".md");
                }
                ui.set_renaming(false);
                self.instructions.replace_local_content = true;
                self.instructions.dispatch(
                    &ui,
                    &self.mode,
                    Request::Instructions(local_ops::Action::Rename {
                        id: selected.id,
                        expected,
                        name,
                    }),
                );
            }
            "delete-confirm" => {
                let Some(selected) = self.instructions.local.selected.as_ref() else {
                    return;
                };
                self.instructions.set_confirm(
                    &ui,
                    PendingAction::Delete,
                    "delete",
                    "删除本地指令文件",
                    &format!("确定删除本地指令文件「{}」？", selected.id.name),
                    "确认删除",
                );
            }
            "copy-path" => {
                let path = ui.get_selected_path().to_string();
                if !path.is_empty() {
                    self.notify(window, copy_text(path));
                }
            }
            _ => {}
        }
    }

    fn run_confirmed_instruction(&mut self, window: &AppWindow, pending: PendingAction) {
        let ui = window.global::<InstructionsUi>();
        match pending {
            PendingAction::LeaveSubtab(want_shared) => {
                self.instructions.local_dirty = false;
                self.instructions.shared_dirty = false;
                ui.set_dirty(false);
                ui.set_shared_dirty(false);
                self.switch_instruction_subtab(window, want_shared);
            }
            PendingAction::LeaveProvider(index) => {
                self.instructions.local_dirty = false;
                ui.set_dirty(false);
                self.switch_instruction_provider(window, index);
            }
            PendingAction::LeaveFile(key) => {
                self.instructions.local_dirty = false;
                ui.set_dirty(false);
                self.instructions_command(window, "select", &key);
            }
            PendingAction::LeavePage(target) => {
                self.instructions.local_dirty = false;
                self.instructions.shared_dirty = false;
                ui.set_dirty(false);
                ui.set_shared_dirty(false);
                self.navigate(window, target);
            }
            PendingAction::Delete => {
                let Some(selected) = self.instructions.local.selected.clone() else {
                    return;
                };
                let Some(expected) = self.instructions.local.content.clone() else {
                    return;
                };
                self.instructions.replace_local_content = true;
                self.instructions.dispatch(
                    &ui,
                    &self.mode,
                    Request::Instructions(local_ops::Action::Delete {
                        id: selected.id,
                        expected,
                    }),
                );
            }
            PendingAction::Restore(key) => {
                self.instructions.dispatch(
                    &ui,
                    &self.mode,
                    Request::Shared(shared_ops::Action::Restore { key }),
                );
            }
        }
    }

    fn switch_instruction_subtab(&mut self, window: &AppWindow, want_shared: bool) {
        let ui = window.global::<InstructionsUi>();
        ui.set_shared_tab(want_shared);
        ui.set_error(Default::default());
        ui.set_notice(Default::default());
        self.enter_instructions(window);
    }

    fn switch_instruction_provider(&mut self, window: &AppWindow, index: usize) {
        let ui = window.global::<InstructionsUi>();
        self.instructions.provider_index = index;
        self.instructions.root_index = 0;
        ui.set_provider_index(index as i32);
        ui.set_creating(false);
        ui.set_renaming(false);
        let provider = toolbox::PROVIDERS[index].0.to_owned();
        self.instructions.replace_local_content = true;
        self.instructions.dispatch(
            &ui,
            &self.mode,
            Request::Instructions(local_ops::Action::List { provider }),
        );
    }

    fn shared_instructions_command(&mut self, window: &AppWindow, action: &str, arg: &str) {
        let ui = window.global::<InstructionsUi>();
        if matches!(self.mode, DataMode::ReadOnly(_)) || self.instructions.job.is_some() {
            return;
        }
        match action {
            "load" => {
                self.instructions.replace_shared_draft = true;
                self.instructions.dispatch(
                    &ui,
                    &self.mode,
                    Request::Shared(shared_ops::Action::Load),
                );
            }
            "save" => {
                let draft = ui.get_shared_draft().to_string();
                let markdown = if self
                    .instructions
                    .shared
                    .draft
                    .as_deref()
                    .is_some_and(|raw| raw.contains("\r\n"))
                {
                    normalize_lines(&draft).replace('\n', "\r\n")
                } else {
                    draft
                };
                let expected = self.instructions.shared.draft.clone();
                self.instructions.replace_shared_draft = true;
                self.instructions.dispatch(
                    &ui,
                    &self.mode,
                    Request::Shared(shared_ops::Action::Save { markdown, expected }),
                );
            }
            "import-local" => {
                if let Some(content) = self.instructions.local.content.as_deref() {
                    let text = normalize_lines(content);
                    ui.set_shared_draft(text.as_str().into());
                    self.instructions.update_shared_dirty(&ui, &text);
                    ui.set_notice("已从本机当前指令文件导入内容".into());
                } else {
                    let provider = toolbox::PROVIDERS[self.instructions.provider_index]
                        .0
                        .to_owned();
                    self.instructions.import_local_pending = true;
                    self.instructions.replace_local_content = true;
                    self.instructions.dispatch(
                        &ui,
                        &self.mode,
                        Request::Instructions(local_ops::Action::List { provider }),
                    );
                }
            }
            "toggle-enabled" => {
                let enabled = arg == "1";
                let selected = self.instructions.shared.selected.clone();
                self.instructions.replace_shared_draft = !self.instructions.shared_dirty;
                self.instructions.dispatch(
                    &ui,
                    &self.mode,
                    Request::Shared(shared_ops::Action::Configure {
                        enabled,
                        auto_apply: if enabled {
                            self.instructions.shared.auto_apply
                        } else {
                            false
                        },
                        selected,
                    }),
                );
            }
            "toggle-auto" => {
                let auto_apply = arg == "1";
                let selected = self.instructions.shared.selected.clone();
                self.instructions.replace_shared_draft = !self.instructions.shared_dirty;
                self.instructions.dispatch(
                    &ui,
                    &self.mode,
                    Request::Shared(shared_ops::Action::Configure {
                        enabled: self.instructions.shared.enabled,
                        auto_apply,
                        selected,
                    }),
                );
            }
            "toggle-target" => {
                let mut selected = self.instructions.shared.selected.clone();
                if let Some(pos) = selected.iter().position(|item| item == arg) {
                    selected.remove(pos);
                } else {
                    selected.push(arg.to_owned());
                }
                self.instructions.replace_shared_draft = !self.instructions.shared_dirty;
                self.instructions.dispatch(
                    &ui,
                    &self.mode,
                    Request::Shared(shared_ops::Action::Configure {
                        enabled: self.instructions.shared.enabled,
                        auto_apply: self.instructions.shared.auto_apply,
                        selected,
                    }),
                );
            }
            "select-all" => {
                let all_selected = !self.instructions.shared.targets.is_empty()
                    && self
                        .instructions
                        .shared
                        .targets
                        .iter()
                        .all(|t| self.instructions.shared.selected.contains(&t.key));
                let selected = if all_selected {
                    Vec::new()
                } else {
                    self.instructions
                        .shared
                        .targets
                        .iter()
                        .map(|t| t.key.clone())
                        .collect()
                };
                self.instructions.replace_shared_draft = !self.instructions.shared_dirty;
                self.instructions.dispatch(
                    &ui,
                    &self.mode,
                    Request::Shared(shared_ops::Action::Configure {
                        enabled: self.instructions.shared.enabled,
                        auto_apply: self.instructions.shared.auto_apply,
                        selected,
                    }),
                );
            }
            "preview" => {
                self.instructions.dispatch(
                    &ui,
                    &self.mode,
                    Request::Shared(shared_ops::Action::Preview),
                );
            }
            "apply" => {
                let approved: BTreeMap<String, String> = self
                    .instructions
                    .shared
                    .changes
                    .iter()
                    .filter_map(|c| Some((c.key.clone(), c.token.clone()?)))
                    .collect();
                self.instructions.dispatch(
                    &ui,
                    &self.mode,
                    Request::Shared(shared_ops::Action::Apply { approved }),
                );
            }
            "quick-apply" => {
                self.instructions.dispatch(
                    &ui,
                    &self.mode,
                    Request::Shared(shared_ops::Action::QuickApply),
                );
            }
            "sync" => {
                self.instructions.replace_shared_draft = true;
                self.instructions.dispatch(
                    &ui,
                    &self.mode,
                    Request::Shared(shared_ops::Action::Sync { resolve: None }),
                );
            }
            "load-conflict" => {
                if let Some(conflict) = self.instructions.shared.conflict.as_deref() {
                    let text = normalize_lines(conflict);
                    ui.set_shared_draft(text.as_str().into());
                    self.instructions.update_shared_dirty(&ui, &text);
                }
            }
            "resolve-conflict" => {
                let resolve = self.instructions.shared.conflict_token.clone();
                self.instructions.replace_shared_draft = true;
                self.instructions.dispatch(
                    &ui,
                    &self.mode,
                    Request::Shared(shared_ops::Action::Sync { resolve }),
                );
            }
            "restore-confirm" => {
                let label = self
                    .instructions
                    .shared
                    .targets
                    .iter()
                    .find(|t| t.key == arg)
                    .map(|t| t.label.as_str())
                    .unwrap_or(arg);
                self.instructions.set_confirm(
                    &ui,
                    PendingAction::Restore(arg.to_owned()),
                    "restore",
                    "恢复备份版本",
                    &format!("确定将「{label}」恢复到上一次应用前的版本？"),
                    "恢复备份",
                );
            }
            _ => {}
        }
    }
}
