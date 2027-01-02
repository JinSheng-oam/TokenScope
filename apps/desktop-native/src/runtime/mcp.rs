use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

use serde_json::Value;
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use tokenscope_config::agent_customizations::mcp::McpServerEntry;

use super::jobs::{receive, spawn, Job};
use super::RuntimeState;
use crate::data::DataMode;
use crate::preferences::McpPreferences;
use crate::toolbox::{self, mcp as ops, Request, Response};
use crate::{AppWindow, McpKvRow, McpProviderRow, McpServerRow, McpUi, Page};

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

fn provider_label(id: &str) -> &str {
    if id == "claude-desktop" {
        return "Claude Desktop";
    }
    toolbox::PROVIDERS
        .iter()
        .find(|(key, _)| *key == id)
        .map(|(_, label)| *label)
        .unwrap_or(id)
}

fn normalize_lines(value: &str) -> String {
    value.replace("\r\n", "\n").replace('\r', "\n")
}

fn is_mcp_managed(key: &str, prefs: &McpPreferences) -> bool {
    prefs.management.get(key).copied().unwrap_or(true)
}

fn kv_rows_from_map(map: &BTreeMap<String, String>) -> Vec<(String, String, bool)> {
    map.iter()
        .map(|(k, v)| (k.clone(), v.clone(), false))
        .collect()
}

fn kv_map_from_rows(rows: &[(String, String, bool)]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for (k, v, _) in rows {
        let key = k.trim();
        if !key.is_empty() {
            map.insert(key.to_owned(), v.clone());
        }
    }
    map
}

fn kv_model(rows: &[(String, String, bool)]) -> ModelRc<McpKvRow> {
    model(
        rows.iter()
            .map(|(k, v, r)| McpKvRow {
                key: k.as_str().into(),
                value: v.as_str().into(),
                reveal: *r,
            })
            .collect(),
    )
}

fn parse_args(text: &str) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed.contains('\n') {
        trimmed
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    } else {
        trimmed.split_whitespace().map(str::to_owned).collect()
    }
}

