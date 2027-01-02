use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, VecModel};
use tokenscope_config::agent_customizations::mcp::McpServerEntry;

use super::jobs::{receive, spawn, Job};
use super::RuntimeState;
use crate::data::DataMode;
use crate::toolbox::{self, mcp as ops, Request, Response};
use crate::{AppWindow, McpProviderRow, McpServerRow, McpUi};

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

fn format_kv_map(map: &BTreeMap<String, String>) -> String {
    map.iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_kv_map(text: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            if !key.is_empty() {
                map.insert(key.to_owned(), v.trim().to_owned());
            }
        }
    }
    map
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
    pending_discard: Option<(String, String)>,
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
        self.pending_discard = None;
        let ui = window.global::<McpUi>();
        ui.set_available(!matches!(mode, DataMode::ReadOnly(_)));
        ui.set_demo(matches!(mode, DataMode::Demo));
        ui.set_busy(false);
        ui.set_loaded(false);
        ui.set_notice(Default::default());
        ui.set_error(Default::default());
        ui.set_panel(Default::default());
        ui.set_confirm_discard(false);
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

    fn render_list(&self, ui: &McpUi<'_>) {
        let query = ui.get_search().trim().to_lowercase();
        let status = ui.get_status_filter();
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

        let total = self.library.items.len();
        let enabled_total = self.library.items.iter().filter(|i| i.enabled).count();

        let rows: Vec<McpServerRow> = self
            .library
            .items
            .iter()
            .filter(|item| {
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
                    in_central: item.in_central,
                    has_divergence: item.has_divergence,
                    codex: is_on("codex"),
                    claude: is_on("claude"),
                    antigravity: is_on("antigravity"),
                    pi: is_on("pi"),
                    deepseek: is_on("deepseek"),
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

    fn apply_response(&mut self, ui: &McpUi<'_>, view: ops::View) {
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
        self.render_list(ui);
    }

    fn fill_editor(&self, ui: &McpUi<'_>, item: Option<&ops::ItemDto>) {
        if let Some(item) = item {
            let c = &item.canonical;
            let is_on = |p: &str| {
                item.deployments
                    .iter()
                    .any(|d| d.provider == p && d.enabled)
            };
            ui.set_edit_original_name(item.name.as_str().into());
            ui.set_edit_name(item.name.as_str().into());
            ui.set_edit_transport(match c.transport.as_str() {
                "http" | "streamable_http" => 1,
                "sse" => 2,
                _ => 0,
            });
            ui.set_edit_command(c.command.as_deref().unwrap_or_default().into());
            ui.set_edit_args(c.args.join(" ").into());
            ui.set_edit_url(c.url.as_deref().unwrap_or_default().into());
            ui.set_edit_cwd(c.cwd.as_deref().unwrap_or_default().into());
            ui.set_edit_env(format_kv_map(&c.env).into());
            ui.set_edit_headers(format_kv_map(&c.headers).into());
            ui.set_edit_enabled(c.enabled);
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
            ui.set_edit_env(Default::default());
            ui.set_edit_headers(Default::default());
            ui.set_edit_enabled(true);
            ui.set_edit_central(true);
            ui.set_edit_codex(true);
            ui.set_edit_claude(true);
            ui.set_edit_ag(false);
            ui.set_edit_pi(false);
            ui.set_edit_dsh(false);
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
            shared.borrow().mcp.render_list(&ui);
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
}

impl RuntimeState {
    pub(super) fn enter_mcp(&mut self, window: &AppWindow) {
        let ui = window.global::<McpUi>();
        let available = !matches!(self.mode, DataMode::ReadOnly(_));
        ui.set_available(available);
        ui.set_demo(matches!(self.mode, DataMode::Demo));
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
            Ok(Response::Mcp(view)) => self.mcp.apply_response(&ui, view),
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
            "status-filter" => {
                if let Ok(v) = arg.parse() {
                    ui.set_status_filter(v);
                    self.mcp.render_list(&ui);
                }
            }
            "transport-filter" => {
                if let Ok(v) = arg.parse() {
                    ui.set_transport_filter(v);
                    self.mcp.render_list(&ui);
                }
            }
            "toggle-divergence" => {
                ui.set_divergence_only(!ui.get_divergence_only());
                self.mcp.render_list(&ui);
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
                    self.mcp.render_list(&ui);
                }
            }
            "view-mode" => {
                ui.set_list_view(arg == "1");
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
                ui.set_confirm_discard(false);
            }
            "discard-confirm" => {
                ui.set_confirm_discard(false);
                if let Some((pending_action, pending_arg)) = self.mcp.pending_discard.take() {
                    self.mcp.raw_dirty = false;
                    ui.set_raw_dirty(false);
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
                self.mcp.fill_editor(&ui, None);
            }
            "edit" => {
                let item = self.mcp.library.items.iter().find(|i| i.name == arg);
                self.mcp.fill_editor(&ui, item);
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
                    env: parse_kv_map(ui.get_edit_env().as_str()),
                    headers: parse_kv_map(ui.get_edit_headers().as_str()),
                    cwd,
                    enabled: ui.get_edit_enabled(),
                    has_extra_fields: false,
                };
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
                ui.set_panel(Default::default());
                let profile = McpState::active_profile(&ui);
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
