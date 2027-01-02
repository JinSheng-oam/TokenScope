use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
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
use crate::preferences::SkillPreferences;
use crate::toolbox::{self, skills as ops, Request, Response};
use crate::{
    AppWindow, Page, SkillAssetRow, SkillBatchErrorRow, SkillBudgetRow, SkillCandidateRow,
    SkillCardRow, SkillDeployRow, SkillDetectRow, SkillDiagRow, SkillGroupRow,
    SkillLocalCandidateRow, SkillManifestDiffRow, SkillMdBlock, SkillPresetRow, SkillTrashRow,
    SkillsUi,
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

fn parse_markdown_blocks(raw: &str) -> Vec<SkillMdBlock> {
    let body = strip_frontmatter(raw);
    if body.is_empty() {
        return Vec::new();
    }
    let mut blocks = Vec::new();
    let mut para: Vec<String> = Vec::new();
    let mut in_code = false;
    let mut code_lang = String::new();
    let mut code_lines: Vec<String> = Vec::new();

    let flush_para = |para: &mut Vec<String>, blocks: &mut Vec<SkillMdBlock>| {
        if !para.is_empty() {
            blocks.push(SkillMdBlock {
                kind: 0,
                text: para.join("\n").into(),
                lang: Default::default(),
            });
            para.clear();
        }
    };

    for line in body.lines() {
        let trimmed = line.trim_start();
        if let Some(fence) = trimmed.strip_prefix("```") {
            if in_code {
                blocks.push(SkillMdBlock {
                    kind: 6,
                    text: code_lines.join("\n").into(),
                    lang: code_lang.as_str().into(),
                });
                code_lines.clear();
                code_lang.clear();
                in_code = false;
            } else {
                flush_para(&mut para, &mut blocks);
                in_code = true;
                code_lang = fence.trim().to_owned();
            }
            continue;
        }
        if in_code {
            code_lines.push(line.to_owned());
            continue;
        }
        if trimmed.is_empty() {
            flush_para(&mut para, &mut blocks);
            continue;
        }
        if matches!(trimmed, "---" | "***" | "___") {
            flush_para(&mut para, &mut blocks);
            blocks.push(SkillMdBlock {
                kind: 7,
                text: Default::default(),
                lang: Default::default(),
            });
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("### ") {
            flush_para(&mut para, &mut blocks);
            blocks.push(SkillMdBlock {
                kind: 3,
                text: rest.trim().into(),
                lang: Default::default(),
            });
        } else if let Some(rest) = trimmed.strip_prefix("## ") {
            flush_para(&mut para, &mut blocks);
            blocks.push(SkillMdBlock {
                kind: 2,
                text: rest.trim().into(),
                lang: Default::default(),
            });
        } else if let Some(rest) = trimmed.strip_prefix("# ") {
            flush_para(&mut para, &mut blocks);
            blocks.push(SkillMdBlock {
                kind: 1,
                text: rest.trim().into(),
                lang: Default::default(),
            });
        } else if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        {
            flush_para(&mut para, &mut blocks);
            blocks.push(SkillMdBlock {
                kind: 4,
                text: rest.trim().into(),
                lang: Default::default(),
            });
        } else if let Some(rest) = trimmed.strip_prefix("> ") {
            flush_para(&mut para, &mut blocks);
            blocks.push(SkillMdBlock {
                kind: 5,
                text: rest.trim().into(),
                lang: Default::default(),
            });
        } else {
            para.push(line.to_owned());
        }
    }
    if in_code && !code_lines.is_empty() {
        blocks.push(SkillMdBlock {
            kind: 6,
            text: code_lines.join("\n").into(),
            lang: code_lang.as_str().into(),
        });
    }
    flush_para(&mut para, &mut blocks);
    blocks
}

fn format_timestamp_short(ms: i64) -> String {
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

fn default_managed(item: &ops::SkillDto) -> bool {
    if item.builtin {
        return false;
    }
    item.primary_id.provider == "library"
        || matches!(
            item.source.source_type.as_str(),
            "import" | "git" | "skills.sh"
        )
}

fn is_skill_managed(item: &ops::SkillDto, prefs: &SkillPreferences) -> bool {
    if item.builtin {
        return false;
    }
    prefs
        .management
        .get(&item.key)
        .copied()
        .unwrap_or_else(|| default_managed(item))
}

fn sync_modes_map(prefs: &SkillPreferences) -> HashMap<String, String> {
    toolbox::PROVIDERS
        .iter()
        .map(|(pid, _)| ((*pid).to_owned(), prefs.sync_mode_for(pid).to_owned()))
        .collect()
}

fn ai_is_configured(demo: bool) -> bool {
    if demo {
        return false;
    }
    let cfg = crate::ai_ops::load_config();
    if crate::ai_ops::is_codex_mode(&cfg.mode) {
        return !cfg.model.trim().is_empty();
    }
    !cfg.api_url.trim().is_empty() && !cfg.model.trim().is_empty()
}

fn summary_markdown(summary: &ops::SummaryDto) -> String {
    let mut parts = Vec::new();
    if !summary.overview.trim().is_empty() {
        parts.push(summary.overview.trim().to_owned());
    }
    if !summary.scenarios.trim().is_empty() {
        parts.push(format!("### 适用场景\n{}", summary.scenarios.trim()));
    }
    if !summary.usage_guide.trim().is_empty() {
        parts.push(format!("### 使用指南\n{}", summary.usage_guide.trim()));
    }
    parts.join("\n\n")
}

enum BatchEvent {
    State {
        key: String,
        name: String,
        state: &'static str,
    },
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
    detect_rows: Vec<(ops::DetectedSourceDto, bool)>,
    loaded: bool,
    detail_key: Option<String>,
    detail_original: Option<String>,
    detail_dirty: bool,
    pending_leave_page: Option<Page>,
    removal_key: String,
    removal_paths: Vec<String>,
    manifest_json: String,
    copy_manifest_after_export: bool,
    selected_keys: HashSet<String>,
    local_selected_keys: HashSet<String>,
    batch_rx: Option<mpsc::Receiver<BatchEvent>>,
    batch_cancel: Option<Arc<AtomicBool>>,
    batch_states: HashMap<String, (String, String)>,
    batch_running_names: BTreeMap<String, String>,
    batch_total: usize,
    batch_done: usize,
    batch_ok: usize,
    batch_fail: usize,
    batch_error_rows: Vec<(String, String, String)>,
}

impl SkillsState {
    pub(super) fn reset(&mut self, window: &AppWindow, mode: &DataMode) {
        self.job = None;
        self.items.clear();
        self.installed_providers.clear();
        self.updates.clear();
        self.candidates.clear();
        self.detect_rows.clear();
        self.loaded = false;
        self.detail_key = None;
        self.detail_original = None;
        self.detail_dirty = false;
        self.pending_leave_page = None;
        self.removal_key.clear();
        self.removal_paths.clear();
        self.manifest_json.clear();
        self.copy_manifest_after_export = false;
        self.selected_keys.clear();
        self.local_selected_keys.clear();
        if let Some(cancel) = self.batch_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.batch_rx = None;
        self.batch_states.clear();
        self.batch_running_names.clear();
        self.batch_total = 0;
        self.batch_done = 0;
        self.batch_ok = 0;
        self.batch_fail = 0;
        self.batch_error_rows.clear();
        let ui = window.global::<SkillsUi>();
        ui.set_batch_running(false);
        ui.set_batch_total(0);
        ui.set_batch_done(0);
        ui.set_batch_ok(0);
        ui.set_batch_fail(0);
        ui.set_batch_has_failed(false);
        ui.set_batch_running_label(Default::default());
        ui.set_batch_error_rows(Default::default());
        ui.set_menu_open(false);
        ui.set_select_mode(false);
        ui.set_selected_count(0);
        ui.set_detail_confirm_close(false);
        ui.set_detail_leave_confirm(false);
        ui.set_purge_confirm_slot(Default::default());
        ui.set_batch_status(Default::default());
        ui.set_available(!matches!(mode, DataMode::ReadOnly(_)));
        ui.set_demo(matches!(mode, DataMode::Demo));
        ui.set_ai_configured(ai_is_configured(matches!(mode, DataMode::Demo)));
        ui.set_busy(false);
        ui.set_loaded(false);
        ui.set_notice(Default::default());
        ui.set_error(Default::default());
        ui.set_panel(Default::default());
        ui.set_detail_open(false);
        ui.set_rows(Default::default());
        ui.set_groups(Default::default());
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

    fn apply_prefs_to_ui(&self, ui: &SkillsUi<'_>, prefs: &SkillPreferences) {
        ui.set_view_mode(match prefs.view_mode.as_str() {
            "list" => 1,
            "grouped" => 2,
            _ => 0,
        });
        ui.set_sort_index(prefs.sort_mode as i32);
        ui.set_sync_codex(prefs.sync_mode_for("codex").into());
        ui.set_sync_claude(prefs.sync_mode_for("claude").into());
        ui.set_sync_ag(prefs.sync_mode_for("antigravity").into());
        ui.set_sync_pi(prefs.sync_mode_for("pi").into());
        ui.set_sync_dsh(prefs.sync_mode_for("deepseek").into());
        ui.set_last_checked_label(
            prefs
                .last_checked_at_ms
                .map(format_timestamp_short)
                .unwrap_or_default()
                .into(),
        );
    }

    fn render_local_import(&self, ui: &SkillsUi<'_>, prefs: &SkillPreferences) {
        let query = ui.get_local_import_search().trim().to_lowercase();
        let rows: Vec<SkillLocalCandidateRow> = self
            .items
            .iter()
            .filter(|i| !i.builtin && !is_skill_managed(i, prefs))
            .filter(|i| {
                query.is_empty()
                    || i.name.to_lowercase().contains(&query)
                    || i.path.to_lowercase().contains(&query)
            })
            .map(|i| SkillLocalCandidateRow {
                key: i.key.as_str().into(),
                name: i.name.as_str().into(),
                path: i.path.as_str().into(),
                source_group: i.source.source_group.as_str().into(),
                selected: self.local_selected_keys.contains(&i.key),
            })
            .collect();
        ui.set_local_import_rows(model(rows));
    }

    fn render_health_budget(&self, ui: &SkillsUi<'_>) {
        let mut budgets = Vec::new();
        let mut max_tokens = 1usize;
        let mut raw = Vec::new();
        for (pid, label) in toolbox::PROVIDERS {
            let mut count = 0usize;
            let mut fm = 0usize;
            let mut total = 0usize;
            for item in &self.items {
                if item.builtin {
                    continue;
                }
                if item
                    .deployments
                    .iter()
                    .any(|d| d.provider == pid && d.enabled)
                {
                    count += 1;
                    fm += item.frontmatter_tokens;
                    total += item.total_tokens;
                }
            }
            max_tokens = max_tokens.max(fm);
            raw.push((pid, label, count, fm, total));
        }
        let denom = max_tokens.max(1200) as f32;
        for (pid, label, count, fm, total) in raw {
            budgets.push(SkillBudgetRow {
                provider: pid.into(),
                label: label.into(),
                count: count as i32,
                frontmatter_tokens: fm as i32,
                total_tokens: total as i32,
                fraction: (fm as f32 / denom).clamp(0.0, 1.0),
            });
        }
        ui.set_budget_rows(model(budgets));

        let mut diags = Vec::new();
        for item in &self.items {
            if item.builtin {
                continue;
            }
            for d in &item.diagnostics {
                diags.push(SkillDiagRow {
                    key: item.key.as_str().into(),
                    name: item.name.as_str().into(),
                    severity: d.severity.as_str().into(),
                    message: d.message.as_str().into(),
                });
            }
        }
        ui.set_diag_rows(model(diags));
    }

    fn render_detect_rows(&self, ui: &SkillsUi<'_>) {
        let rows: Vec<SkillDetectRow> = self
            .detect_rows
            .iter()
            .map(|(d, sel)| SkillDetectRow {
                key: d.key.as_str().into(),
                name: d.id.name.as_str().into(),
                detected_source: d.detected_source.as_deref().unwrap_or_default().into(),
                detected_via: d.detected_via.as_deref().unwrap_or_default().into(),
                error: d.error.as_deref().unwrap_or_default().into(),
                selected: *sel && d.detected_source.is_some(),
            })
            .collect();
        ui.set_detect_rows(model(rows));
    }

    fn build_card_row(&self, item: &ops::SkillDto, prefs: &SkillPreferences) -> SkillCardRow {
        let is_on = |p: &str| {
            item.deployments
                .iter()
                .any(|d| d.provider == p && d.enabled)
        };
        let is_link = |p: &str| {
            item.deployments
                .iter()
                .any(|d| d.provider == p && d.enabled && d.linked)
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
        let (batch_state, batch_error) = self
            .batch_states
            .get(&item.key)
            .cloned()
            .unwrap_or_default();
        let last_updated = prefs
            .last_updated
            .get(&item.key)
            .copied()
            .map(format_timestamp_short)
            .unwrap_or_default();
        let can_check_update = !item.builtin
            && is_remote_source(&item.source.source_type, item.source.source_ref.as_deref());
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
            token_detail: format!(
                "常驻 {} · 全量 {}",
                item.frontmatter_tokens, item.total_tokens
            )
            .into(),
            enabled: item.enabled,
            managed: is_skill_managed(item, prefs),
            builtin: item.builtin,
            editable: item.editable,
            linked: item.linked,
            has_diag: item.diagnostics_count > 0,
            diag_severity: item.diag_severity.as_str().into(),
            diag_text: item.diagnostics_text.as_str().into(),
            has_summary,
            summary_stale,
            update_status: update_status.into(),
            update_detail: update_detail.into(),
            last_updated: last_updated.into(),
            batch_state: batch_state.into(),
            batch_error: batch_error.into(),
            can_check_update,
            version: item.version.as_deref().unwrap_or_default().into(),
            selected: self.selected_keys.contains(&item.key),
            codex: is_on("codex"),
            claude: is_on("claude"),
            antigravity: is_on("antigravity"),
            pi: is_on("pi"),
            deepseek: is_on("deepseek"),
            codex_link: is_link("codex"),
            claude_link: is_link("claude"),
            ag_link: is_link("antigravity"),
            pi_link: is_link("pi"),
            dsh_link: is_link("deepseek"),
        }
    }

    fn render_list(&self, ui: &SkillsUi<'_>, prefs: &SkillPreferences) {
        self.apply_prefs_to_ui(ui, prefs);
        let query = ui.get_search().trim().to_lowercase();
        let status = ui.get_status_filter();
        let source = ui.get_source_filter();
        let ai_filter = ui.get_ai_filter();
        let provider_filter = ui.get_provider_filter();
        let show_builtin = ui.get_show_builtin();
        let mgmt_view = ui.get_management_view();

        let has_tool = |pid: &str| self.installed_providers.iter().any(|p| p == pid);
        ui.set_has_codex(has_tool("codex"));
        ui.set_has_claude(has_tool("claude"));
        ui.set_has_antigravity(has_tool("antigravity"));
        ui.set_has_pi(has_tool("pi"));
        ui.set_has_deepseek(has_tool("deepseek"));

        let (scope_id, scope_label) = match provider_filter {
            1 => ("codex", "Codex"),
            2 => ("claude", "Claude Code"),
            3 => ("antigravity", "Antigravity"),
            4 => ("pi", "Pi Agent"),
            5 => ("deepseek", "DeepSeek Harness"),
            _ => ("", ""),
        };
        ui.set_scope_provider_id(scope_id.into());
        ui.set_scope_provider_label(scope_label.into());
        ui.set_scope_sync_mode(if scope_id.is_empty() {
            "link".into()
        } else {
            prefs.sync_mode_for(scope_id).into()
        });

        let managed_count = self
            .items
            .iter()
            .filter(|i| !i.builtin && is_skill_managed(i, prefs))
            .count();
        let unmanaged_count = self
            .items
            .iter()
            .filter(|i| !i.builtin && !is_skill_managed(i, prefs))
            .count();
        ui.set_managed_count(managed_count as i32);
        ui.set_unmanaged_count(unmanaged_count as i32);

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

        let provider_key = (!scope_id.is_empty()).then_some(scope_id);

        let mut matched: Vec<&ops::SkillDto> = self
            .items
            .iter()
            .filter(|item| {
                if !show_builtin && item.builtin {
                    return false;
                }
                if !item.builtin {
                    let managed = is_skill_managed(item, prefs);
                    if mgmt_view == 0 && !managed {
                        return false;
                    }
                    if mgmt_view == 1 && managed {
                        return false;
                    }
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
            .collect();

        match prefs.sort_mode {
            1 => matched.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            2 => matched.sort_by(|a, b| b.name.to_lowercase().cmp(&a.name.to_lowercase())),
            3 => matched.sort_by(|a, b| {
                b.total_tokens
                    .cmp(&a.total_tokens)
                    .then_with(|| a.name.cmp(&b.name))
            }),
            4 => {
                matched.sort_by(|a, b| b.enabled.cmp(&a.enabled).then_with(|| a.name.cmp(&b.name)))
            }
            5 => {
                matched.sort_by(|a, b| a.enabled.cmp(&b.enabled).then_with(|| a.name.cmp(&b.name)))
            }
            6 => matched.sort_by(|a, b| {
                let ta = prefs.last_updated.get(&a.key).copied().unwrap_or(0);
                let tb = prefs.last_updated.get(&b.key).copied().unwrap_or(0);
                tb.cmp(&ta).then_with(|| a.name.cmp(&b.name))
            }),
            _ => {}
        }

        let rows: Vec<SkillCardRow> = matched
            .iter()
            .map(|item| self.build_card_row(item, prefs))
            .collect();

        let mut grouped: BTreeMap<String, Vec<SkillCardRow>> = BTreeMap::new();
        for row in &rows {
            grouped
                .entry(row.source_group.to_string())
                .or_default()
                .push(row.clone());
        }
        let groups: Vec<SkillGroupRow> = grouped
            .into_iter()
            .map(|(group_key, grp_rows)| {
                let expanded = !prefs.collapsed_groups.iter().any(|g| g == &group_key);
                SkillGroupRow {
                    count: grp_rows.len() as i32,
                    label: group_key.as_str().into(),
                    group_key: group_key.into(),
                    expanded,
                    rows: model(grp_rows),
                }
            })
            .collect();

        ui.set_total_count(total as i32);
        ui.set_enabled_count(enabled_total as i32);
        ui.set_updatable_count(updatable_total as i32);
        ui.set_diag_count(diag_total as i32);
        ui.set_selected_count(self.selected_keys.len() as i32);
        ui.set_rows(model(rows));
        ui.set_groups(model(groups));
        self.render_health_budget(ui);
        if ui.get_panel() == "local-import" {
            self.render_local_import(ui, prefs);
        }
    }

    fn render_detail(&mut self, ui: &SkillsUi<'_>, prefs: &SkillPreferences) {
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
        ui.set_detail_managed(is_skill_managed(item, prefs));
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
        let mut fm_parts = Vec::new();
        if let Some(v) = item.version.as_deref().filter(|s| !s.is_empty()) {
            fm_parts.push(format!("版本 {v}"));
        }
        if let Some(m) = item.model.as_deref().filter(|s| !s.is_empty()) {
            fm_parts.push(format!("模型 {m}"));
        }
        if let Some(l) = item.license.as_deref().filter(|s| !s.is_empty()) {
            fm_parts.push(format!("许可 {l}"));
        }
        if !item.allowed_tools.is_empty() {
            fm_parts.push(format!("工具 {}", item.allowed_tools.join(", ")));
        }
        if !item.tags.is_empty() {
            fm_parts.push(format!("标签 {}", item.tags.join(", ")));
        }
        ui.set_detail_meta_text(fm_parts.join(" · ").into());
        ui.set_detail_token_label(format!("~{} tok", item.total_tokens).into());
        ui.set_detail_token_detail(
            format!(
                "常驻 {} · 正文 {} · 全量 {}",
                item.frontmatter_tokens, item.body_tokens, item.total_tokens
            )
            .into(),
        );
        ui.set_detail_last_updated(
            prefs
                .last_updated
                .get(&item.key)
                .copied()
                .map(format_timestamp_short)
                .unwrap_or_default()
                .into(),
        );
        let (update_status, update_detail) =
            self.updates.get(&item.key).cloned().unwrap_or_default();
        ui.set_detail_update_status(update_status.into());
        ui.set_detail_update_detail(update_detail.into());
        ui.set_detail_can_update(
            !item.builtin
                && is_remote_source(&item.source.source_type, item.source.source_ref.as_deref()),
        );
        let (b_state, b_err) = self
            .batch_states
            .get(&item.key)
            .cloned()
            .unwrap_or_default();
        ui.set_detail_batch_state(b_state.into());
        ui.set_detail_batch_error(b_err.into());
        ui.set_detail_diag(item.diagnostics_text.as_str().into());
        ui.set_detail_editable(item.editable);
        ui.set_detail_builtin(item.builtin);
        if let Some(summary) = &item.summary {
            ui.set_detail_summary_brief(summary.brief.as_str().into());
            ui.set_detail_summary_overview(summary.overview.as_str().into());
            ui.set_detail_summary_scenarios(summary.scenarios.as_str().into());
            ui.set_detail_summary_usage(summary.usage_guide.as_str().into());
            ui.set_detail_summary_model(summary.model.as_str().into());
            ui.set_detail_summary_time(format_timestamp_short(summary.updated_at_ms).into());
            ui.set_detail_summary_stale(summary.stale);
            ui.set_detail_summary_blocks(model(parse_markdown_blocks(&summary_markdown(summary))));
        } else {
            ui.set_detail_summary_brief(Default::default());
            ui.set_detail_summary_overview(Default::default());
            ui.set_detail_summary_scenarios(Default::default());
            ui.set_detail_summary_usage(Default::default());
            ui.set_detail_summary_model(Default::default());
            ui.set_detail_summary_time(Default::default());
            ui.set_detail_summary_stale(false);
            ui.set_detail_summary_blocks(Default::default());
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
                        sync_mode: prefs.sync_mode_for(pid).into(),
                        editable: true,
                        builtin: item.builtin,
                        path: String::new().into(),
                    }
                })
            })
            .collect();
        ui.set_detail_deployments(model(deploys));
    }

    fn apply_response(&mut self, ui: &SkillsUi<'_>, prefs: &mut SkillPreferences, view: ops::View) {
        let mut prefs_dirty = false;
        self.items = view.items;
        self.installed_providers = view.installed_providers;
        self.loaded = true;
        ui.set_loaded(true);
        if !view.notice.is_empty() {
            ui.set_notice(view.notice.as_str().into());
        }
        if let Some(ts) = view.checked_at_ms {
            prefs.last_checked_at_ms = Some(ts);
            prefs_dirty = true;
        }
        for u in view.updates {
            if let Some(ts) = u.updated_at_ms {
                prefs.last_updated.insert(u.key.clone(), ts);
                prefs_dirty = true;
            }
            self.updates.insert(u.key, (u.status, u.detail));
        }
        if let Some(url) = view.detected_single {
            ui.set_detail_detected_source(url.as_str().into());
            ui.set_detail_adopt_input(url.as_str().into());
        }
        if !view.detected_sources.is_empty() {
            self.detect_rows = view
                .detected_sources
                .into_iter()
                .map(|d| {
                    let sel = d.detected_source.is_some();
                    (d, sel)
                })
                .collect();
            self.render_detect_rows(ui);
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
        if !view.trashed.is_empty() || (ui.get_panel() == "tools" && ui.get_tools_tab() == 2) {
            ui.set_trashed(model(
                view.trashed
                    .iter()
                    .map(|t| SkillTrashRow {
                        slot_path: t.slot_path.as_str().into(),
                        skill_name: t.skill_name.as_str().into(),
                        original_root: t.original_root_path.as_str().into(),
                        trashed_at: format_timestamp_short(t.trashed_at_ms).into(),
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
            ui.set_panel("tools".into());
            ui.set_tools_tab(4);
            if self.copy_manifest_after_export {
                self.copy_manifest_after_export = false;
                let _ = copy_text(self.manifest_json.clone());
                ui.set_notice("已生成并复制技能清单 JSON".into());
            }
        }
        if !view.manifest_preview.is_empty() {
            ui.set_manifest_preview(view.manifest_preview.as_str().into());
        }
        if !view.manifest_items.is_empty() {
            ui.set_manifest_items(model(
                view.manifest_items
                    .iter()
                    .map(|mi| SkillManifestDiffRow {
                        name: mi.name.as_str().into(),
                        status: mi.status.as_str().into(),
                        url: mi.url.as_deref().unwrap_or_default().into(),
                        subpath: mi.subpath.as_deref().unwrap_or_default().into(),
                    })
                    .collect(),
            ));
        }
        if !view.presets.is_empty() || (ui.get_panel() == "tools" && ui.get_tools_tab() == 3) {
            ui.set_presets(model(
                view.presets
                    .iter()
                    .map(|p| SkillPresetRow {
                        name: p.name.as_str().into(),
                        count: p.count as i32,
                        tokens_label: format!("~{} tok", p.estimated_tokens).into(),
                    })
                    .collect(),
            ));
        }
        if let Some(content) = view.selected_content {
            let norm = normalize_lines(&content);
            self.detail_original = Some(content.clone());
            self.detail_dirty = false;
            ui.set_detail_preview_text(strip_frontmatter(&content).into());
            ui.set_detail_preview_blocks(model(parse_markdown_blocks(&content)));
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
        let _ = prefs_dirty;
        self.render_list(ui, prefs);
        if self.detail_key.is_some() {
            self.render_detail(ui, prefs);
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
            let st = shared.borrow();
            st.skills.render_list(&ui, &st.preferences.skills);
        }
    });

    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_local_import_search_edited(move |_text| {
        if let Some(window) = weak.upgrade() {
            let ui = window.global::<SkillsUi>();
            let st = shared.borrow();
            st.skills.render_local_import(&ui, &st.preferences.skills);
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
    pub(super) fn guard_leave_skills(&mut self, window: &AppWindow, target: Page) -> bool {
        if !self.skills.detail_dirty {
            return true;
        }
        self.skills.pending_leave_page = Some(target);
        let ui = window.global::<SkillsUi>();
        ui.set_detail_open(true);
        ui.set_detail_leave_confirm(true);
        false
    }

    pub(super) fn enter_skills(&mut self, window: &AppWindow) {
        let ui = window.global::<SkillsUi>();
        let available = !matches!(self.mode, DataMode::ReadOnly(_));
        ui.set_available(available);
        ui.set_demo(matches!(self.mode, DataMode::Demo));
        ui.set_ai_configured(ai_is_configured(matches!(self.mode, DataMode::Demo)));
        self.skills.apply_prefs_to_ui(&ui, &self.preferences.skills);
        if available && !self.skills.loaded {
            self.skills.dispatch(&ui, &self.mode, ops::Action::List);
        }
    }

    pub(super) fn poll_skills(&mut self, window: &AppWindow) {
        let ui = window.global::<SkillsUi>();
        if let Some(result) = receive(&mut self.skills.job) {
            ui.set_busy(false);
            match result {
                Ok(Response::Skills(view)) => {
                    let prev_checked = self.preferences.skills.last_checked_at_ms;
                    let prev_updated_len = self.preferences.skills.last_updated.len();
                    let had_updates = !view.updates.is_empty();
                    self.skills
                        .apply_response(&ui, &mut self.preferences.skills, *view);
                    if self.preferences.skills.last_checked_at_ms != prev_checked
                        || self.preferences.skills.last_updated.len() != prev_updated_len
                        || had_updates
                    {
                        self.persist_preferences(window);
                    }
                }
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
                BatchEvent::State { key, name, state } => {
                    self.skills
                        .batch_states
                        .insert(key.clone(), (state.to_owned(), String::new()));
                    self.skills.batch_running_names.insert(key, name);
                    changed = true;
                }
                BatchEvent::Item { key, name, result } => {
                    self.skills.batch_done += 1;
                    self.skills.batch_running_names.remove(&key);
                    match result {
                        Ok(summary) => {
                            self.skills.batch_ok += 1;
                            self.skills.batch_states.remove(&key);
                            self.skills.batch_error_rows.retain(|(k, _, _)| k != &key);
                            if let Some(item) = self.skills.items.iter_mut().find(|i| i.key == key)
                            {
                                item.summary = Some(summary);
                            }
                            changed = true;
                        }
                        Err(err) => {
                            self.skills.batch_fail += 1;
                            self.skills
                                .batch_states
                                .insert(key.clone(), ("error".to_owned(), err.clone()));
                            self.skills.batch_error_rows.retain(|(k, _, _)| k != &key);
                            self.skills.batch_error_rows.push((key, name, err));
                            changed = true;
                        }
                    }
                    ui.set_batch_done(self.skills.batch_done as i32);
                    ui.set_batch_ok(self.skills.batch_ok as i32);
                    ui.set_batch_fail(self.skills.batch_fail as i32);
                    ui.set_batch_has_failed(!self.skills.batch_error_rows.is_empty());
                    ui.set_batch_error_rows(model(
                        self.skills
                            .batch_error_rows
                            .iter()
                            .map(|(k, n, e)| SkillBatchErrorRow {
                                key: k.as_str().into(),
                                name: n.as_str().into(),
                                error: e.as_str().into(),
                            })
                            .collect(),
                    ));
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
            let running_label = if self.skills.batch_running_names.is_empty() {
                String::new()
            } else {
                let names: Vec<_> = self
                    .skills
                    .batch_running_names
                    .values()
                    .take(4)
                    .cloned()
                    .collect();
                let total = self.skills.batch_running_names.len();
                if total > 4 {
                    format!("正在处理：{} 等 {} 项", names.join("、"), total)
                } else {
                    format!("正在处理：{}", names.join("、"))
                }
            };
            ui.set_batch_running_label(running_label.into());
        }
        if changed {
            self.skills.render_list(&ui, &self.preferences.skills);
            if self.skills.detail_key.is_some() {
                self.skills.render_detail(&ui, &self.preferences.skills);
            }
        }
        if let Some(cancelled) = finished {
            self.skills.batch_rx = None;
            self.skills.batch_cancel = None;
            self.skills.batch_running_names.clear();
            ui.set_batch_running(false);
            ui.set_batch_running_label(Default::default());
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
            .unwrap_or_else(|| self.preferences.skills.sync_mode_for(provider).to_owned());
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
            "mgmt-view" => {
                if let Ok(v) = arg.parse() {
                    ui.set_management_view(v);
                    self.skills.selected_keys.clear();
                    self.skills.render_list(&ui, &self.preferences.skills);
                }
            }
            "toggle-managed" => {
                if let Some(item) = self.skills.items.iter().find(|i| i.key == arg) {
                    if !item.builtin {
                        let next = !is_skill_managed(item, &self.preferences.skills);
                        self.preferences
                            .skills
                            .management
                            .insert(item.key.clone(), next);
                        self.persist_preferences(window);
                        ui.set_notice(
                            if next {
                                "已纳入统一管理"
                            } else {
                                "已移出统一管理"
                            }
                            .into(),
                        );
                        self.skills.render_list(&ui, &self.preferences.skills);
                        if self.skills.detail_key.as_deref() == Some(arg) {
                            self.skills.render_detail(&ui, &self.preferences.skills);
                        }
                    }
                }
            }
            "set-sync-pref" => {
                if let Some((pid, mode)) = arg.split_once(':') {
                    if matches!(mode, "link" | "copy") {
                        self.preferences
                            .skills
                            .sync_modes
                            .insert(pid.to_owned(), mode.to_owned());
                        self.persist_preferences(window);
                        self.skills.render_list(&ui, &self.preferences.skills);
                    }
                }
            }
            "toggle-sync-pref" => {
                let cur = self.preferences.skills.sync_mode_for(arg);
                let next = if cur == "link" { "copy" } else { "link" };
                self.preferences
                    .skills
                    .sync_modes
                    .insert(arg.to_owned(), next.to_owned());
                self.persist_preferences(window);
                self.skills.render_list(&ui, &self.preferences.skills);
            }
            "apply-sync-all" => {
                let mode = self.preferences.skills.sync_mode_for(arg).to_owned();
                let keys: Vec<String> = self
                    .skills
                    .items
                    .iter()
                    .filter(|i| !i.builtin && is_skill_managed(i, &self.preferences.skills))
                    .map(|i| i.key.clone())
                    .collect();
                if keys.is_empty() {
                    ui.set_notice("当前没有可转换的管理中技能".into());
                    return;
                }
                self.skills.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::ChangeSyncMode {
                        provider: arg.to_owned(),
                        sync_mode: mode,
                        keys,
                    },
                );
            }
            "toggle-local-candidate" => {
                if self.skills.local_selected_keys.contains(arg) {
                    self.skills.local_selected_keys.remove(arg);
                } else {
                    self.skills.local_selected_keys.insert(arg.to_owned());
                }
                self.skills
                    .render_local_import(&ui, &self.preferences.skills);
            }
            "adopt-local-selected" => {
                if self.skills.local_selected_keys.is_empty() {
                    ui.set_notice("请先勾选至少一个未纳入管理的技能".into());
                    return;
                }
                let count = self.skills.local_selected_keys.len();
                for k in self.skills.local_selected_keys.drain() {
                    self.preferences.skills.management.insert(k, true);
                }
                self.persist_preferences(window);
                ui.set_panel(Default::default());
                ui.set_management_view(0);
                ui.set_notice(format!("已就地纳入 {count} 个技能").into());
                self.skills.render_list(&ui, &self.preferences.skills);
            }
            "toggle-group" => {
                if let Some(pos) = self
                    .preferences
                    .skills
                    .collapsed_groups
                    .iter()
                    .position(|g| g == arg)
                {
                    self.preferences.skills.collapsed_groups.remove(pos);
                } else {
                    self.preferences
                        .skills
                        .collapsed_groups
                        .push(arg.to_owned());
                }
                self.persist_preferences(window);
                self.skills.render_list(&ui, &self.preferences.skills);
            }
            "status-filter" => {
                if let Ok(v) = arg.parse() {
                    ui.set_status_filter(v);
                    self.skills.render_list(&ui, &self.preferences.skills);
                }
            }
            "source-filter" => {
                if let Ok(v) = arg.parse() {
                    ui.set_source_filter(v);
                    self.skills.render_list(&ui, &self.preferences.skills);
                }
            }
            "ai-filter" => {
                if let Ok(v) = arg.parse() {
                    ui.set_ai_filter(v);
                    self.skills.render_list(&ui, &self.preferences.skills);
                }
            }
            "provider-filter" => {
                if let Ok(v) = arg.parse() {
                    ui.set_provider_filter(v);
                    self.skills.render_list(&ui, &self.preferences.skills);
                }
            }
            "sort" => {
                if let Ok(v) = arg.parse::<u8>() {
                    self.preferences.skills.sort_mode = v.min(6);
                    self.persist_preferences(window);
                    self.skills.render_list(&ui, &self.preferences.skills);
                }
            }
            "toggle-builtin" => {
                ui.set_show_builtin(!ui.get_show_builtin());
                self.skills.render_list(&ui, &self.preferences.skills);
            }
            "view-mode" => {
                let mode = match arg {
                    "1" => "list",
                    "2" => "grouped",
                    _ => "grid",
                };
                self.preferences.skills.view_mode = mode.to_owned();
                self.persist_preferences(window);
                self.skills.render_list(&ui, &self.preferences.skills);
            }
            "toggle-select-mode" => {
                let next = !ui.get_select_mode();
                ui.set_select_mode(next);
                if !next {
                    self.skills.selected_keys.clear();
                }
                self.skills.render_list(&ui, &self.preferences.skills);
            }
            "toggle-select" => {
                if self.skills.selected_keys.contains(arg) {
                    self.skills.selected_keys.remove(arg);
                } else {
                    self.skills.selected_keys.insert(arg.to_owned());
                }
                self.skills.render_list(&ui, &self.preferences.skills);
            }
            "select-all" => {
                for row in ui.get_rows().iter() {
                    if !row.builtin {
                        self.skills.selected_keys.insert(row.key.to_string());
                    }
                }
                self.skills.render_list(&ui, &self.preferences.skills);
            }
            "select-clear" => {
                self.skills.selected_keys.clear();
                self.skills.render_list(&ui, &self.preferences.skills);
            }
            "bulk-enable" | "bulk-disable" => {
                let enabled = action == "bulk-enable";
                let targets: Vec<_> = self
                    .skills
                    .selected_keys
                    .iter()
                    .filter_map(|k| self.skills.items.iter().find(|i| &i.key == k && !i.builtin))
                    .map(|i| (i.primary_id.clone(), enabled))
                    .collect();
                if !targets.is_empty() {
                    let providers = self.skills.installed_providers.clone();
                    let sync_modes = sync_modes_map(&self.preferences.skills);
                    self.skills.dispatch(
                        &ui,
                        &self.mode,
                        ops::Action::BulkToggle {
                            targets,
                            providers,
                            sync_modes,
                        },
                    );
                }
            }
            "bulk-check-update" => {
                let targets: Vec<_> = self
                    .skills
                    .selected_keys
                    .iter()
                    .filter_map(|k| self.skills.items.iter().find(|i| &i.key == k && !i.builtin))
                    .filter(|i| {
                        is_remote_source(&i.source.source_type, i.source.source_ref.as_deref())
                    })
                    .map(|i| (i.key.clone(), i.primary_id.clone()))
                    .collect();
                if targets.is_empty() {
                    ui.set_notice("已选技能中没有可检查更新的远端来源".into());
                    return;
                }
                self.skills
                    .dispatch(&ui, &self.mode, ops::Action::CheckUpdates { targets });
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
            "detect-single" => {
                if let Some(id) = self
                    .skills
                    .detail_key
                    .as_deref()
                    .and_then(|k| self.skills.items.iter().find(|i| i.key == k))
                    .map(|i| i.primary_id.clone())
                {
                    self.skills
                        .dispatch(&ui, &self.mode, ops::Action::DetectSource { id });
                }
            }
            "adopt-single" => {
                let input = ui.get_detail_adopt_input().trim().to_owned();
                if input.is_empty() {
                    return;
                }
                if let Some(id) = self
                    .skills
                    .detail_key
                    .as_deref()
                    .and_then(|k| self.skills.items.iter().find(|i| i.key == k))
                    .map(|i| i.primary_id.clone())
                {
                    self.skills.dispatch(
                        &ui,
                        &self.mode,
                        ops::Action::AdoptSource {
                            id,
                            source_input: input,
                            candidate_path: None,
                        },
                    );
                }
            }
            "scan-sources" => {
                let targets: Vec<_> = self
                    .skills
                    .items
                    .iter()
                    .filter(|i| {
                        !i.builtin
                            && !is_remote_source(
                                &i.source.source_type,
                                i.source.source_ref.as_deref(),
                            )
                    })
                    .map(|i| (i.key.clone(), i.primary_id.clone()))
                    .collect();
                if targets.is_empty() {
                    ui.set_notice("所有非内置技能均已绑定远端来源".into());
                    return;
                }
                self.skills
                    .dispatch(&ui, &self.mode, ops::Action::DetectSourcesBatch { targets });
            }
            "toggle-detect" => {
                for (d, sel) in &mut self.skills.detect_rows {
                    if d.key == arg && d.detected_source.is_some() {
                        *sel = !*sel;
                    }
                }
                self.skills.render_detect_rows(&ui);
            }
            "adopt-detected" => {
                let first = self
                    .skills
                    .detect_rows
                    .iter()
                    .find(|(d, sel)| *sel && d.detected_source.is_some())
                    .and_then(|(d, _)| {
                        d.detected_source
                            .clone()
                            .map(|src| (d.key.clone(), d.id.clone(), src))
                    });
                if let Some((key, id, source_input)) = first {
                    self.skills.detect_rows.retain(|(d, _)| d.key != key);
                    self.skills.render_detect_rows(&ui);
                    self.skills.dispatch(
                        &ui,
                        &self.mode,
                        ops::Action::AdoptSource {
                            id,
                            source_input,
                            candidate_path: None,
                        },
                    );
                }
            }
            "update-key" => {
                if let Some(item) = self.skills.items.iter().find(|i| i.key == arg) {
                    self.skills.dispatch(
                        &ui,
                        &self.mode,
                        ops::Action::UpdateSkill {
                            key: item.key.clone(),
                            id: item.primary_id.clone(),
                        },
                    );
                }
            }
            "update-all" => {
                let targets: Vec<_> = self
                    .skills
                    .items
                    .iter()
                    .filter(|i| {
                        !i.builtin
                            && self
                                .skills
                                .updates
                                .get(&i.key)
                                .is_some_and(|(s, _)| s == "update_available")
                    })
                    .map(|i| (i.key.clone(), i.primary_id.clone()))
                    .collect();
                if !targets.is_empty() {
                    self.skills
                        .dispatch(&ui, &self.mode, ops::Action::BulkUpdate { targets });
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
                let sync_modes = sync_modes_map(&self.preferences.skills);
                self.skills.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::ToggleAll {
                        id,
                        enabled,
                        providers,
                        sync_modes,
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
            "panel" => {
                ui.set_panel(arg.into());
                ui.set_error(Default::default());
                if arg == "create" {
                    ui.set_create_name(Default::default());
                    ui.set_create_desc(Default::default());
                    ui.set_create_body(Default::default());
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
                } else if arg == "local-import" {
                    self.skills.local_selected_keys.clear();
                    ui.set_local_import_search(Default::default());
                    ui.set_local_import_copy_name(Default::default());
                    ui.set_local_import_copy_open(false);
                    self.skills
                        .render_local_import(&ui, &self.preferences.skills);
                } else if arg == "batch" {
                    ui.set_ai_configured(ai_is_configured(matches!(self.mode, DataMode::Demo)));
                }
            }
            "open-tools" => {
                let tab = arg.parse::<i32>().unwrap_or(0).clamp(0, 4);
                ui.set_panel("tools".into());
                ui.set_tools_tab(tab);
                self.skills_command(window, "tools-tab", &tab.to_string());
            }
            "tools-tab" => {
                let tab = arg.parse::<i32>().unwrap_or(0).clamp(0, 4);
                ui.set_tools_tab(tab);
                if tab == 0 {
                    self.skills.render_health_budget(&ui);
                } else if tab == 2 {
                    self.skills
                        .dispatch(&ui, &self.mode, ops::Action::ListTrashed);
                } else if tab == 3 {
                    self.skills
                        .dispatch(&ui, &self.mode, ops::Action::ListPresets);
                }
            }
            "close-detail" => {
                if self.skills.detail_dirty {
                    ui.set_detail_confirm_close(true);
                    return;
                }
                self.skills_command(window, "close-detail-force", "");
            }
            "cancel-leave" => {
                self.skills.pending_leave_page = None;
                ui.set_detail_confirm_close(false);
                ui.set_detail_leave_confirm(false);
            }
            "confirm-leave" => {
                let target = self.skills.pending_leave_page.take();
                self.skills_command(window, "close-detail-force", "");
                if let Some(page) = target {
                    self.navigate(window, page);
                }
            }
            "close-detail-force" => {
                self.skills.detail_key = None;
                self.skills.detail_original = None;
                self.skills.detail_dirty = false;
                self.skills.pending_leave_page = None;
                ui.set_detail_confirm_close(false);
                ui.set_detail_leave_confirm(false);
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
                    ui.set_detail_preview_blocks(model(parse_markdown_blocks(&draft)));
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
                if ui.get_panel() == "tools" {
                    ui.set_panel(Default::default());
                }
                self.skills.detail_key = Some(key);
                ui.set_detail_tab(0);
                ui.set_renaming(false);
                ui.set_detail_detected_source(Default::default());
                ui.set_detail_adopt_input(Default::default());
                ui.set_asset_path(Default::default());
                ui.set_asset_content(Default::default());
                self.skills.render_detail(&ui, &self.preferences.skills);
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
                let body = ui.get_create_body().to_string();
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
                let sync_modes = sync_modes_map(&self.preferences.skills);
                self.skills.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::Create {
                        name,
                        description: desc,
                        body,
                        providers,
                        sync_modes,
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
                self.skills_command(window, "open-tools", "2");
            }
            "open-presets" => {
                self.skills_command(window, "open-tools", "3");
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
                let sync_modes = sync_modes_map(&self.preferences.skills);
                self.skills.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::ApplyPreset {
                        name: arg.to_owned(),
                        sync_modes,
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
                let custom_name = ui.get_local_import_copy_name().trim().to_owned();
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
                            name: custom_name,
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
                let sync_modes = sync_modes_map(&self.preferences.skills);
                ui.set_panel(Default::default());
                self.skills.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::InstallSource {
                        input,
                        candidate_path,
                        name,
                        providers,
                        sync_modes,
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
                self.skills.copy_manifest_after_export = false;
                ui.set_manifest_preview(Default::default());
                ui.set_manifest_items(Default::default());
                self.skills
                    .dispatch(&ui, &self.mode, ops::Action::ExportManifest);
            }
            "export-copy-manifest" => {
                self.skills.copy_manifest_after_export = true;
                ui.set_manifest_preview(Default::default());
                ui.set_manifest_items(Default::default());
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
                let skip_analyzed = ui.get_batch_skip_analyzed();
                let max_retries = ui.get_batch_max_retries().clamp(0, 3) as usize;
                let failed_set: Vec<String> = if retry_only {
                    self.skills
                        .batch_error_rows
                        .iter()
                        .map(|(k, _, _)| k.clone())
                        .collect()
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
                                && (!skip_analyzed
                                    || item
                                        .summary
                                        .as_ref()
                                        .is_none_or(|s| s.brief.trim().is_empty() || s.stale))
                        } else if batch_scope == 2 {
                            !skip_analyzed
                                || item
                                    .summary
                                    .as_ref()
                                    .is_none_or(|s| s.brief.trim().is_empty() || s.stale)
                        } else {
                            item.summary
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
                self.skills.batch_states.clear();
                for (k, _, _) in &targets {
                    self.skills
                        .batch_states
                        .insert(k.clone(), ("queued".to_owned(), String::new()));
                }
                let queue = Arc::new(Mutex::new(VecDeque::from(targets)));
                let cancel = Arc::new(AtomicBool::new(false));
                let (tx, rx) = mpsc::channel();
                self.skills.batch_rx = Some(rx);
                self.skills.batch_cancel = Some(Arc::clone(&cancel));
                self.skills.batch_running_names.clear();
                self.skills.batch_total = total;
                self.skills.batch_done = 0;
                self.skills.batch_ok = 0;
                self.skills.batch_fail = 0;
                self.skills.batch_error_rows.clear();
                ui.set_batch_running(true);
                ui.set_batch_total(total as i32);
                ui.set_batch_done(0);
                ui.set_batch_ok(0);
                ui.set_batch_fail(0);
                ui.set_batch_has_failed(false);
                ui.set_batch_error_rows(Default::default());
                ui.set_batch_running_label(Default::default());
                ui.set_batch_status(format!("分析中 0 / {total}（并发 {workers}）").into());
                self.skills.render_list(&ui, &self.preferences.skills);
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
                            let _ = out.send(BatchEvent::State {
                                key: key.clone(),
                                name: name.clone(),
                                state: "running",
                            });
                            let mut attempt = 0usize;
                            let result = loop {
                                let res = crate::ai_ops::generate_skill_summary(&id).map(|s| {
                                    ops::SummaryDto {
                                        brief: s.brief,
                                        overview: s.overview,
                                        scenarios: s.scenarios,
                                        usage_guide: s.usage_guide,
                                        model: s.model,
                                        updated_at_ms: s.updated_at_ms,
                                        stale: s.stale,
                                    }
                                });
                                if res.is_ok()
                                    || attempt >= max_retries
                                    || stop.load(Ordering::Relaxed)
                                {
                                    break res;
                                }
                                attempt += 1;
                                let _ = out.send(BatchEvent::State {
                                    key: key.clone(),
                                    name: name.clone(),
                                    state: "retrying",
                                });
                                thread::sleep(std::time::Duration::from_millis(
                                    350 * (attempt as u64),
                                ));
                            };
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
                let sync_modes = sync_modes_map(&self.preferences.skills);
                self.skills.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::ToggleAll {
                        id,
                        enabled,
                        providers,
                        sync_modes,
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
                let Some(item) = self
                    .skills
                    .detail_key
                    .as_deref()
                    .and_then(|k| self.skills.items.iter().find(|i| i.key == k))
                else {
                    return;
                };
                self.skills.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::UpdateSkill {
                        key: item.key.clone(),
                        id: item.primary_id.clone(),
                    },
                );
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_block_parser_handles_headings_lists_quotes_hr_and_code() {
        let md = "---\nname: demo\n---\n\n# 标题\n\n第一段\n\n- 条目\n> 引用\n---\n```rust\nfn hi() {}\n```\n";
        let blocks = parse_markdown_blocks(md);
        assert_eq!(blocks.len(), 6);
        assert_eq!(blocks[0].kind, 1);
        assert_eq!(blocks[0].text.as_str(), "标题");
        assert_eq!(blocks[1].kind, 0);
        assert_eq!(blocks[2].kind, 4);
        assert_eq!(blocks[3].kind, 5);
        assert_eq!(blocks[4].kind, 7);
        assert_eq!(blocks[5].kind, 6);
        assert_eq!(blocks[5].lang.as_str(), "rust");
        assert_eq!(blocks[5].text.as_str(), "fn hi() {}");
    }
}
