//! Thin Tauri command wrappers over `tokenscope_config::agent_customizations::library`.
pub(crate) mod assets;
pub(crate) mod manifest;
pub(crate) mod removal;

use crate::ai_assistant::summary_cache_dir;
use std::collections::HashMap;
use tokenscope_config::agent_customizations::{library as core, CustomizationId};

pub(crate) use core::SkillLibrary;

#[tauri::command]
pub(crate) async fn list_skill_library(app: tauri::AppHandle) -> Result<SkillLibrary, String> {
    let cache_dir = summary_cache_dir(&app).ok();
    tauri::async_runtime::spawn_blocking(move || core::build_skill_library(cache_dir.as_deref()))
        .await
        .map_err(|_| "读取技能库任务失败")?
}

#[tauri::command]
pub(crate) async fn set_skill_provider_enabled(
    source_id: CustomizationId,
    target_provider: String,
    enabled: bool,
    sync_mode: Option<String>,
) -> Result<bool, String> {
    let mode = sync_mode.unwrap_or_else(|| "link".into());
    tauri::async_runtime::spawn_blocking(move || {
        core::set_skill_provider_enabled(&source_id, &target_provider, enabled, &mode)
    })
    .await
    .map_err(|_| "切换工具技能状态任务失败")?
}

#[tauri::command]
pub(crate) async fn set_skill_all_enabled(
    source_id: CustomizationId,
    enabled: bool,
    sync_mode: Option<String>,
    target_providers: Option<Vec<String>>,
    provider_sync_modes: Option<HashMap<String, String>>,
) -> Result<bool, String> {
    let mode = sync_mode.unwrap_or_else(|| "link".into());
    let providers = target_providers.unwrap_or_default();
    let mode_map = provider_sync_modes.unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || {
        core::set_skill_all_enabled(&source_id, enabled, &mode, providers, &mode_map)
    })
    .await
    .map_err(|_| "批量切换技能状态任务失败")?
}

#[tauri::command]
pub(crate) async fn apply_provider_sync_mode(
    target_provider: String,
    sync_mode: String,
    managed_keys: Vec<String>,
) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || {
        core::apply_provider_sync_mode(&target_provider, &sync_mode, &managed_keys)
    })
    .await
    .map_err(|_| "切换应用同步方式任务失败")?
}
