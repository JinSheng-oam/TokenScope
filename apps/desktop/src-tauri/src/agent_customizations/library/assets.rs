use super::{is_link, path_is_within, resolve, CustomizationId};
use serde::Serialize;
use std::{
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
};

const MAX_ASSET_FILES: usize = 200;
const MAX_ASSET_DEPTH: usize = 4;
const MAX_ASSET_PREVIEW_BYTES: u64 = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct SkillAssetEntry {
    pub(crate) path: String,
    pub(crate) size_bytes: u64,
    pub(crate) text_previewable: bool,
}

fn is_skipped_name(name: &str) -> bool {
    name == ".git" || name.starts_with(".tokenscope-")
}

fn is_text_extension(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "md" | "txt"
            | "json"
            | "yaml"
            | "yml"
            | "toml"
            | "sh"
            | "bash"
            | "ps1"
            | "bat"
            | "cmd"
            | "py"
            | "js"
            | "mjs"
            | "ts"
            | "rs"
            | "css"
            | "html"
            | "svg"
            | "xml"
            | "csv"
            | "ini"
            | "cfg"
    )
}

fn list_assets_in_dir(base_dir: &Path) -> Result<Vec<SkillAssetEntry>, String> {
    let base_canon = fs::canonicalize(base_dir).map_err(|e| format!("无法访问技能目录：{e}"))?;
    let mut entries = Vec::new();
    let mut stack = vec![(base_canon.clone(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let iter = match fs::read_dir(&dir) {
            Ok(iter) => iter,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("读取辅助文件目录失败：{e}")),
        };
        for item in iter {
            let item = item.map_err(|e| format!("读取辅助文件失败：{e}"))?;
            let name = item.file_name().to_string_lossy().into_owned();
            if is_skipped_name(&name) {
                continue;
            }
            let path = item.path();
            if is_link(&path) {
                continue;
            }
            let Ok(ft) = item.file_type() else {
                continue;
            };
            if ft.is_dir() {
                if depth < MAX_ASSET_DEPTH {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            if !ft.is_file() {
                continue;
            }
            let Ok(rel_path) = path.strip_prefix(&base_canon) else {
                continue;
            };
            let rel = rel_path.to_string_lossy().replace('\\', "/");
            if rel.eq_ignore_ascii_case("SKILL.md")
                || rel.eq_ignore_ascii_case("SKILL.md.disabled")
            {
                continue;
            }
            let size_bytes = item.metadata().map(|m| m.len()).unwrap_or(0);
            let text_previewable =
                is_text_extension(&path) && size_bytes <= MAX_ASSET_PREVIEW_BYTES;
            entries.push(SkillAssetEntry {
                path: rel,
                size_bytes,
                text_previewable,
            });
            if entries.len() >= MAX_ASSET_FILES {
                entries.sort_by(|a, b| a.path.cmp(&b.path));
                return Ok(entries);
            }
        }
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(entries)
}

fn read_asset_in_dir(base_dir: &Path, relative_path: &str) -> Result<String, String> {
    let trimmed = relative_path.trim().replace('\\', "/");
    if trimmed.is_empty() || trimmed.len() > 512 {
        return Err("无效的辅助文件路径".into());
    }
    let base_canon = fs::canonicalize(base_dir).map_err(|e| format!("无法访问技能目录：{e}"))?;
    let mut current = base_canon.clone();
    for component in Path::new(&trimmed).components() {
        match component {
            Component::Normal(part) => {
                let name = part.to_string_lossy();
                if is_skipped_name(&name) {
                    return Err("不允许读取内部元数据文件".into());
                }
                current.push(part);
                if is_link(&current) {
                    return Err("不允许读取符号链接文件".into());
                }
            }
            _ => return Err("辅助文件路径包含非法段".into()),
        }
    }
    let target_canon = fs::canonicalize(&current).map_err(|_| "辅助文件不存在")?;
    if !path_is_within(&target_canon, &base_canon) {
        return Err("辅助文件路径超出技能目录范围".into());
    }
    if !target_canon.is_file() {
        return Err("目标不是普通文件".into());
    }
    if !is_text_extension(&target_canon) {
        return Err("该文件类型暂不支持文本预览".into());
    }
    let file = fs::File::open(&target_canon).map_err(|e| format!("读取文件失败：{e}"))?;
    let mut buf = Vec::new();
    file.take(MAX_ASSET_PREVIEW_BYTES.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| format!("读取文件失败：{e}"))?;
    if buf.len() as u64 > MAX_ASSET_PREVIEW_BYTES {
        return Err("辅助文件超过 256 KiB 预览上限".into());
    }
    String::from_utf8(buf).map_err(|_| "文件不是有效的 UTF-8 文本".into())
}

fn resolve_skill_dir(id: &CustomizationId) -> Result<PathBuf, String> {
    let (root, path) = resolve(id)?;
    if root.kind != "skill" {
        return Err("仅支持查看技能辅助文件".into());
    }
    path.parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "无效的技能目录".into())
}

#[tauri::command]
pub(crate) async fn list_skill_assets(id: CustomizationId) -> Result<Vec<SkillAssetEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = resolve_skill_dir(&id)?;
        list_assets_in_dir(&dir)
    })
    .await
    .map_err(|_| "读取技能辅助文件任务失败")?
}

#[tauri::command]
pub(crate) async fn read_skill_asset(
    id: CustomizationId,
    relative_path: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = resolve_skill_dir(&id)?;
        read_asset_in_dir(&dir, &relative_path)
    })
    .await
    .map_err(|_| "预览技能辅助文件任务失败")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn lists_assets_and_blocks_traversal_and_internal_files() {
        let base = std::env::temp_dir().join(format!(
            "tokenscope-skill-assets-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(base.join("references")).unwrap();
        fs::write(base.join("SKILL.md"), "# Skill").unwrap();
        fs::write(base.join(".tokenscope-source.json"), "{}").unwrap();
        fs::write(base.join("references/guide.md"), "Guide text").unwrap();

        let listed = list_assets_in_dir(&base).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].path, "references/guide.md");
        assert!(listed[0].text_previewable);

        assert_eq!(
            read_asset_in_dir(&base, "references/guide.md").unwrap(),
            "Guide text"
        );
        assert!(read_asset_in_dir(&base, "../secret.txt").is_err());
        assert!(read_asset_in_dir(&base, ".tokenscope-source.json").is_err());
        fs::remove_dir_all(&base).unwrap();
    }
}
