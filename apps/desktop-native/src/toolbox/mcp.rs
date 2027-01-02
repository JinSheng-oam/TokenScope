use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use tokenscope_config::agent_customizations::mcp::{
    self as core, McpDeployment, McpLibrary, McpLibraryItem, McpProviderStatus, McpServerEntry,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ProviderStatusDto {
    pub provider: String,
    pub installed: bool,
    pub ready: bool,
    pub path: String,
    pub format: String,
    pub error: Option<String>,
}

impl From<McpProviderStatus> for ProviderStatusDto {
    fn from(s: McpProviderStatus) -> Self {
        Self {
            provider: s.provider,
            installed: s.installed,
            ready: s.ready,
            path: s.path,
            format: s.format,
            error: s.error,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct DeploymentDto {
    pub provider: String,
    pub name: String,
    pub enabled: bool,
    pub transport: String,
    pub entry: McpServerEntry,
    pub differs_from_canonical: bool,
}

impl From<McpDeployment> for DeploymentDto {
    fn from(d: McpDeployment) -> Self {
        Self {
            provider: d.provider,
            name: d.name,
            enabled: d.enabled,
            transport: d.transport,
            entry: d.entry,
            differs_from_canonical: d.differs_from_canonical,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ItemDto {
    pub key: String,
    pub name: String,
    pub canonical: McpServerEntry,
    pub in_central: bool,
    pub enabled: bool,
    pub has_divergence: bool,
    pub deployments: Vec<DeploymentDto>,
}

impl From<McpLibraryItem> for ItemDto {
    fn from(item: McpLibraryItem) -> Self {
        Self {
            key: item.key,
            name: item.name,
            canonical: item.canonical,
            in_central: item.in_central,
            enabled: item.enabled,
            has_divergence: item.has_divergence,
            deployments: item.deployments.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct LibraryDto {
    pub central_path: String,
    pub items: Vec<ItemDto>,
    pub providers: Vec<ProviderStatusDto>,
}

impl From<McpLibrary> for LibraryDto {
    fn from(lib: McpLibrary) -> Self {
        let redacted = core::redact_library(&lib);
        Self {
            central_path: redacted.central_path,
            items: redacted.items.into_iter().map(Into::into).collect(),
            providers: redacted.providers.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) enum Action {
    List {
        profile: Option<String>,
    },
    ToggleProvider {
        name: String,
        source_entry: McpServerEntry,
        provider: String,
        profile: Option<String>,
        enabled: bool,
    },
    ToggleAll {
        name: String,
        source_entry: McpServerEntry,
        providers: Vec<String>,
        profile: Option<String>,
        enabled: bool,
    },
    SaveServer {
        original_name: Option<String>,
        entry: McpServerEntry,
        target_providers: Vec<String>,
        remove_from_providers: Vec<String>,
        provider_states: Option<BTreeMap<String, bool>>,
        profile: Option<String>,
        save_to_central: bool,
    },
    SaveProviderServer {
        target_provider: String,
        original_name: Option<String>,
        entry: McpServerEntry,
        profile: Option<String>,
    },
    BulkToggle {
        targets: Vec<(String, McpServerEntry)>,
        providers: Vec<String>,
        profile: Option<String>,
        enabled: bool,
    },
    BulkDelete {
        names: Vec<String>,
        profile: Option<String>,
    },
    ImportBatch {
        raw_json: String,
        target_providers: Vec<String>,
        profile: Option<String>,
        overwrite_existing: bool,
    },
    DeleteServer {
        name: String,
        target_providers: Vec<String>,
        profile: Option<String>,
        delete_central: bool,
    },
    ReadRaw {
        provider: String,
        profile: Option<String>,
    },
    SaveRaw {
        provider: String,
        profile: Option<String>,
        expected: String,
        draft: String,
    },
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct View {
    pub library: LibraryDto,
    pub raw_provider: String,
    pub raw_path: String,
    pub raw_format: String,
    pub raw_draft: String,
    pub raw_revision: String,
    pub notice: String,
}

pub(crate) fn run(action: Action) -> Result<View, String> {
    let mut view = View::default();
    match action {
        Action::List { profile } => {
            view.library = core::list_library(profile.as_deref())?.into();
        }
        Action::ToggleProvider {
            name,
            source_entry,
            provider,
            profile,
            enabled,
        } => {
            view.library = core::set_provider_enabled(
                &name,
                source_entry,
                &provider,
                profile.as_deref(),
                enabled,
            )?
            .into();
            view.notice = if enabled {
                format!("已在 {provider} 启用 {name}")
            } else {
                format!("已在 {provider} 停用 {name}")
            };
        }
        Action::ToggleAll {
            name,
            source_entry,
            providers,
            profile,
            enabled,
        } => {
            view.library = core::set_all_enabled(
                &name,
                source_entry,
                &providers,
                profile.as_deref(),
                enabled,
            )?
            .into();
            view.notice = if enabled {
                format!("已为全部目标启用 {name}")
            } else {
                format!("已为全部目标停用 {name}")
            };
        }
        Action::SaveServer {
            original_name,
            entry,
            target_providers,
            remove_from_providers,
            provider_states,
            profile,
            save_to_central,
        } => {
            let server_name = entry.name.clone();
            view.library = core::save_library_server(
                original_name.as_deref(),
                entry,
                &target_providers,
                &remove_from_providers,
                provider_states.as_ref(),
                profile.as_deref(),
                save_to_central,
            )?
            .into();
            view.notice = format!("已保存 MCP 服务器「{server_name}」");
        }
        Action::SaveProviderServer {
            target_provider,
            original_name,
            entry,
            profile,
        } => {
            let server_name = entry.name.clone();
            view.library = core::save_provider_server(
                &target_provider,
                original_name.as_deref(),
                entry,
                profile.as_deref(),
            )?
            .into();
            view.notice = format!("已单独更新 {target_provider} 中的「{server_name}」");
        }
        Action::BulkToggle {
            targets,
            providers,
            profile,
            enabled,
        } => {
            let mut ok = 0usize;
            let mut errors = Vec::new();
            for (name, source_entry) in targets {
                match core::set_all_enabled(
                    &name,
                    source_entry,
                    &providers,
                    profile.as_deref(),
                    enabled,
                ) {
                    Ok(_) => ok += 1,
                    Err(err) => errors.push(format!("{name}: {err}")),
                }
            }
            view.library = core::list_library(profile.as_deref())?.into();
            view.notice = if errors.is_empty() {
                format!(
                    "已批量{} {ok} 个 MCP 服务器",
                    if enabled { "启用" } else { "停用" }
                )
            } else {
                format!("批量操作部分完成：成功 {ok} · 失败 {}", errors.len())
            };
        }
        Action::BulkDelete { names, profile } => {
            let mut ok = 0usize;
            let mut errors = Vec::new();
            let current = core::list_library(profile.as_deref())?;
            for name in names {
                let targets: Vec<String> = current
                    .items
                    .iter()
                    .find(|i| i.name == name)
                    .map(|i| i.deployments.iter().map(|d| d.provider.clone()).collect())
                    .unwrap_or_default();
                match core::delete_library_server(&name, &targets, profile.as_deref(), true) {
                    Ok(_) => ok += 1,
                    Err(err) => errors.push(format!("{name}: {err}")),
                }
            }
            view.library = core::list_library(profile.as_deref())?.into();
            view.notice = if errors.is_empty() {
                format!("已批量删除 {ok} 个 MCP 服务器")
            } else {
                format!("批量删除部分完成：成功 {ok} · 失败 {}", errors.len())
            };
        }
        Action::ImportBatch {
            raw_json,
            target_providers,
            profile,
            overwrite_existing,
        } => {
            let entries = core::parse_json_entries(&raw_json)?;
            if entries.is_empty() {
                return Err("未解析到任何 MCP 服务器定义".into());
            }
            let result = core::import_library_batch(
                entries,
                &target_providers,
                profile.as_deref(),
                true,
                overwrite_existing,
            )?;
            view.library = result.library.into();
            view.notice = format!(
                "已导入 {} 个服务器，跳过 {} 个",
                result.imported_names.len(),
                result.skipped_names.len()
            );
        }
        Action::DeleteServer {
            name,
            target_providers,
            profile,
            delete_central,
        } => {
            view.library = core::delete_library_server(
                &name,
                &target_providers,
                profile.as_deref(),
                delete_central,
            )?
            .into();
            view.notice = format!("已删除 MCP 服务器「{name}」");
        }
        Action::ReadRaw { provider, profile } => {
            let raw = core::read_config(&provider, profile.as_deref())?;
            view.raw_provider = provider;
            view.raw_path = raw.path;
            view.raw_format = raw.format.to_owned();
            view.raw_draft = raw.draft;
            view.raw_revision = raw.revision;
            view.library = core::list_library(profile.as_deref())?.into();
        }
        Action::SaveRaw {
            provider,
            profile,
            expected,
            draft,
        } => {
            let raw = core::save_config(&provider, profile.as_deref(), &expected, &draft)?;
            view.raw_provider = provider;
            view.raw_path = raw.path;
            view.raw_format = raw.format.to_owned();
            view.raw_draft = raw.draft;
            view.raw_revision = raw.revision;
            view.library = core::list_library(profile.as_deref())?.into();
            view.notice = "已保存原始配置文件".into();
        }
    }
    Ok(view)
}
