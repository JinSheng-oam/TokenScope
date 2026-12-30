use super::build_skill_library;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Write,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub const PRESETS_FILE: &str = "skill-presets.json";
const MAX_MANIFEST_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_PRESETS: usize = 40;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SkillManifestItem {
    pub name: String,
    pub source_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subpath: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    #[serde(default)]
    pub enabled_providers: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SkillsManifest {
    pub version: u32,
    pub skills: Vec<SkillManifestItem>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ManifestDiffItem {
    pub name: String,
    pub status: &'static str, // "installed" | "missing_remote" | "missing_local"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subpath: Option<String>,
    pub enabled_providers: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ManifestImportPreview {
    pub total: usize,
    pub installed: usize,
    pub missing_remote: usize,
    pub missing_local: usize,
    pub items: Vec<ManifestDiffItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SkillPreset {
    pub name: String,
    /// Map from skill key (`skill:name`) to enabled provider ids.
    pub enabled_matrix: BTreeMap<String, Vec<String>>,
    pub updated_at_ms: i64,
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
        file.write_all(&data)
            .map_err(|e| format!("写入失败：{e}"))?;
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

fn diff_manifest(
    raw_json: &str,
    existing_names: &HashSet<String>,
) -> Result<ManifestImportPreview, String> {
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

pub fn export_manifest(summary_cache_dir: Option<&Path>) -> Result<String, String> {
    let manifest = build_manifest_from_library(summary_cache_dir)?;
    serde_json::to_string_pretty(&manifest).map_err(|e| format!("序列化清单失败：{e}"))
}

pub fn preview_import(raw_json: &str) -> Result<ManifestImportPreview, String> {
    let library = build_skill_library(None)?;
    let existing: HashSet<String> = library
        .items
        .into_iter()
        .filter(|i| !i.builtin)
        .map(|i| i.name.to_ascii_lowercase())
        .collect();
    diff_manifest(raw_json, &existing)
}

pub fn lock_presets() -> Result<fs::File, String> {
    crate::mutation_lock("presets")
}

pub fn load_presets(path: &Path) -> Result<Vec<SkillPreset>, String> {
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let data = fs::read(path).map_err(|e| format!("读取预设失败：{e}"))?;
    serde_json::from_slice(&data).map_err(|err| format!("无法解析已有预设：{err}"))
}

pub fn save_presets(path: &Path, presets: &[SkillPreset]) -> Result<Vec<SkillPreset>, String> {
    if presets.len() > MAX_PRESETS {
        return Err("最多保存 40 个场景预设".into());
    }
    atomic_write_json(path, &presets)?;
    Ok(presets.to_vec())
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
