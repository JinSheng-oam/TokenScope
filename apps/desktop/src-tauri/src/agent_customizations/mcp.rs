//! Thin Tauri command wrappers over `tokenscope_config::agent_customizations::mcp`.
use std::collections::BTreeMap;
use tokenscope_config::agent_customizations::mcp::{
    self as core, McpBatchImportResult, McpLibrary, McpServerEntry, McpView,
};

#[tauri::command]
pub(crate) async fn read_mcp_config(
    provider: String,
    profile: Option<String>,
) -> Result<McpView, String> {
    tauri::async_runtime::spawn_blocking(move || core::read_config(&provider, profile.as_deref()))
        .await
        .map_err(|_| "读取 MCP 配置失败")?
}

#[tauri::command]
pub(crate) async fn save_mcp_config(
    provider: String,
    profile: Option<String>,
    expected: String,
    draft: String,
) -> Result<McpView, String> {
    tauri::async_runtime::spawn_blocking(move || {
        core::save_config(&provider, profile.as_deref(), &expected, &draft)
    })
    .await
    .map_err(|_| "保存 MCP 配置失败")?
}

#[tauri::command]
pub(crate) async fn upsert_mcp_server(
    provider: String,
    profile: Option<String>,
    expected: String,
    original_name: Option<String>,
    entry: McpServerEntry,
) -> Result<McpView, String> {
    tauri::async_runtime::spawn_blocking(move || {
        core::upsert_server(
            &provider,
            profile.as_deref(),
            &expected,
            original_name.as_deref(),
            entry,
        )
    })
    .await
    .map_err(|_| "保存 MCP 服务器失败")?
}

#[tauri::command]
pub(crate) async fn delete_mcp_server(
    provider: String,
    profile: Option<String>,
    expected: String,
    name: String,
) -> Result<McpView, String> {
    tauri::async_runtime::spawn_blocking(move || {
        core::delete_server(&provider, profile.as_deref(), &expected, &name)
    })
    .await
    .map_err(|_| "删除 MCP 服务器失败")?
}

#[tauri::command]
pub(crate) async fn list_mcp_library(profile: Option<String>) -> Result<McpLibrary, String> {
    tauri::async_runtime::spawn_blocking(move || core::list_library(profile.as_deref()))
        .await
        .map_err(|_| "读取统一 MCP 库失败")?
}

#[tauri::command]
pub(crate) async fn set_mcp_provider_enabled(
    name: String,
    source_entry: McpServerEntry,
    target_provider: String,
    profile: Option<String>,
    enabled: bool,
) -> Result<McpLibrary, String> {
    tauri::async_runtime::spawn_blocking(move || {
        core::set_provider_enabled(
            &name,
            source_entry,
            &target_provider,
            profile.as_deref(),
            enabled,
        )
    })
    .await
    .map_err(|_| "切换 MCP 工具启用状态失败")?
}

#[tauri::command]
pub(crate) async fn set_mcp_all_enabled(
    name: String,
    source_entry: McpServerEntry,
    target_providers: Option<Vec<String>>,
    profile: Option<String>,
    enabled: bool,
) -> Result<McpLibrary, String> {
    let providers = target_providers.unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || {
        core::set_all_enabled(&name, source_entry, &providers, profile.as_deref(), enabled)
    })
    .await
    .map_err(|_| "批量切换 MCP 状态失败")?
}

#[tauri::command]
pub(crate) async fn save_mcp_library_server(
    original_name: Option<String>,
    entry: McpServerEntry,
    target_providers: Vec<String>,
    remove_from_providers: Option<Vec<String>>,
    provider_states: Option<BTreeMap<String, bool>>,
    profile: Option<String>,
    save_to_central: bool,
) -> Result<McpLibrary, String> {
    let removals = remove_from_providers.unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || {
        core::save_library_server(
            original_name.as_deref(),
            entry,
            &target_providers,
            &removals,
            provider_states.as_ref(),
            profile.as_deref(),
            save_to_central,
        )
    })
    .await
    .map_err(|_| "保存统一 MCP 服务器失败")?
}

#[tauri::command]
pub(crate) async fn save_mcp_provider_server(
    target_provider: String,
    original_name: Option<String>,
    entry: McpServerEntry,
    profile: Option<String>,
) -> Result<McpLibrary, String> {
    tauri::async_runtime::spawn_blocking(move || {
        core::save_provider_server(
            &target_provider,
            original_name.as_deref(),
            entry,
            profile.as_deref(),
        )
    })
    .await
    .map_err(|_| "保存工具独立 MCP 配置失败")?
}

#[tauri::command]
pub(crate) async fn import_mcp_library_batch(
    entries: Vec<McpServerEntry>,
    target_providers: Vec<String>,
    profile: Option<String>,
    save_to_central: bool,
    overwrite_existing: bool,
) -> Result<McpBatchImportResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        core::import_library_batch(
            entries,
            &target_providers,
            profile.as_deref(),
            save_to_central,
            overwrite_existing,
        )
    })
    .await
    .map_err(|_| "批量导入 MCP 配置失败")?
}

#[tauri::command]
pub(crate) async fn delete_mcp_library_server(
    name: String,
    target_providers: Option<Vec<String>>,
    profile: Option<String>,
    delete_central: bool,
) -> Result<McpLibrary, String> {
    let providers = target_providers.unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || {
        core::delete_library_server(&name, &providers, profile.as_deref(), delete_central)
    })
    .await
    .map_err(|_| "删除 MCP 服务器失败")?
}
