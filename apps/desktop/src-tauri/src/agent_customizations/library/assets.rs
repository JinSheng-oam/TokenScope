//! Thin Tauri command wrappers over `tokenscope_config::agent_customizations::library::assets`.
use tokenscope_config::agent_customizations::{
    library::assets::{self as core, SkillAssetEntry},
    CustomizationId,
};

#[tauri::command]
pub(crate) async fn list_skill_assets(id: CustomizationId) -> Result<Vec<SkillAssetEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || core::list_skill_assets(&id))
        .await
        .map_err(|_| "读取技能辅助文件任务失败")?
}

#[tauri::command]
pub(crate) async fn read_skill_asset(
    id: CustomizationId,
    relative_path: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || core::read_skill_asset(&id, &relative_path))
        .await
        .map_err(|_| "预览技能辅助文件任务失败")?
}
