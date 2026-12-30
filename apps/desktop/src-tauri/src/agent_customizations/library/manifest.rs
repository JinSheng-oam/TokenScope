use super::build_skill_library;
use crate::ai_assistant::summary_cache_dir;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager};

const PRESETS_FILE: &str = "skill-presets.json";
const MAX_MANIFEST_BYTES: usize = 2 * 1024 * 1024;
const MAX_PRESETS: usize = 40;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SkillManifestItem {
    pub(crate) name: String,
    pub(crate) source_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) subpath: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) revision: Option<String>,
    #[serde(default)]
    pub(crate) enabled_providers: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) tags: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SkillsManifest {
    pub(crate) version: u32,
    pub(crate) skills: Vec<SkillManifestItem>,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct ManifestDiffItem {
    pub(crate) name: String,
    pub(crate) status: &'static str, // "installed" | "missing_remote" | "missing_local"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) subpath: Option<String>,
    pub(crate) enabled_providers: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct ManifestImportPreview {
    pub(crate) total: usize,
    pub(crate) installed: usize,
    pub(crate) missing_remote: usize,
    pub(crate) missing_local: usize,
    pub(crate) items: Vec<ManifestDiffItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SkillPreset {
    pub(crate) name: String,
    /// Map from skill key (`skill:name`) to enabled provider ids.
    pub(crate) enabled_matrix: BTreeMap<String, Vec<String>>,
    pub(crate) updated_at_ms: i64,
}

fn presets_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("无法获取应用数据目录：{e}"))?;
    Ok(dir.join(PRESETS_FILE))
}

fn atomic_write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败：{e}"))?;
    }
    let data = serde_json::to_vec_pretty(value).map_err(|e| format!("序列化失败：{e}"))?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let tmp = path.with_file_name(format!(
        "{}.tmp-{}-{nanos}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("data"),
        std::process::id()
    ));
    let result = (|| {
        let mut file = fs::File::create(&tmp).map_err(|e| format!("创建临时文件失败：{e}"))?;
        file.write_all(&data).map_err(|e| format!("写入失败：{e}"))?;
        file.sync_all().map_err(|e| format!("刷新失败：{e}"))?;
        drop(file);
        fs::rename(&tmp, path).map_err(|e| format!("保存失败：{e}"))
    })();
    if result.is_err() && tmp.exists() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn sanitize_manifest_url(url: Option<String>) -> Option<String> {
    let trimmed = url?.trim().to_string();
    if trimmed.starts_with("https://github.com/") || trimmed.starts_with("https://skills.sh/") {
        Some(trimmed)
    } else {
        None
    }
}

fn build_manifest_from_library(summary_cache: Option<&Path>) -> Result<SkillsManifest, String> {
    let library = build_skill_library(summary_cache)?;
    let mut skills = Vec::new();
    for item in library.items.into_iter().filter(|i| !i.builtin) {
        let enabled_providers: Vec<String> = item
            .deployments
            .into_iter()
            .filter(|d| d.enabled)
            .map(|d| d.provider)
            .collect();
        let url = sanitize_manifest_url(item.source.resolved_url.or(item.source.source_ref));
        skills.push(SkillManifestItem {
            name: item.name,
            source_type: item.source.source_type,
            url,
            subpath: item.source.subpath,
            revision: item.source.revision,
            enabled_providers,
            tags: item.frontmatter_meta.tags,
        });
    }
    Ok(SkillsManifest { version: 1, skills })
}

fn diff_manifest(raw_json: &str, existing_names: &HashSet<String>) -> Result<ManifestImportPreview, String> {
    if raw_json.len() > MAX_MANIFEST_BYTES {
        return Err("清单文件超过 2 MiB 限制".into());
    }
    let manifest: SkillsManifest =
        serde_json::from_str(raw_json).map_err(|e| format!("清单格式无效：{e}"))?;
    if manifest.version != 1 {
        return Err("不支持的清单版本（仅支持 version: 1）".into());
    }
    let mut items = Vec::with_capacity(manifest.skills.len());
    let mut installed = 0usize;
    let mut missing_remote = 0usize;
    let mut missing_local = 0usize;
    for skill in manifest.skills {
        let key = skill.name.to_ascii_lowercase();
        let safe_url = sanitize_manifest_url(skill.url);
        let status = if existing_names.contains(&key) {
            installed += 1;
            "installed"
        } else if safe_url.is_some() {
            missing_remote += 1;
            "missing_remote"
        } else {
            missing_local += 1;
            "missing_local"
        };
        items.push(ManifestDiffItem {
            name: skill.name,
            status,
            url: safe_url,
            subpath: skill.subpath,
            enabled_providers: skill.enabled_providers,
        });
    }
    Ok(ManifestImportPreview {
        total: items.len(),
        installed,
        missing_remote,
        missing_local,
        items,
    })
}

#[tauri::command]
pub(crate) async fn export_skills_manifest(app: AppHandle) -> Result<String, String> {
    let cache_dir = summary_cache_dir(&app).ok();
    tauri::async_runtime::spawn_blocking(move || {
        let manifest = build_manifest_from_library(cache_dir.as_deref())?;
        serde_json::to_string_pretty(&manifest).map_err(|e| format!("序列化清单失败：{e}"))
    })
    .await
    .map_err(|_| "导出清单任务失败")?
}

#[tauri::command]
pub(crate) async fn preview_manifest_import(
    raw_json: String,
) -> Result<ManifestImportPreview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let library = build_skill_library(None)?;
        let existing: HashSet<String> = library
            .items
            .into_iter()
            .filter(|i| !i.builtin)
            .map(|i| i.name.to_ascii_lowercase())
            .collect();
        diff_manifest(&raw_json, &existing)
    })
    .await
    .map_err(|_| "预览清单导入任务失败")?
}

#[tauri::command]
pub(crate) async fn list_skill_presets(app: AppHandle) -> Result<Vec<SkillPreset>, String> {
    let path = presets_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        if !path.is_file() {
            return Ok(Vec::new());
        }
        let data = fs::read(&path).map_err(|e| format!("读取预设失败：{e}"))?;
        let presets: Vec<SkillPreset> =
            serde_json::from_slice(&data).unwrap_or_default();
        Ok(presets)
    })
    .await
    .map_err(|_| "读取预设任务失败")?
}

#[tauri::command]
pub(crate) async fn save_skill_presets(
    app: AppHandle,
    presets: Vec<SkillPreset>,
) -> Result<Vec<SkillPreset>, String> {
    if presets.len() > MAX_PRESETS {
        return Err("最多保存 40 个场景预设".into());
    }
    let path = presets_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        atomic_write_json(&path, &presets)?;
        Ok(presets)
    })
    .await
    .map_err(|_| "保存预设任务失败")?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_diff_classifies_installed_remote_and_local_without_untrusted_urls() {
        let raw = r#"{
          "version": 1,
          "skills": [
            { "name": "tdd", "source_type": "git", "url": "https://github.com/o/r.git", "enabled_providers": ["codex"] },
            { "name": "new-one", "source_type": "git", "url": "https://github.com/o/r2.git", "subpath": "skills/new", "enabled_providers": ["claude"] },
            { "name": "evil", "source_type": "git", "url": "https://evil.example/a/b", "enabled_providers": [] }
          ]
        }"#;
        let existing = HashSet::from(["tdd".to_string()]);
        let preview = diff_manifest(raw, &existing).unwrap();
        assert_eq!(preview.installed, 1);
        assert_eq!(preview.missing_remote, 1);
        assert_eq!(preview.missing_local, 1);
        assert_eq!(preview.items[2].url, None);
    }
}