fn parse_json_snippet(raw: &str) -> Result<(String, McpServerEntry, usize), String> {
    let value: Value =
        serde_json::from_str(raw.trim()).map_err(|_| "JSON 格式无效，请检查引号或逗号")?;
    let root = value
        .as_object()
        .ok_or("请粘贴 JSON 对象（mcpServers 或单个服务器配置）")?;
    let is_srv = |obj: &serde_json::Map<String, Value>| {
        obj.get("command").and_then(Value::as_str).is_some()
            || obj.get("url").and_then(Value::as_str).is_some()
            || obj.get("serverUrl").and_then(Value::as_str).is_some()
            || obj.get("args").and_then(Value::as_array).is_some()
    };
    let (name, obj, extra) =
        if let Some(servers) = root.get("mcpServers").and_then(Value::as_object) {
            let mut iter = servers
                .iter()
                .filter_map(|(k, v)| Some((k, v.as_object()?)));
            let (k, o) = iter.next().ok_or("mcpServers 中未找到有效对象")?;
            (k.clone(), o, iter.count())
        } else if is_srv(root) {
            (String::new(), root, 0)
        } else {
            let mut iter = root
                .iter()
                .filter_map(|(k, v)| v.as_object().filter(|o| is_srv(o)).map(|o| (k, o)));
            let (k, o) = iter
                .next()
                .ok_or("未识别到 command 或 url 字段，请检查 JSON 结构")?;
            (k.clone(), o, iter.count())
        };
    let command = obj
        .get("command")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let url = obj
        .get("url")
        .or_else(|| obj.get("serverUrl"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let raw_t = obj
        .get("transport")
        .or_else(|| obj.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let transport = if raw_t == "sse" {
        "sse"
    } else if raw_t == "http" || raw_t == "streamable-http" || (url.is_some() && command.is_none())
    {
        "http"
    } else {
        "stdio"
    }
    .to_owned();
    let args = obj
        .get("args")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let map_field = |field: &str| {
        obj.get(field)
            .and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| {
                        let s = if let Some(st) = v.as_str() {
                            st.to_owned()
                        } else if v.is_number() || v.is_boolean() {
                            v.to_string()
                        } else {
                            return None;
                        };
                        Some((k.clone(), s))
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let enabled = obj
        .get("enabled")
        .and_then(Value::as_bool)
        .or_else(|| obj.get("disabled").and_then(Value::as_bool).map(|d| !d))
        .unwrap_or(true);
    let cwd = obj
        .get("cwd")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    Ok((
        name.clone(),
        McpServerEntry {
            name,
            transport,
            command,
            args,
            url,
            env: map_field("env"),
            headers: map_field("headers"),
            cwd,
            enabled,
            has_extra_fields: false,
        },
        extra,
    ))
}

#[derive(Default)]
pub(super) struct McpState {
    workspace: toolbox::Workspace,
    job: Job<Response>,
    library: ops::LibraryDto,
    loaded: bool,
    raw_provider_index: usize,
    raw_original: String,
    raw_revision: String,
    raw_dirty: bool,
    edit_dirty: bool,
    edit_scope: String,
    edit_has_extra: bool,
    env_rows: Vec<(String, String, bool)>,
    header_rows: Vec<(String, String, bool)>,
    selected_keys: HashSet<String>,
    pending_discard: Option<(String, String)>,
    pending_leave_page: Option<Page>,
}

impl McpState {
    fn active_profile(ui: &McpUi<'_>) -> Option<String> {
        Some(if ui.get_dsh_profile() == 1 {
            "web".to_owned()
        } else {
            "desktop".to_owned()
        })
    }

    pub(super) fn reset(&mut self, window: &AppWindow, mode: &DataMode) {
        self.job = None;
        self.library = ops::LibraryDto::default();
        self.loaded = false;
        self.raw_original.clear();
        self.raw_revision.clear();
        self.raw_dirty = false;
        self.edit_dirty = false;
        self.edit_scope = "unified".into();
        self.edit_has_extra = false;
        self.env_rows.clear();
        self.header_rows.clear();
        self.selected_keys.clear();
        self.pending_discard = None;
        self.pending_leave_page = None;
        let ui = window.global::<McpUi>();
        ui.set_available(!matches!(mode, DataMode::ReadOnly(_)));
        ui.set_demo(matches!(mode, DataMode::Demo));
        ui.set_busy(false);
        ui.set_loaded(false);
        ui.set_notice(Default::default());
        ui.set_error(Default::default());
        ui.set_panel(Default::default());
        ui.set_confirm_discard(false);
        ui.set_select_mode(false);
        ui.set_selected_count(0);
        ui.set_menu_open(false);
        ui.set_edit_dirty(false);
        ui.set_edit_scope("unified".into());
        ui.set_rows(Default::default());
        ui.set_providers(Default::default());
        ui.set_raw_dirty(false);
        ui.set_total_count(0);
        ui.set_enabled_count(0);
    }

    fn dispatch(&mut self, ui: &McpUi<'_>, mode: &DataMode, action: ops::Action) {
        if self.job.is_some() {
            return;
        }
        ui.set_error(Default::default());
        ui.set_notice(Default::default());
        let workspace = self.workspace.clone();
        let mode = mode.clone();
        match spawn(move || workspace.run(&mode, Request::Mcp(Box::new(action)))) {
            Ok(job) => {
                self.job = Some(job);
                ui.set_busy(true);
            }
            Err(error) => ui.set_error(error.into()),
        }
    }

    fn render_list(&self, ui: &McpUi<'_>, prefs: &McpPreferences) {
        ui.set_list_view(prefs.list_view);
        let query = ui.get_search().trim().to_lowercase();
        let status = ui.get_status_filter();
        let mgmt_view = ui.get_management_view();
        let transport_filter = match ui.get_transport_filter() {
            1 => Some("stdio"),
            2 => Some("http"),
            3 => Some("sse"),
            _ => None,
        };
        let divergence_only = ui.get_divergence_only();
        let provider_key = match ui.get_provider_filter() {
            1 => Some("codex"),
            2 => Some("claude"),
            3 => Some("antigravity"),
            4 => Some("pi"),
            5 => Some("deepseek"),
            _ => None,
        };

        if let Some(pid) = provider_key {
            let p_info = self.library.providers.iter().find(|p| p.provider == pid);
            ui.set_scope_provider_id(pid.into());
            ui.set_scope_provider_label(provider_label(pid).into());
            ui.set_scope_path(p_info.map(|p| p.path.as_str()).unwrap_or_default().into());
            ui.set_scope_error(
                p_info
                    .and_then(|p| p.error.as_deref())
                    .unwrap_or_default()
                    .into(),
            );
        } else {
            ui.set_scope_provider_id(Default::default());
            ui.set_scope_provider_label(Default::default());
            ui.set_scope_path(Default::default());
            ui.set_scope_error(Default::default());
        }

        let managed_count = self
            .library
            .items
            .iter()
            .filter(|i| is_mcp_managed(&i.key, prefs))
            .count();
        let unmanaged_count = self.library.items.len().saturating_sub(managed_count);
        ui.set_managed_count(managed_count as i32);
        ui.set_unmanaged_count(unmanaged_count as i32);

        let total = self.library.items.len();
        let enabled_total = self.library.items.iter().filter(|i| i.enabled).count();

        let rows: Vec<McpServerRow> = self
            .library
            .items
            .iter()
            .filter(|item| {
                let managed = is_mcp_managed(&item.key, prefs);
                if mgmt_view == 0 && !managed {
                    return false;
                }
                if mgmt_view == 1 && managed {
                    return false;
                }
                if status == 1 && !item.enabled {
                    return false;
                }
                if status == 2 && item.enabled {
                    return false;
                }
                if let Some(t) = transport_filter {
                    if item.canonical.transport != t {
                        return false;
                    }
                }
                if divergence_only && !item.has_divergence {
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
                    let hay_cmd = item
                        .canonical
                        .command
                        .as_deref()
                        .unwrap_or_default()
                        .to_lowercase();
                    let hay_url = item
                        .canonical
                        .url
                        .as_deref()
                        .unwrap_or_default()
                        .to_lowercase();
                    if !hay_name.contains(&query)
                        && !hay_cmd.contains(&query)
                        && !hay_url.contains(&query)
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
                let is_dep = |p: &str| item.deployments.iter().any(|d| d.provider == p);
                let active_count = item.deployments.iter().filter(|d| d.enabled).count();
                let endpoint = if item.canonical.transport == "stdio" {
                    let cmd = item.canonical.command.as_deref().unwrap_or_default();
                    if item.canonical.args.is_empty() {
                        cmd.to_owned()
                    } else {
                        format!("{cmd} {}", item.canonical.args.join(" "))
                    }
                } else {
                    item.canonical.url.as_deref().unwrap_or_default().to_owned()
                };
                McpServerRow {
                    key: item.key.as_str().into(),
                    name: item.name.as_str().into(),
                    transport: item.canonical.transport.as_str().into(),
                    endpoint: endpoint.into(),
                    enabled: item.enabled,
                    managed: is_mcp_managed(&item.key, prefs),
                    selected: self.selected_keys.contains(&item.key),
                    in_central: item.in_central,
                    has_divergence: item.has_divergence,
                    has_extra: item.canonical.has_extra_fields
                        || item.deployments.iter().any(|d| d.entry.has_extra_fields),
                    env_count: item.canonical.env.len() as i32,
                    headers_count: item.canonical.headers.len() as i32,
                    active_count: active_count as i32,
                    deployed_count: item.deployments.len() as i32,
                    codex: is_on("codex"),
                    claude: is_on("claude"),
                    antigravity: is_on("antigravity"),
                    pi: is_on("pi"),
                    deepseek: is_on("deepseek"),
                    codex_deployed: is_dep("codex"),
                    claude_deployed: is_dep("claude"),
                    ag_deployed: is_dep("antigravity"),
                    pi_deployed: is_dep("pi"),
                    dsh_deployed: is_dep("deepseek"),
                }
            })
            .collect();

        let is_ready = |pid: &str| {
            self.library
                .providers
                .iter()
                .find(|p| p.provider == pid)
                .map(|p| p.ready)
                .unwrap_or(false)
        };
        ui.set_ready_codex(is_ready("codex"));
        ui.set_ready_claude(is_ready("claude"));
        ui.set_ready_ag(is_ready("antigravity"));
        ui.set_ready_pi(is_ready("pi"));
        ui.set_ready_dsh(is_ready("deepseek"));
        ui.set_total_count(total as i32);
        ui.set_enabled_count(enabled_total as i32);
        ui.set_selected_count(self.selected_keys.len() as i32);
        ui.set_rows(model(rows));
        ui.set_providers(model(
            self.library
                .providers
                .iter()
                .map(|p| McpProviderRow {
                    provider: p.provider.as_str().into(),
                    label: provider_label(&p.provider).into(),
                    installed: p.installed,
                    ready: p.ready,
                    format: p.format.as_str().into(),
                    path: p.path.as_str().into(),
                    error: p.error.as_deref().unwrap_or_default().into(),
                })
                .collect(),
        ));
    }

    fn apply_response(&mut self, ui: &McpUi<'_>, prefs: &McpPreferences, view: ops::View) {
        self.library = view.library;
        self.loaded = true;
        ui.set_loaded(true);
        if !view.notice.is_empty() {
            ui.set_notice(view.notice.as_str().into());
        }
        if !view.raw_provider.is_empty() {
            let norm = normalize_lines(&view.raw_draft);
            self.raw_original = norm.clone();
            self.raw_revision = view.raw_revision;
            self.raw_dirty = false;
            ui.set_raw_path(view.raw_path.as_str().into());
            ui.set_raw_format(view.raw_format.as_str().into());
            ui.set_raw_draft(norm.into());
            ui.set_raw_dirty(false);
        }
        self.render_list(ui, prefs);
    }

    fn load_entry_into_editor(&mut self, ui: &McpUi<'_>, entry: &McpServerEntry) {
        ui.set_edit_name(entry.name.as_str().into());
        ui.set_edit_transport(match entry.transport.as_str() {
            "http" | "streamable_http" | "streamable-http" => 1,
            "sse" => 2,
            _ => 0,
        });
        ui.set_edit_command(entry.command.as_deref().unwrap_or_default().into());
        ui.set_edit_args(entry.args.join(" ").into());
        ui.set_edit_url(entry.url.as_deref().unwrap_or_default().into());
        ui.set_edit_cwd(entry.cwd.as_deref().unwrap_or_default().into());
        self.env_rows = kv_rows_from_map(&entry.env);
        self.header_rows = kv_rows_from_map(&entry.headers);
        self.edit_has_extra = entry.has_extra_fields;
        ui.set_edit_has_extra(entry.has_extra_fields);
        ui.set_edit_env_rows(kv_model(&self.env_rows));
        ui.set_edit_header_rows(kv_model(&self.header_rows));
        ui.set_edit_enabled(entry.enabled);
    }

    fn fill_editor(&mut self, ui: &McpUi<'_>, item: Option<&ops::ItemDto>, scope: &str) {
        self.edit_scope = scope.to_owned();
        self.edit_dirty = false;
        ui.set_edit_scope(scope.into());
        ui.set_edit_dirty(false);
        ui.set_edit_snippet_open(false);
        ui.set_edit_snippet(Default::default());
        if let Some(item) = item {
            let entry = if scope == "unified" {
                item.canonical.clone()
            } else {
                item.deployments
                    .iter()
                    .find(|d| d.provider == scope)
                    .map(|d| d.entry.clone())
                    .unwrap_or_else(|| item.canonical.clone())
            };
            let is_on = |p: &str| {
                item.deployments
                    .iter()
                    .any(|d| d.provider == p && d.enabled)
            };
            ui.set_edit_original_name(item.name.as_str().into());
            self.load_entry_into_editor(ui, &entry);
            ui.set_edit_central(item.in_central);
            ui.set_edit_codex(is_on("codex"));
            ui.set_edit_claude(is_on("claude"));
            ui.set_edit_ag(is_on("antigravity"));
            ui.set_edit_pi(is_on("pi"));
            ui.set_edit_dsh(is_on("deepseek"));
        } else {
            ui.set_edit_original_name(Default::default());
            ui.set_edit_name(Default::default());
            ui.set_edit_transport(0);
            ui.set_edit_command(Default::default());
            ui.set_edit_args(Default::default());
            ui.set_edit_url(Default::default());
            ui.set_edit_cwd(Default::default());
            self.env_rows.clear();
            self.header_rows.clear();
            self.edit_has_extra = false;
            ui.set_edit_has_extra(false);
            ui.set_edit_env_rows(Default::default());
            ui.set_edit_header_rows(Default::default());
            ui.set_edit_enabled(true);
            ui.set_edit_central(true);
            ui.set_edit_codex(ui.get_ready_codex());
            ui.set_edit_claude(ui.get_ready_claude());
            ui.set_edit_ag(ui.get_ready_ag());
            ui.set_edit_pi(ui.get_ready_pi());
            ui.set_edit_dsh(ui.get_ready_dsh());
        }
        ui.set_panel("edit".into());
    }
}

pub(super) fn install(window: &AppWindow, state: &Rc<RefCell<RuntimeState>>) {
    let ui = window.global::<McpUi>();

    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_command(move |action, arg| {
        if let Some(window) = weak.upgrade() {
            shared
                .borrow_mut()
                .mcp_command(&window, action.as_str(), arg.as_str());
        }
    });

    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_toggle_provider(move |name, provider, enabled| {
        if let Some(window) = weak.upgrade() {
            shared.borrow_mut().mcp_toggle_provider(
                &window,
                name.as_str(),
                provider.as_str(),
                enabled,
            );
        }
    });

    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_search_edited(move |_text| {
        if let Some(window) = weak.upgrade() {
            let ui = window.global::<McpUi>();
            let st = shared.borrow();
            st.mcp.render_list(&ui, &st.preferences.mcp);
        }
    });

    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_raw_edited(move |text| {
        if let Some(window) = weak.upgrade() {
            let ui = window.global::<McpUi>();
            let mut st = shared.borrow_mut();
            st.mcp.raw_dirty = normalize_lines(text.as_str()) != st.mcp.raw_original;
            ui.set_raw_dirty(st.mcp.raw_dirty);
        }
    });

    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_editor_touched(move || {
        if let Some(window) = weak.upgrade() {
            let ui = window.global::<McpUi>();
            shared.borrow_mut().mcp.edit_dirty = true;
            ui.set_edit_dirty(true);
        }
    });

    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_edit_kv_changed(move |field, idx, prop, val| {
        let Some(window) = weak.upgrade() else {
            return;
        };
        let ui = window.global::<McpUi>();
        let mut st = shared.borrow_mut();
        let mut dirty_bump = false;
        let updated = {
            let rows = if field == "headers" {
                &mut st.mcp.header_rows
            } else {
                &mut st.mcp.env_rows
            };
            match prop.as_str() {
                "add" => {
                    rows.push((String::new(), String::new(), true));
                    dirty_bump = true;
                }
                "remove" if idx >= 0 && (idx as usize) < rows.len() => {
                    rows.remove(idx as usize);
                    dirty_bump = true;
                }
                "reveal" if idx >= 0 && (idx as usize) < rows.len() => {
                    rows[idx as usize].2 = !rows[idx as usize].2;
                }
                "key" if idx >= 0 && (idx as usize) < rows.len() => {
                    rows[idx as usize].0 = val.to_string();
                    dirty_bump = true;
                }
                "value" if idx >= 0 && (idx as usize) < rows.len() => {
                    rows[idx as usize].1 = val.to_string();
                    dirty_bump = true;
                }
                _ => {}
            }
            kv_model(rows)
        };
        if dirty_bump {
            st.mcp.edit_dirty = true;
        }
        if field == "headers" {
            ui.set_edit_header_rows(updated);
        } else {
            ui.set_edit_env_rows(updated);
        }
        ui.set_edit_dirty(st.mcp.edit_dirty);
    });
}

impl RuntimeState {
    pub(super) fn guard_leave_mcp(&mut self, window: &AppWindow, target: Page) -> bool {
        let ui = window.global::<McpUi>();
        let has_dirty = (ui.get_raw_mode() && self.mcp.raw_dirty)
            || (ui.get_panel() == "edit" && self.mcp.edit_dirty);
        if !has_dirty {
            return true;
        }
        self.mcp.pending_leave_page = Some(target);
        ui.set_confirm_title("放弃未保存的 MCP 修改？".into());
        ui.set_confirm_message("当前 MCP 配置有未保存改动，离开后将丢失这些修改。".into());
        ui.set_confirm_discard(true);
        false
    }

    pub(super) fn enter_mcp(&mut self, window: &AppWindow) {
        let ui = window.global::<McpUi>();
        let available = !matches!(self.mode, DataMode::ReadOnly(_));
        ui.set_available(available);
        ui.set_demo(matches!(self.mode, DataMode::Demo));
        ui.set_list_view(self.preferences.mcp.list_view);
        if available && !self.mcp.loaded {
            let profile = McpState::active_profile(&ui);
            self.mcp
                .dispatch(&ui, &self.mode, ops::Action::List { profile });
        }
    }

    pub(super) fn poll_mcp(&mut self, window: &AppWindow) {
        let Some(result) = receive(&mut self.mcp.job) else {
            return;
        };
        let ui = window.global::<McpUi>();
        ui.set_busy(false);
        match result {
            Ok(Response::Mcp(view)) => self.mcp.apply_response(&ui, &self.preferences.mcp, view),
            Ok(_) => {}
            Err(error) => ui.set_error(error.into()),
        }
    }

    fn mcp_toggle_provider(
        &mut self,
        window: &AppWindow,
        name: &str,
        provider: &str,
        enabled: bool,
    ) {
        let ui = window.global::<McpUi>();
        let Some(item) = self.mcp.library.items.iter().find(|i| i.name == name) else {
            return;
        };
        let source_entry = item.canonical.clone();
        let profile = McpState::active_profile(&ui);
        self.mcp.dispatch(
            &ui,
            &self.mode,
            ops::Action::ToggleProvider {
                name: name.to_owned(),
                source_entry,
                provider: provider.to_owned(),
                profile,
                enabled,
            },
        );
    }

    fn mcp_command(&mut self, window: &AppWindow, action: &str, arg: &str) {
        let ui = window.global::<McpUi>();
        if matches!(self.mode, DataMode::ReadOnly(_)) {
            return;
        }
        match action {
            "mgmt-view" => {
                if let Ok(v) = arg.parse() {
                    ui.set_management_view(v);
                    self.mcp.selected_keys.clear();
                    self.mcp.render_list(&ui, &self.preferences.mcp);
                }
            }
            "toggle-managed" => {
                if let Some(item) = self.mcp.library.items.iter().find(|i| i.key == arg) {
                    let next = !is_mcp_managed(&item.key, &self.preferences.mcp);
                    self.preferences
                        .mcp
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
                    self.mcp.render_list(&ui, &self.preferences.mcp);
                }
            }
            "toggle-select-mode" => {
                let next = !ui.get_select_mode();
                ui.set_select_mode(next);
                if !next {
                    self.mcp.selected_keys.clear();
                }
                self.mcp.render_list(&ui, &self.preferences.mcp);
            }
            "toggle-select" => {
                if self.mcp.selected_keys.contains(arg) {
                    self.mcp.selected_keys.remove(arg);
                } else {
                    self.mcp.selected_keys.insert(arg.to_owned());
                }
                self.mcp.render_list(&ui, &self.preferences.mcp);
            }
            "select-all" => {
                for row in ui.get_rows().iter() {
                    self.mcp.selected_keys.insert(row.key.to_string());
                }
                self.mcp.render_list(&ui, &self.preferences.mcp);
            }
            "select-clear" => {
                self.mcp.selected_keys.clear();
                self.mcp.render_list(&ui, &self.preferences.mcp);
            }
            "bulk-enable" | "bulk-disable" => {
                let enabled = action == "bulk-enable";
                let targets: Vec<_> = self
                    .mcp
                    .selected_keys
                    .iter()
                    .filter_map(|k| self.mcp.library.items.iter().find(|i| &i.key == k))
                    .map(|i| (i.name.clone(), i.canonical.clone()))
                    .collect();
                if targets.is_empty() {
                    return;
                }
                let providers: Vec<String> = self
                    .mcp
                    .library
                    .providers
                    .iter()
                    .filter(|p| p.installed)
                    .map(|p| p.provider.clone())
                    .collect();
                let profile = McpState::active_profile(&ui);
                self.mcp.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::BulkToggle {
                        targets,
                        providers,
                        profile,
                        enabled,
                    },
                );
            }
            "bulk-delete-yes" => {
                let names: Vec<String> = self
                    .mcp
                    .selected_keys
                    .iter()
                    .filter_map(|k| self.mcp.library.items.iter().find(|i| &i.key == k))
                    .map(|i| i.name.clone())
                    .collect();
                self.mcp.selected_keys.clear();
                ui.set_select_mode(false);
                ui.set_panel(Default::default());
                if names.is_empty() {
                    return;
                }
                let profile = McpState::active_profile(&ui);
                self.mcp
                    .dispatch(&ui, &self.mode, ops::Action::BulkDelete { names, profile });
            }
            "status-filter" => {
                if let Ok(v) = arg.parse() {
                    ui.set_status_filter(v);
                    self.mcp.render_list(&ui, &self.preferences.mcp);
                }
            }
            "transport-filter" => {
                if let Ok(v) = arg.parse() {
                    ui.set_transport_filter(v);
                    self.mcp.render_list(&ui, &self.preferences.mcp);
                }
            }
            "toggle-divergence" => {
                ui.set_divergence_only(!ui.get_divergence_only());
                self.mcp.render_list(&ui, &self.preferences.mcp);
            }
            "open-scope-raw" => {
                if let Some(idx) = toolbox::PROVIDERS.iter().position(|(id, _)| *id == arg) {
                    self.mcp.raw_provider_index = idx;
                    ui.set_raw_provider_index(idx as i32);
                    ui.set_raw_mode(true);
                    let profile = McpState::active_profile(&ui);
                    self.mcp.dispatch(
                        &ui,
                        &self.mode,
                        ops::Action::ReadRaw {
                            provider: arg.to_owned(),
                            profile,
                        },
                    );
                }
            }
            "copy-server-json" => {
                if let Some(item) = self.mcp.library.items.iter().find(|i| i.name == arg) {
                    if let Ok(val) = serde_json::to_value(&item.canonical) {
                        let root = serde_json::json!({ item.name.clone(): val });
                        if let Ok(text) = serde_json::to_string_pretty(&root) {
                            self.notify(window, super::analysis::copy_text(text));
                            ui.set_notice("已复制单条脱敏配置 JSON（敏感变量已掩码）".into());
                        }
                    }
                }
            }
            "provider-filter" => {
                if let Ok(v) = arg.parse() {
                    ui.set_provider_filter(v);
                    self.mcp.render_list(&ui, &self.preferences.mcp);
                }
            }
            "view-mode" => {
                self.preferences.mcp.list_view = arg == "1";
                self.persist_preferences(window);
                self.mcp.render_list(&ui, &self.preferences.mcp);
            }
            "dsh-profile" => {
                let next = i32::from(arg == "1");
                if next != ui.get_dsh_profile() {
                    if ui.get_raw_mode() && self.mcp.raw_dirty {
                        self.mcp.pending_discard = Some((action.to_owned(), arg.to_owned()));
                        ui.set_confirm_discard(true);
                        return;
                    }
                    ui.set_dsh_profile(next);
                    let profile = McpState::active_profile(&ui);
                    if ui.get_raw_mode() {
                        let provider = toolbox::PROVIDERS[self.mcp.raw_provider_index].0.to_owned();
                        self.mcp.dispatch(
                            &ui,
                            &self.mode,
                            ops::Action::ReadRaw { provider, profile },
                        );
                    } else {
                        self.mcp
                            .dispatch(&ui, &self.mode, ops::Action::List { profile });
                    }
                }
            }
            "discard-cancel" => {
                self.mcp.pending_discard = None;
                self.mcp.pending_leave_page = None;
                ui.set_confirm_discard(false);
            }
            "discard-confirm" => {
                ui.set_confirm_discard(false);
                if let Some(target) = self.mcp.pending_leave_page.take() {
                    self.mcp.raw_dirty = false;
                    self.mcp.edit_dirty = false;
                    ui.set_raw_dirty(false);
                    ui.set_edit_dirty(false);
                    ui.set_panel(Default::default());
                    self.navigate(window, target);
                    return;
                }
                if let Some((pending_action, pending_arg)) = self.mcp.pending_discard.take() {
                    self.mcp.raw_dirty = false;
                    self.mcp.edit_dirty = false;
                    ui.set_raw_dirty(false);
                    ui.set_edit_dirty(false);
                    self.mcp_command(window, &pending_action, &pending_arg);
                }
            }
            "export-json" => {
                let mut servers = serde_json::Map::new();
                for item in &self.mcp.library.items {
                    if let Ok(val) = serde_json::to_value(&item.canonical) {
                        servers.insert(item.name.clone(), val);
                    }
                }
                let root = serde_json::json!({ "mcpServers": servers });
                if let Ok(text) = serde_json::to_string_pretty(&root) {
                    self.notify(window, super::analysis::copy_text(text));
                    ui.set_notice("已复制脱敏后的 mcpServers JSON（敏感密钥未明文导出）".into());
                }
            }
            "panel" => {
                ui.set_panel(arg.into());
                ui.set_error(Default::default());
            }
            "cancel-edit" => {
                if self.mcp.edit_dirty {
                    self.mcp.pending_discard = Some(("panel".into(), String::new()));
                    ui.set_confirm_title("放弃未保存的编辑修改？".into());
                    ui.set_confirm_message("关闭编辑表单将丢失当前修改，确定继续？".into());
                    ui.set_confirm_discard(true);
                    return;
                }
                ui.set_panel(Default::default());
            }
            "apply-snippet" => match parse_json_snippet(ui.get_edit_snippet().as_str()) {
                Ok((parsed_name, mut entry, extra)) => {
                    if !parsed_name.is_empty() {
                        entry.name = parsed_name;
                    } else {
                        entry.name = ui.get_edit_name().to_string();
                    }
                    self.mcp.load_entry_into_editor(&ui, &entry);
                    self.mcp.edit_dirty = true;
                    ui.set_edit_dirty(true);
                    ui.set_edit_snippet_open(false);
                    ui.set_edit_snippet(Default::default());
                    ui.set_notice(
                        if extra > 0 {
                            format!(
                                "已填充首个配置（片段共含 {} 个，全部导入请使用「批量导入」）",
                                extra + 1
                            )
                        } else {
                            "已解析并填充表单，请核对后保存".into()
                        }
                        .into(),
                    );
                }
                Err(err) => ui.set_error(err.into()),
            },
            "edit-scope" => {
                let orig = ui.get_edit_original_name().to_string();
                let item = self
                    .mcp
                    .library
                    .items
                    .iter()
                    .find(|i| i.name == orig)
                    .cloned();
                if let Some(item) = item {
                    self.mcp.fill_editor(&ui, Some(&item), arg);
                }
            }
            "promote-scope" => {
                self.mcp.edit_scope = "unified".into();
                ui.set_edit_scope("unified".into());
                self.mcp.edit_dirty = true;
                ui.set_edit_dirty(true);
                ui.set_notice("已切换为统一同步草稿，点击「保存并同步」即可设为统一配置".into());
            }
            "mode" => {
                let raw = arg == "1";
                if !raw && ui.get_raw_mode() && self.mcp.raw_dirty {
                    self.mcp.pending_discard = Some((action.to_owned(), arg.to_owned()));
                    ui.set_confirm_discard(true);
                    return;
                }
                ui.set_raw_mode(raw);
                let profile = McpState::active_profile(&ui);
                if raw {
                    let provider = toolbox::PROVIDERS[self.mcp.raw_provider_index].0.to_owned();
                    self.mcp
                        .dispatch(&ui, &self.mode, ops::Action::ReadRaw { provider, profile });
                } else {
                    self.mcp
                        .dispatch(&ui, &self.mode, ops::Action::List { profile });
                }
            }
            "raw-provider" => {
                if let Ok(index) = arg.parse::<usize>() {
                    if index < toolbox::PROVIDERS.len() {
                        if index != self.mcp.raw_provider_index && self.mcp.raw_dirty {
                            self.mcp.pending_discard = Some((action.to_owned(), arg.to_owned()));
                            ui.set_confirm_discard(true);
                            return;
                        }
                        self.mcp.raw_provider_index = index;
                        ui.set_raw_provider_index(index as i32);
                        let provider = toolbox::PROVIDERS[index].0.to_owned();
                        let profile = McpState::active_profile(&ui);
                        self.mcp.dispatch(
                            &ui,
                            &self.mode,
                            ops::Action::ReadRaw { provider, profile },
                        );
                    }
                }
            }
            "raw-save" => {
                let provider = toolbox::PROVIDERS[self.mcp.raw_provider_index].0.to_owned();
                let expected = self.mcp.raw_revision.clone();
                let draft = ui.get_raw_draft().to_string();
                let profile = McpState::active_profile(&ui);
                self.mcp.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::SaveRaw {
                        provider,
                        profile,
                        expected,
                        draft,
                    },
                );
            }
            "refresh" => {
                let profile = McpState::active_profile(&ui);
                if ui.get_raw_mode() {
                    let provider = toolbox::PROVIDERS[self.mcp.raw_provider_index].0.to_owned();
                    self.mcp
                        .dispatch(&ui, &self.mode, ops::Action::ReadRaw { provider, profile });
                } else {
                    self.mcp
                        .dispatch(&ui, &self.mode, ops::Action::List { profile });
                }
            }
            "new" => {
                self.mcp.fill_editor(&ui, None, "unified");
            }
            "edit" => {
                let item = self
                    .mcp
                    .library
                    .items
                    .iter()
                    .find(|i| i.name == arg)
                    .cloned();
                self.mcp.fill_editor(&ui, item.as_ref(), "unified");
            }
            "save" => {
                let name = ui.get_edit_name().trim().to_owned();
                if name.is_empty() {
                    ui.set_error("请输入服务器名称".into());
                    return;
                }
                let transport = match ui.get_edit_transport() {
                    1 => "http",
                    2 => "sse",
                    _ => "stdio",
                }
                .to_owned();
                let command = (transport == "stdio")
                    .then(|| ui.get_edit_command().trim().to_owned())
                    .filter(|s| !s.is_empty());
                let url = (transport != "stdio")
                    .then(|| ui.get_edit_url().trim().to_owned())
                    .filter(|s| !s.is_empty());
                let cwd = (transport == "stdio")
                    .then(|| ui.get_edit_cwd().trim().to_owned())
                    .filter(|s| !s.is_empty());
                if transport == "stdio" && command.is_none() {
                    ui.set_error("stdio 协议需要填写启动命令".into());
                    return;
                }
                if transport != "stdio" && url.is_none() {
                    ui.set_error("http/sse 协议需要填写 URL".into());
                    return;
                }
                let orig = {
                    let raw = ui.get_edit_original_name().trim().to_owned();
                    (!raw.is_empty()).then_some(raw)
                };
                let entry = McpServerEntry {
                    name,
                    transport,
                    command,
                    args: parse_args(ui.get_edit_args().as_str()),
                    url,
                    env: kv_map_from_rows(&self.mcp.env_rows),
                    headers: kv_map_from_rows(&self.mcp.header_rows),
                    cwd,
                    enabled: ui.get_edit_enabled(),
                    has_extra_fields: self.mcp.edit_has_extra,
                };
                self.mcp.edit_dirty = false;
                ui.set_edit_dirty(false);
                ui.set_panel(Default::default());
                let profile = McpState::active_profile(&ui);
                if self.mcp.edit_scope != "unified" {
                    let target_provider = self.mcp.edit_scope.clone();
                    self.mcp.dispatch(
                        &ui,
                        &self.mode,
                        ops::Action::SaveProviderServer {
                            target_provider,
                            original_name: orig,
                            entry,
                            profile,
                        },
                    );
                } else {
                    let mut targets = Vec::new();
                    let mut removals = Vec::new();
                    for (pid, on) in [
                        ("codex", ui.get_edit_codex()),
                        ("claude", ui.get_edit_claude()),
                        ("antigravity", ui.get_edit_ag()),
                        ("pi", ui.get_edit_pi()),
                        ("deepseek", ui.get_edit_dsh()),
                    ] {
                        if on {
                            targets.push(pid.to_owned());
                        } else {
                            removals.push(pid.to_owned());
                        }
                    }
                    self.mcp.dispatch(
                        &ui,
                        &self.mode,
                        ops::Action::SaveServer {
                            original_name: orig,
                            entry,
                            target_providers: targets,
                            remove_from_providers: removals,
                            provider_states: None,
                            profile,
                            save_to_central: ui.get_edit_central(),
                        },
                    );
                }
            }
            "import-run" => {
                let raw_json = ui.get_import_json().to_string();
                let targets: Vec<String> = self
                    .mcp
                    .library
                    .providers
                    .iter()
                    .filter(|p| p.installed)
                    .map(|p| p.provider.clone())
                    .collect();
                let overwrite_existing = ui.get_import_overwrite();
                let profile = McpState::active_profile(&ui);
                ui.set_panel(Default::default());
                self.mcp.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::ImportBatch {
                        raw_json,
                        target_providers: targets,
                        profile,
                        overwrite_existing,
                    },
                );
            }
            "delete-confirm" => {
                ui.set_delete_name(arg.into());
                ui.set_panel("delete".into());
            }
            "delete-confirm-yes" => {
                let name = ui.get_delete_name().to_string();
                if name.is_empty() {
                    return;
                }
                let targets: Vec<String> = self
                    .mcp
                    .library
                    .items
                    .iter()
                    .find(|i| i.name == name)
                    .map(|i| i.deployments.iter().map(|d| d.provider.clone()).collect())
                    .unwrap_or_default();
                let profile = McpState::active_profile(&ui);
                ui.set_panel(Default::default());
                self.mcp.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::DeleteServer {
                        name,
                        target_providers: targets,
                        profile,
                        delete_central: true,
                    },
                );
            }
            "toggle-all-on" | "toggle-all-off" => {
                let enabled = action == "toggle-all-on";
                let Some(item) = self.mcp.library.items.iter().find(|i| i.name == arg) else {
                    return;
                };
                let providers: Vec<String> = self
                    .mcp
                    .library
                    .providers
                    .iter()
                    .filter(|p| p.installed)
                    .map(|p| p.provider.clone())
                    .collect();
                let source_entry = item.canonical.clone();
                let profile = McpState::active_profile(&ui);
                self.mcp.dispatch(
                    &ui,
                    &self.mode,
                    ops::Action::ToggleAll {
                        name: arg.to_owned(),
                        source_entry,
                        providers,
                        profile,
                        enabled,
                    },
                );
            }
            "copy-raw" => {
                let text = ui.get_raw_draft().to_string();
                if !text.is_empty() {
                    self.notify(window, super::analysis::copy_text(text));
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_snippet_parser_supports_wrapped_and_single_server_objects() {
        let wrapped = r#"{"mcpServers":{"fs":{"command":"npx","args":["-y","@mcp/fs"],"env":{"TOKEN":"abc"}}}}"#;
        let (name, entry, extra) = parse_json_snippet(wrapped).unwrap();
        assert_eq!(name, "fs");
        assert_eq!(extra, 0);
        assert_eq!(entry.command.as_deref(), Some("npx"));
        assert_eq!(entry.env.get("TOKEN").map(String::as_str), Some("abc"));

        let single = r#"{"url":"https://example.com/sse","type":"sse"}"#;
        let (name2, entry2, _) = parse_json_snippet(single).unwrap();
        assert!(name2.is_empty());
        assert_eq!(entry2.transport, "sse");
        assert_eq!(entry2.url.as_deref(), Some("https://example.com/sse"));
    }
}
