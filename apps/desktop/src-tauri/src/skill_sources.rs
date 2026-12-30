//! Thin Tauri command wrappers over `tokenscope_config::skill_sources`.
use crate::update_network::load_config;
use std::collections::HashMap;
use tauri::AppHandle;
use tokenscope_config::{
    agent_customizations::CustomizationId,
    skill_sources::{
        self as core, DetectedSkillSource, Inspection, Source, UpdateInfo, UpdateOutcome,
    },
};

#[tauri::command]
pub(crate) async fn import_local_skill(path: String, name: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || core::import_local(&path, &name))
        .await
        .map_err(|_| "本机技能导入任务失败")?
}

#[tauri::command]
pub(crate) async fn inspect_skill_source(
    app: AppHandle,
    input: String,
) -> Result<Inspection, String> {
    let proxy = load_config(&app);
    tauri::async_runtime::spawn_blocking(move || core::inspect(&input, Some(&proxy)))
        .await
        .map_err(|_| "预览任务失败")?
}

#[tauri::command]
pub(crate) async fn install_skill_source(
    app: AppHandle,
    id: CustomizationId,
    source: Source,
    revision: String,
    skill_path: String,
    target_providers: Option<Vec<String>>,
    sync_modes: Option<HashMap<String, String>>,
) -> Result<(), String> {
    let proxy = load_config(&app);
    tauri::async_runtime::spawn_blocking(move || {
        core::install_source(
            &id,
            source,
            &revision,
            &skill_path,
            target_providers.as_deref(),
            sync_modes.as_ref(),
            Some(&proxy),
        )
    })
    .await
    .map_err(|_| "安装任务失败")?
}

#[tauri::command]
pub(crate) async fn check_skill_update(
    app: AppHandle,
    id: CustomizationId,
) -> Result<UpdateInfo, String> {
    let proxy = load_config(&app);
    tauri::async_runtime::spawn_blocking(move || core::check(&id, Some(&proxy)))
        .await
        .map_err(|_| "检查任务失败")?
}

#[tauri::command]
pub(crate) async fn check_skill_updates(
    app: AppHandle,
    ids: Vec<CustomizationId>,
) -> Result<Vec<Result<UpdateInfo, String>>, String> {
    let proxy = load_config(&app);
    tauri::async_runtime::spawn_blocking(move || core::check_batch(&ids, Some(&proxy)))
        .await
        .map_err(|_| "检查任务失败".into())
}

#[tauri::command]
pub(crate) async fn update_skill_source(
    app: AppHandle,
    id: CustomizationId,
) -> Result<UpdateOutcome, String> {
    let proxy = load_config(&app);
    tauri::async_runtime::spawn_blocking(move || core::update(&id, Some(&proxy)))
        .await
        .map_err(|_| "更新任务失败")?
}

#[tauri::command]
pub(crate) async fn detect_skill_source(
    app: AppHandle,
    id: CustomizationId,
) -> Result<Option<String>, String> {
    let proxy = load_config(&app);
    tauri::async_runtime::spawn_blocking(move || core::detect_source(&id, Some(&proxy)))
        .await
        .map_err(|_| "检测来源任务失败")?
}

#[tauri::command]
pub(crate) async fn detect_skill_sources_batch(
    app: AppHandle,
    ids: Vec<CustomizationId>,
) -> Result<Vec<DetectedSkillSource>, String> {
    let proxy = load_config(&app);
    tauri::async_runtime::spawn_blocking(move || core::detect_sources_batch(&ids, Some(&proxy)))
        .await
        .map_err(|_| "批量检测来源任务失败".into())
}

#[tauri::command]
pub(crate) async fn adopt_skill_source(
    app: AppHandle,
    id: CustomizationId,
    source_input: String,
    candidate_path: Option<String>,
) -> Result<UpdateInfo, String> {
    let proxy = load_config(&app);
    tauri::async_runtime::spawn_blocking(move || {
        core::adopt_source(&id, &source_input, candidate_path.as_deref(), Some(&proxy))
    })
    .await
    .map_err(|_| "纳管任务失败")?
}
