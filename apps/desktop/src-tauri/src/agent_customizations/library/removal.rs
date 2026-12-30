//! Thin Tauri command wrappers over `tokenscope_config::agent_customizations::library::removal`.
use tokenscope_config::agent_customizations::library::removal::{
    self as core, TrashedSkillEntry,
};

#[tauri::command]
pub(crate) async fn preview_skill_removal(key: String) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || core::preview_removal(&key))
        .await
        .map_err(|_| "无法预览技能删除范围")?
}

#[tauri::command]
pub(crate) async fn delete_library_skill(
    key: String,
    expected_paths: Vec<String>,
) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || core::delete_skill(&key, &expected_paths))
        .await
        .map_err(|_| "技能删除任务失败")?
}

#[tauri::command]
pub(crate) async fn list_trashed_skills() -> Result<Vec<TrashedSkillEntry>, String> {
    tauri::async_runtime::spawn_blocking(core::list_trashed)
        .await
        .map_err(|_| "读取回收站任务失败")?
}

#[tauri::command]
pub(crate) async fn restore_trashed_skill(slot_path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || core::restore_trashed(&slot_path))
        .await
        .map_err(|_| "恢复技能任务失败")?
}

#[tauri::command]
pub(crate) async fn purge_trashed_skill(slot_path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || core::purge_trashed(&slot_path))
        .await
        .map_err(|_| "清理回收站任务失败")?
}
