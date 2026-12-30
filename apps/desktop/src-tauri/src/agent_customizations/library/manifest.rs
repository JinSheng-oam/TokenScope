//! Thin Tauri command wrappers over `tokenscope_config::agent_customizations::library::manifest`.
use crate::ai_assistant::summary_cache_dir;
use std::path::PathBuf;
use tauri::{AppHandle, Manager};
use tokenscope_config::agent_customizations::library::manifest::{
    self as core, ManifestImportPreview, SkillPreset, PRESETS_FILE,
};

fn presets_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("无法获取应用数据目录：{e}"))?;
    Ok(dir.join(PRESETS_FILE))
}

#[tauri::command]
pub(crate) async fn export_skills_manifest(app: AppHandle) -> Result<String, String> {
    let cache_dir = summary_cache_dir(&app).ok();
    tauri::async_runtime::spawn_blocking(move || core::export_manifest(cache_dir.as_deref()))
        .await
        .map_err(|_| "导出清单任务失败")?
}

#[tauri::command]
pub(crate) async fn preview_manifest_import(
    raw_json: String,
) -> Result<ManifestImportPreview, String> {
    tauri::async_runtime::spawn_blocking(move || core::preview_import(&raw_json))
        .await
        .map_err(|_| "预览清单导入任务失败")?
}

#[tauri::command]
pub(crate) async fn list_skill_presets(app: AppHandle) -> Result<Vec<SkillPreset>, String> {
    let path = presets_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || core::load_presets(&path))
        .await
        .map_err(|_| "读取预设任务失败")?
}

#[tauri::command]
pub(crate) async fn save_skill_presets(
    app: AppHandle,
    presets: Vec<SkillPreset>,
) -> Result<Vec<SkillPreset>, String> {
    let path = presets_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = core::lock_presets()?;
        core::save_presets(&path, &presets)
    })
    .await
    .map_err(|_| "保存预设任务失败")?
}
