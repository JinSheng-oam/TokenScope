//! Thin Tauri command wrappers over `tokenscope_config::agent_customizations`.
pub(crate) mod library;
pub(crate) mod mcp;

pub(crate) use tokenscope_config::agent_customizations::{
    display_path, is_link, read_path, replace_file, resolve, save_path, CustomizationEntry,
    CustomizationId, Root,
};
use tokenscope_config::agent_customizations as core;

#[tauri::command]
pub(crate) async fn list_customizations(
    provider: String,
) -> Result<Vec<CustomizationEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || core::list(&provider))
        .await
        .map_err(|_| "读取任务失败")?
}

#[tauri::command]
pub(crate) async fn read_customization(id: CustomizationId) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || core::read(&id))
        .await
        .map_err(|_| "读取任务失败")?
}

#[tauri::command]
pub(crate) async fn save_customization(
    id: CustomizationId,
    expected: Option<String>,
    content: String,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || core::save(&id, expected, content))
        .await
        .map_err(|_| "保存任务失败")?
}

#[tauri::command]
pub(crate) async fn prepare_instruction(
    provider: String,
    root: String,
    name: String,
) -> Result<CustomizationEntry, String> {
    tauri::async_runtime::spawn_blocking(move || core::prepare_instr(&provider, &root, &name))
        .await
        .map_err(|_| "准备指令草稿失败")?
}

#[tauri::command]
pub(crate) async fn delete_instruction(id: CustomizationId) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || core::delete_instr(&id))
        .await
        .map_err(|_| "删除指令任务失败")?
}

#[tauri::command]
pub(crate) async fn rename_customization(
    id: CustomizationId,
    new_name: String,
) -> Result<CustomizationEntry, String> {
    tauri::async_runtime::spawn_blocking(move || core::rename_item(&id, &new_name))
        .await
        .map_err(|_| "重命名任务失败")?
}

#[tauri::command]
pub(crate) async fn toggle_skill_enabled(
    id: CustomizationId,
    enabled: bool,
) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || core::toggle_skill(&id, enabled))
        .await
        .map_err(|_| "切换状态任务失败")?
}
