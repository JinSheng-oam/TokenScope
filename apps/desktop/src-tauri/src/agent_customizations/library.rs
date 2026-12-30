use super::{
    display_path, is_link, list, paths::skill_provider_installed, require_skill_provider_installed,
    resolve, roots, valid_skill_name, CustomizationId,
};
use crate::{
    ai_assistant::{read_cached_summary, summary_cache_dir, SkillSummary},
    skill_sources::{legacy_sources, read_local_source_record, LegacySource, LOCAL_IMPORT_META},
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};

pub(crate) mod assets;
pub(crate) mod diagnostics;
pub(crate) mod manifest;
pub(crate) mod removal;

use diagnostics::{
    analyze_skill_metadata, SkillDiagnostic, SkillFrontmatterMeta, SkillTokenEstimate,
};

const PROVIDERS: &[&str] = &["codex", "claude", "antigravity", "pi", "deepseek"];
pub(crate) static SKILL_MUTATION_LOCK: Mutex<()> = Mutex::new(());
static BACKUP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Serialize)]
pub(crate) struct SkillDeployment {
    pub(crate) id: CustomizationId,
    pub(crate) provider: String,
    pub(crate) root: String,
    pub(crate) path: String,
    pub(crate) enabled: bool,
    pub(crate) linked: bool,
    pub(crate) sync_mode: String, // "link" | "copy"
    pub(crate) editable: bool,
    pub(crate) builtin: bool,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct SkillSourceInfo {
    pub(crate) source_type: String,
    pub(crate) source_group: String,
    pub(crate) source_ref: Option<String>,
    pub(crate) resolved_url: Option<String>,
    pub(crate) subpath: Option<String>,
    pub(crate) revision: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct SkillLibraryItem {
    pub(crate) key: String,
    pub(crate) name: String,
    pub(crate) primary_id: CustomizationId,
    pub(crate) path: String,
    pub(crate) exists: bool,
    pub(crate) editable: bool,
    pub(crate) builtin: bool,
    pub(crate) linked: bool,
    pub(crate) enabled: bool,
    pub(crate) description: String,
    pub(crate) summary: Option<SkillSummary>,
    pub(crate) source: SkillSourceInfo,
    pub(crate) deployments: Vec<SkillDeployment>,
    pub(crate) token_estimate: SkillTokenEstimate,
    pub(crate) frontmatter_meta: SkillFrontmatterMeta,
    pub(crate) diagnostics: Vec<SkillDiagnostic>,
}

fn read_prefix(path: &Path, limit: usize) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let mut buf = vec![0u8; limit];
    let n = file.read(&mut buf).ok()?;
    buf.truncate(n);
    let valid_len = match std::str::from_utf8(&buf) {
        Ok(text) => return Some(text.to_owned()),
        Err(err) => err.valid_up_to(),
    };
    Some(String::from_utf8_lossy(&buf[..valid_len]).into_owned())
}

pub(crate) fn extract_frontmatter_description(content: &str) -> String {
    let normalized = content.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut lines = normalized.lines();
    let Some(first) = lines.next() else {
        return String::new();
    };
    if first.trim() != "---" {
        return String::new();
    }

    let mut fm_lines = Vec::new();
    let mut closed = false;
    for line in lines {
        let trimmed = line.trim();
        if trimmed == "---" || trimmed == "..." {
            closed = true;
            break;
        }
        fm_lines.push(line);
    }
    if !closed {
        return String::new();
    }

    let mut idx = 0;
    while idx < fm_lines.len() {
        let line = fm_lines[idx];
        // Match only top-level description keys so nested YAML fields are ignored.
        if let Some(rest) = line.strip_prefix("description:") {
            let value = rest.trim();
            if matches!(value, ">" | "|" | ">-" | "|-" | ">+" | "|+") {
                let mut block = Vec::new();
                idx += 1;
                while idx < fm_lines.len() {
                    let next = fm_lines[idx];
                    if next.starts_with(' ') || next.starts_with('\t') || next.trim().is_empty() {
                        let part = next.trim();
                        if !part.is_empty() {
                            block.push(part);
                        }
                        idx += 1;
                    } else {
                        break;
                    }
                }
                return block.join(" ");
            }
            return value
                .trim_matches(|c| c == '"' || c == '\'')
                .trim()
                .to_string();
        }
        idx += 1;
    }
    String::new()
}

fn extract_github_owner_repo(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix("git@github.com:") {
        let clean = rest.trim_end_matches(".git");
        let mut parts = clean.split('/');
        let owner = parts.next()?.trim();
        let repo = parts.next()?.trim();
        if !owner.is_empty() && !repo.is_empty() {
            return Some((
                format!("{owner}/{repo}"),
                format!("https://github.com/{owner}/{repo}.git"),
            ));
        }
    }
    if let Some(pos) = trimmed.find("github.com/") {
        let rest = &trimmed[pos + "github.com/".len()..];
        let clean = rest.trim_end_matches(".git");
        let mut parts = clean.split('/');
        let owner = parts.next()?.trim();
        let repo = parts.next()?.trim();
        if !owner.is_empty() && !repo.is_empty() {
            return Some((
                format!("{owner}/{repo}"),
                format!("https://github.com/{owner}/{repo}.git"),
            ));
        }
    }
    if !trimmed.contains("://") && !trimmed.contains(' ') && !trimmed.starts_with('.') {
        let mut parts = trimmed.split('/');
        let owner = parts.next()?.trim();
        let repo = parts.next()?.trim().trim_end_matches(".git");
        if !owner.is_empty()
            && !repo.is_empty()
            && owner
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
            && repo
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
        {
            return Some((
                format!("{owner}/{repo}"),
                format!("https://github.com/{owner}/{repo}.git"),
            ));
        }
    }
    None
}

fn read_git_origin_url(dir: &Path) -> Option<String> {
    let config_path = dir.join(".git").join("config");
    let text = fs::read_to_string(config_path).ok()?;
    let mut in_origin = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_origin = trimmed.eq_ignore_ascii_case("[remote \"origin\"]");
            continue;
        }
        if in_origin {
            if let Some(rest) = trimmed.strip_prefix("url") {
                if let Some((_, val)) = rest.split_once('=') {
                    let url = val.trim();
                    if !url.is_empty() {
                        return Some(url.to_string());
                    }
                }
            }
        }
    }
    None
}

fn resolve_source_info(
    dir: Option<&Path>,
    builtin: bool,
    legacy: &HashMap<PathBuf, LegacySource>,
) -> SkillSourceInfo {
    if builtin {
        return SkillSourceInfo {
            source_type: "builtin".into(),
            source_group: "内置技能".into(),
            source_ref: None,
            resolved_url: None,
            subpath: None,
            revision: None,
        };
    }

    if let Some(dir) = dir {
        if let Some(meta) = read_local_source_record(dir) {
            let (source_group, resolved_url) = extract_github_owner_repo(&meta.url)
                .map(|(g, url)| (g, Some(url)))
                .unwrap_or_else(|| ("未分类".into(), Some(meta.url.clone())));
            return SkillSourceInfo {
                source_type: "git".into(),
                source_group,
                source_ref: Some(meta.url),
                resolved_url,
                subpath: (!meta.subpath.is_empty()).then_some(meta.subpath),
                revision: (!meta.revision.is_empty()).then_some(meta.revision),
            };
        }

        if let Some(origin_url) = read_git_origin_url(dir) {
            let (source_group, resolved_url) = extract_github_owner_repo(&origin_url)
                .map(|(g, url)| (g, Some(url)))
                .unwrap_or_else(|| ("未分类".into(), Some(origin_url.clone())));
            return SkillSourceInfo {
                source_type: "git".into(),
                source_group,
                source_ref: Some(origin_url),
                resolved_url,
                subpath: None,
                revision: None,
            };
        }

        if let Some(source) = legacy.get(dir) {
            let (source_group, resolved_url) = extract_github_owner_repo(source.url())
                .map(|(group, url)| (group, Some(url)))
                .unwrap_or_else(|| ("未分类".into(), Some(source.url().to_owned())));
            return SkillSourceInfo {
                source_type: if matches!(source.kind.as_str(), "skillssh" | "skills.sh") {
                    "skills.sh"
                } else {
                    "git"
                }
                .into(),
                source_group,
                source_ref: Some(source.reference.clone()),
                resolved_url,
                subpath: source.subpath.clone(),
                revision: source.revision.clone(),
            };
        }
        if dir.join(LOCAL_IMPORT_META).is_file() {
            return SkillSourceInfo {
                source_type: "import".into(),
                source_group: "本地导入".into(),
                source_ref: None,
                resolved_url: None,
                subpath: None,
                revision: None,
            };
        }
    }

    SkillSourceInfo {
        source_type: "local".into(),
        source_group: "未分类".into(),
        source_ref: None,
        resolved_url: None,
        subpath: None,
        revision: None,
    }
}

fn item_group_key(builtin: bool, id: &CustomizationId) -> String {
    if builtin {
        format!("builtin:{}:{}", id.root, id.name.to_ascii_lowercase())
    } else {
        format!("skill:{}", id.name.to_ascii_lowercase())
    }
}

fn dir_from_file_path(path: &str) -> Option<PathBuf> {
    if path.is_empty() {
        return None;
    }
    let parent = Path::new(path).parent()?;
    Some(fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf()))
}

#[derive(Serialize)]
pub(crate) struct SkillLibrary {
    items: Vec<SkillLibraryItem>,
    installed_providers: Vec<&'static str>,
}

pub(crate) fn build_skill_library(summary_cache_dir: Option<&Path>) -> Result<SkillLibrary, String> {
    let legacy = legacy_sources();
    let installed_providers: Vec<_> = PROVIDERS
        .iter()
        .copied()
        .filter(|provider| skill_provider_installed(provider))
        .collect();
    let mut items: BTreeMap<String, SkillLibraryItem> = BTreeMap::new();

    // 1. Scan central library hubs first so central copies act as canonical primary_id
    for entry in list("library")? {
        if entry.kind != "skill" {
            continue;
        }
        let key = item_group_key(false, &entry.id);
        if items.contains_key(&key) {
            continue;
        }
        let dir = dir_from_file_path(&entry.path);
        let description = if !entry.path.is_empty() {
            read_prefix(Path::new(&entry.path), 8192)
                .map(|text| extract_frontmatter_description(&text))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let skill_md = (!entry.path.is_empty()).then(|| Path::new(&entry.path));
        let summary = dir
            .as_deref()
            .and_then(|d| read_cached_summary(summary_cache_dir, d, skill_md));
        let source = resolve_source_info(dir.as_deref(), false, &legacy);
        let (token_estimate, frontmatter_meta, diagnostics) = analyze_skill_metadata(
            dir.as_deref(),
            skill_md,
            &entry.id.name,
            entry.exists,
            false,
            &description,
        );

        items.insert(
            key.clone(),
            SkillLibraryItem {
                key,
                name: entry.id.name.clone(),
                primary_id: entry.id,
                path: entry.path,
                exists: entry.exists,
                editable: entry.editable,
                builtin: false,
                linked: false,
                enabled: false,
                description,
                summary,
                source,
                deployments: Vec::new(),
                token_estimate,
                frontmatter_meta,
                diagnostics,
            },
        );
    }

    // 2. Scan all 5 agent providers and merge into unified skill items
    for provider in PROVIDERS {
        for entry in list(provider)? {
            if entry.kind != "skill" {
                continue;
            }
            let key = item_group_key(entry.builtin, &entry.id);
            let dir = dir_from_file_path(&entry.path);
            let deployment = SkillDeployment {
                id: entry.id.clone(),
                provider: entry.id.provider.clone(),
                root: entry.id.root.clone(),
                path: entry.path.clone(),
                enabled: entry.enabled && installed_providers.contains(provider),
                linked: entry.linked,
                sync_mode: if entry.linked {
                    "link".into()
                } else {
                    "copy".into()
                },
                editable: entry.editable,
                builtin: entry.builtin,
            };

            if let Some(existing) = items.get_mut(&key) {
                let dup = existing
                    .deployments
                    .iter()
                    .any(|d| d.provider == deployment.provider && d.root == deployment.root);
                if !dup {
                    existing.deployments.push(deployment.clone());
                }
                existing.enabled |= deployment.enabled;
                existing.linked |= deployment.linked;
                if existing.summary.is_none() {
                    let skill_md = (!entry.path.is_empty()).then(|| Path::new(&entry.path));
                    existing.summary = dir
                        .as_deref()
                        .and_then(|d| read_cached_summary(summary_cache_dir, d, skill_md));
                }
                if existing.description.is_empty() && !entry.path.is_empty() {
                    existing.description = read_prefix(Path::new(&entry.path), 8192)
                        .map(|text| extract_frontmatter_description(&text))
                        .unwrap_or_default();
                }
                if existing.source.source_type == "local"
                    && existing.source.source_group == "未分类"
                {
                    let candidate_source =
                        resolve_source_info(dir.as_deref(), entry.builtin, &legacy);
                    if candidate_source.source_type != "local"
                        || candidate_source.source_group != "未分类"
                    {
                        existing.source = candidate_source;
                    }
                }
                if !existing.editable && deployment.editable {
                    existing.editable = true;
                    if existing.primary_id.provider != "library" {
                        existing.primary_id = deployment.id.clone();
                    }
                }
                continue;
            }

            let description = if let Some(desc) = entry.builtin_description {
                desc.to_string()
            } else if !entry.path.is_empty() {
                read_prefix(Path::new(&entry.path), 8192)
                    .map(|text| extract_frontmatter_description(&text))
                    .unwrap_or_default()
            } else {
                String::new()
            };

            let skill_md = (!entry.path.is_empty()).then(|| Path::new(&entry.path));
            let summary = dir
                .as_deref()
                .and_then(|d| read_cached_summary(summary_cache_dir, d, skill_md));
            let source = resolve_source_info(dir.as_deref(), entry.builtin, &legacy);
            let (token_estimate, frontmatter_meta, diagnostics) = analyze_skill_metadata(
                dir.as_deref(),
                skill_md,
                &entry.id.name,
                entry.exists,
                entry.builtin,
                &description,
            );

            items.insert(
                key.clone(),
                SkillLibraryItem {
                    key,
                    name: entry.id.name.clone(),
                    primary_id: entry.id,
                    path: entry.path,
                    exists: entry.exists,
                    editable: entry.editable,
                    builtin: entry.builtin,
                    linked: entry.linked,
                    enabled: deployment.enabled,
                    description,
                    summary,
                    source,
                    deployments: vec![deployment],
                    token_estimate,
                    frontmatter_meta,
                    diagnostics,
                },
            );
        }
    }

    let mut result: Vec<SkillLibraryItem> = items.into_values().collect();
    result.sort_by(|a, b| {
        a.builtin
            .cmp(&b.builtin)
            .then_with(|| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            })
            .then_with(|| a.key.cmp(&b.key))
    });
    Ok(SkillLibrary {
        items: result,
        installed_providers,
    })
}

pub(crate) fn has_user_skill_name(name: &str) -> Result<bool, String> {
    for provider in PROVIDERS.iter().copied().chain(std::iter::once("library")) {
        if list(provider)?.iter().any(|entry| {
            entry.kind == "skill" && !entry.builtin && entry.id.name.eq_ignore_ascii_case(name)
        }) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn dedicated_skill_root_id(provider: &str) -> Result<&'static str, String> {
    match provider {
        "codex" => Ok("codex-skills"),
        "claude" => Ok("claude-skills"),
        "antigravity" => Ok("antigravity-skills"),
        "pi" => Ok("pi-skills"),
        "deepseek" => Ok("dsh-skills"),
        _ => Err("不支持的工具".into()),
    }
}

fn tokenscope_central_root() -> Result<PathBuf, String> {
    roots("library")?
        .into_iter()
        .find(|r| r.id == "tokenscope-skills")
        .map(|r| r.path)
        .ok_or_else(|| "无法确定 TokenScope 中央技能库目录".into())
}

fn normalized_components(path: &Path) -> Vec<String> {
    let clean = display_path(path);
    Path::new(&clean)
        .components()
        .map(|component| {
            let text = component.as_os_str().to_string_lossy();
            if cfg!(windows) {
                text.to_ascii_lowercase()
            } else {
                text.into_owned()
            }
        })
        .collect()
}

pub(super) fn path_is_within(path: &Path, base: &Path) -> bool {
    let path_parts = normalized_components(path);
    let base_parts = normalized_components(base);
    !base_parts.is_empty()
        && path_parts.len() >= base_parts.len()
        && path_parts[..base_parts.len()] == base_parts[..]
}

fn is_under_central_hub(dir: &Path) -> bool {
    let Ok(hubs) = roots("library") else {
        return false;
    };
    let dir_canon = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    hubs.into_iter().any(|h| {
        let hub_canon = fs::canonicalize(&h.path).unwrap_or(h.path);
        path_is_within(&dir_canon, &hub_canon)
    })
}

fn should_skip_skill_entry(name: &std::ffi::OsStr) -> bool {
    name == ".git" || name == ".tokenscope-ai-summary.json" || name == LOCAL_IMPORT_META
}

fn collect_skill_hashes(
    root: &Path,
    dir: &Path,
    out: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|e| format!("读取技能目录失败：{e}"))? {
        let entry = entry.map_err(|e| format!("读取技能文件失败：{e}"))?;
        let name = entry.file_name();
        if should_skip_skill_entry(&name) {
            continue;
        }
        let path = entry.path();
        if is_link(&path) {
            return Err(format!("技能目录包含符号链接，无法安全校验：{}", display_path(&path)));
        }
        let ft = entry
            .file_type()
            .map_err(|e| format!("读取文件类型失败：{e}"))?;
        if ft.is_dir() {
            collect_skill_hashes(root, &path, out)?;
        } else if ft.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|_| "计算技能相对路径失败")?
                .to_string_lossy()
                .replace('\\', "/");
            let bytes = fs::read(&path).map_err(|e| format!("读取技能文件失败：{e}"))?;
            let digest = Sha256::digest(&bytes);
            out.insert(rel, format!("{digest:x}"));
        }
    }
    Ok(())
}

fn dirs_have_same_content(a: &Path, b: &Path) -> Result<bool, String> {
    if same_canonical_dir(a, b) {
        return Ok(true);
    }
    let mut left = BTreeMap::new();
    let mut right = BTreeMap::new();
    collect_skill_hashes(a, a, &mut left)?;
    collect_skill_hashes(b, b, &mut right)?;
    Ok(left == right)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    if path_is_within(dst, src) {
        return Err("目标目录不能位于源技能目录内部".into());
    }
    fs::create_dir_all(dst).map_err(|e| format!("创建目标技能目录失败：{e}"))?;
    for entry in fs::read_dir(src).map_err(|e| format!("读取源技能目录失败：{e}"))? {
        let entry = entry.map_err(|e| format!("读取源技能文件失败：{e}"))?;
        let name = entry.file_name();
        if should_skip_skill_entry(&name) {
            continue;
        }
        let from = entry.path();
        let to = dst.join(&name);
        let ft = entry
            .file_type()
            .map_err(|e| format!("读取文件类型失败：{e}"))?;
        if ft.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if ft.is_file() {
            fs::copy(&from, &to).map_err(|e| format!("复制技能文件失败：{e}"))?;
        }
    }
    Ok(())
}

#[cfg(windows)]
fn extended_win_path(path: &Path) -> String {
    let clean = display_path(path);
    if let Some(unc) = clean.strip_prefix(r"\\") {
        format!(r"\\?\UNC\{unc}")
    } else if path.is_absolute() && !clean.starts_with(r"\\?\") {
        format!(r"\\?\{clean}")
    } else {
        clean
    }
}

#[cfg(windows)]
fn create_junction(src_dir: &Path, dst_dir: &Path) -> Result<(), String> {
    use std::{ffi::OsStr, os::windows::ffi::OsStrExt, ptr};

    const GENERIC_WRITE: u32 = 0x4000_0000;
    const OPEN_EXISTING: u32 = 3;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
    const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
    const INVALID_HANDLE_VALUE: isize = -1;

    extern "system" {
        fn CreateDirectoryW(
            lp_path_name: *const u16,
            lp_security_attributes: *mut core::ffi::c_void,
        ) -> i32;
        fn CreateFileW(
            lp_file_name: *const u16,
            dw_desired_access: u32,
            dw_share_mode: u32,
            lp_security_attributes: *mut core::ffi::c_void,
            dw_creation_disposition: u32,
            dw_flags_and_attributes: u32,
            h_template_file: isize,
        ) -> isize;
        fn DeviceIoControl(
            h_device: isize,
            dw_io_control_code: u32,
            lp_in_buffer: *const core::ffi::c_void,
            n_in_buffer_size: u32,
            lp_out_buffer: *mut core::ffi::c_void,
            n_out_buffer_size: u32,
            lp_bytes_returned: *mut u32,
            lp_overlapped: *mut core::ffi::c_void,
        ) -> i32;
        fn CloseHandle(h_object: isize) -> i32;
    }

    let target_canon =
        fs::canonicalize(src_dir).map_err(|e| format!("解析源技能目录失败：{e}"))?;
    let print_name = display_path(&target_canon);
    let substitute_name = if let Some(unc) = print_name.strip_prefix(r"\\") {
        format!(r"\??\UNC\{unc}")
    } else {
        format!(r"\??\{print_name}")
    };
    let sub_utf16: Vec<u16> = OsStr::new(&substitute_name).encode_wide().collect();
    let print_utf16: Vec<u16> = OsStr::new(&print_name).encode_wide().collect();
    let sub_bytes = sub_utf16
        .len()
        .checked_mul(2)
        .and_then(|n| u16::try_from(n).ok())
        .ok_or("源技能目录路径过长")?;
    let print_bytes = print_utf16
        .len()
        .checked_mul(2)
        .and_then(|n| u16::try_from(n).ok())
        .ok_or("源技能目录路径过长")?;
    let path_buf_len = usize::from(sub_bytes) + 2 + usize::from(print_bytes) + 2;
    let reparse_data_len =
        u16::try_from(8 + path_buf_len).map_err(|_| "源技能目录路径过长")?;
    let mut buffer = vec![0u8; 8 + usize::from(reparse_data_len)];
    buffer[0..4].copy_from_slice(&IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
    buffer[4..6].copy_from_slice(&reparse_data_len.to_le_bytes());
    buffer[10..12].copy_from_slice(&sub_bytes.to_le_bytes());
    buffer[12..14].copy_from_slice(&(sub_bytes + 2).to_le_bytes());
    buffer[14..16].copy_from_slice(&print_bytes.to_le_bytes());
    let mut cursor = 16;
    for unit in sub_utf16 {
        buffer[cursor..cursor + 2].copy_from_slice(&unit.to_le_bytes());
        cursor += 2;
    }
    cursor += 2;
    for unit in print_utf16 {
        buffer[cursor..cursor + 2].copy_from_slice(&unit.to_le_bytes());
        cursor += 2;
    }

    let dst_wide: Vec<u16> = OsStr::new(&extended_win_path(dst_dir))
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        if CreateDirectoryW(dst_wide.as_ptr(), ptr::null_mut()) == 0 {
            let err = std::io::Error::last_os_error();
            return Err(format!("创建目录联接占位目录失败：{err}"));
        }
        let handle = CreateFileW(
            dst_wide.as_ptr(),
            GENERIC_WRITE,
            0,
            ptr::null_mut(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            0,
        );
        if handle == INVALID_HANDLE_VALUE {
            let err = std::io::Error::last_os_error();
            let _ = fs::remove_dir(dst_dir);
            return Err(format!("打开目录联接句柄失败：{err}"));
        }
        let mut returned = 0u32;
        let ok = DeviceIoControl(
            handle,
            FSCTL_SET_REPARSE_POINT,
            buffer.as_ptr() as *const core::ffi::c_void,
            buffer.len() as u32,
            ptr::null_mut(),
            0,
            &mut returned,
            ptr::null_mut(),
        );
        CloseHandle(handle);
        if ok == 0 {
            let err = std::io::Error::last_os_error();
            let _ = fs::remove_dir(dst_dir);
            return Err(format!("创建目录联接失败：{err}"));
        }
    }
    Ok(())
}

fn create_link_dir(src_dir: &Path, dst_dir: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(src_dir, dst_dir).map_err(|e| format!("创建符号链接失败：{e}"))
    }
    #[cfg(windows)]
    {
        if std::os::windows::fs::symlink_dir(src_dir, dst_dir).is_ok() {
            return Ok(());
        }
        // Native NTFS junction works without admin/Developer Mode and avoids cmd.exe injection.
        create_junction(src_dir, dst_dir)
            .map_err(|e| format!("创建目录联接失败（可检查目录权限或切换为文件复制模式）：{e}"))
    }
}

fn link_or_copy_skill_dir(src_dir: &Path, dst_dir: &Path, sync_mode: &str) -> Result<(), String> {
    match sync_mode {
        "copy" => copy_dir_recursive(src_dir, dst_dir),
        "link" => create_link_dir(src_dir, dst_dir),
        _ => Err("不支持的同步方式".into()),
    }
}

fn remove_link_only(path: &Path) -> Result<(), String> {
    if !is_link(path) {
        return Err("仅允许移除符号链接或目录联接，避免误删源目录".into());
    }
    #[cfg(windows)]
    {
        fs::remove_dir(path)
            .or_else(|_| fs::remove_file(path))
            .map_err(|e| format!("移除技能链接失败：{e}"))
    }
    #[cfg(unix)]
    {
        fs::remove_file(path).map_err(|e| format!("移除技能链接失败：{e}"))
    }
}

fn ensure_active_skill_file(dir: &Path) -> Result<(), String> {
    let active = dir.join("SKILL.md");
    let disabled = dir.join("SKILL.md.disabled");
    if active.is_file() {
        return Ok(());
    }
    if disabled.is_file() {
        fs::rename(&disabled, &active).map_err(|e| format!("启用 SKILL.md 失败：{e}"))?;
        return Ok(());
    }
    Err("找不到可启用的 SKILL.md 文件".into())
}

fn disable_skill_file(dir: &Path) -> Result<(), String> {
    let active = dir.join("SKILL.md");
    let disabled = dir.join("SKILL.md.disabled");
    if disabled.is_file() && !active.is_file() {
        return Ok(());
    }
    if active.is_file() {
        fs::rename(&active, &disabled).map_err(|e| format!("停用 SKILL.md 失败：{e}"))?;
        return Ok(());
    }
    Err("找不到可停用的 SKILL.md 文件".into())
}

fn count_other_deployments_for_target(canonical_dir: &Path, exclude_path: &Path) -> usize {
    if is_under_central_hub(canonical_dir) {
        return 1;
    }
    let target_norm = display_path(canonical_dir).to_ascii_lowercase();
    let exclude_norm = display_path(exclude_path).to_ascii_lowercase();
    let mut count = 0;

    for provider in PROVIDERS {
        let Ok(provider_roots) = roots(provider) else {
            continue;
        };
        for root in provider_roots {
            if root.kind != "skill" || root.is_builtin() {
                continue;
            }
            let Ok(entries) = fs::read_dir(&root.path) else {
                continue;
            };
            for item in entries.flatten() {
                let p = item.path();
                if display_path(&p).to_ascii_lowercase() == exclude_norm {
                    continue;
                }
                if let Ok(canon) = fs::canonicalize(&p) {
                    if display_path(&canon).to_ascii_lowercase() == target_norm {
                        count += 1;
                    }
                }
            }
        }
    }
    count
}

fn same_canonical_dir(a: &Path, b: &Path) -> bool {
    let ca = fs::canonicalize(a).unwrap_or_else(|_| a.to_path_buf());
    let cb = fs::canonicalize(b).unwrap_or_else(|_| b.to_path_buf());
    display_path(&ca).eq_ignore_ascii_case(&display_path(&cb))
}

/// Returns distinct canonical directories for other deployments of the same non-builtin skill.
pub(crate) fn sibling_skill_dirs(id: &CustomizationId, primary_dir: &Path) -> Vec<PathBuf> {
    if !valid_skill_name(&id.name) {
        return Vec::new();
    }
    let norm_path = |path: &Path| {
        if cfg!(windows) {
            display_path(path).to_ascii_lowercase()
        } else {
            display_path(path)
        }
    };
    let mut seen = HashSet::new();
    seen.insert(norm_path(primary_dir));
    let mut dirs = Vec::new();
    for provider in std::iter::once("library").chain(PROVIDERS.iter().copied()) {
        let Ok(provider_roots) = roots(provider) else {
            continue;
        };
        for root in provider_roots {
            if root.kind != "skill" || root.is_builtin() {
                continue;
            }
            let skill_dir = root.path.join(&id.name);
            if !skill_dir.join("SKILL.md").is_file()
                && !skill_dir.join("SKILL.md.disabled").is_file()
            {
                continue;
            }
            let canon = fs::canonicalize(&skill_dir).unwrap_or(skill_dir);
            if seen.insert(norm_path(&canon)) {
                dirs.push(canon);
            }
        }
    }
    dirs
}

fn ensure_central_anchor(source_dir: &Path, skill_name: &str) -> Result<PathBuf, String> {
    if is_under_central_hub(source_dir) {
        return Ok(source_dir.to_path_buf());
    }
    let hub = tokenscope_central_root()?;
    fs::create_dir_all(&hub).map_err(|e| format!("创建中央技能库目录失败：{e}"))?;
    let central_dir = hub.join(skill_name);
    if !central_dir.exists() {
        copy_dir_recursive(source_dir, &central_dir)?;
        ensure_active_skill_file(&central_dir)?;
    }
    Ok(central_dir)
}

fn sibling_providers_sharing_dir(target_provider: &str, dir: &Path) -> Result<Vec<String>, String> {
    let Some(entry_parent) = dir.parent() else {
        return Ok(Vec::new());
    };
    let target_parent = fs::canonicalize(entry_parent)
        .unwrap_or_else(|_| entry_parent.to_path_buf());
    let mut shared = Vec::new();
    for sibling in ["codex", "pi", "deepseek"] {
        if sibling == target_provider || !skill_provider_installed(sibling) {
            continue;
        }
        let sib_roots = roots(sibling)?;
        let shares = sib_roots.into_iter().any(|r| {
            if r.kind != "skill" || r.is_builtin() {
                return false;
            }
            let Ok(parent) = fs::canonicalize(&r.path) else {
                return false;
            };
            same_canonical_dir(&parent, &target_parent)
        });
        if shares {
            shared.push(sibling.to_string());
        }
    }
    Ok(shared)
}

fn ensure_sibling_deployments(
    target_provider: &str,
    entry_dir: &Path,
    canonical_src: &Path,
    skill_name: &str,
    sync_mode: &str,
) -> Result<(), String> {
    for sibling in sibling_providers_sharing_dir(target_provider, entry_dir)? {
        let sib_root_id = dedicated_skill_root_id(&sibling)?;
        let sib_root = roots(&sibling)?
            .into_iter()
            .find(|r| r.id == sib_root_id)
            .ok_or_else(|| format!("找不到 {sibling} 的技能目录"))?;
        let sib_dest = sib_root.path.join(skill_name);
        if fs::symlink_metadata(&sib_dest).is_err() {
            fs::create_dir_all(&sib_root.path)
                .map_err(|e| format!("创建 {sibling} 技能目录失败：{e}"))?;
            link_or_copy_skill_dir(canonical_src, &sib_dest, sync_mode)?;
        }
    }
    Ok(())
}

fn replace_copy_with_link(copy_dir: &Path, canonical_src: &Path) -> Result<(), String> {
    if same_canonical_dir(copy_dir, canonical_src) {
        return Ok(());
    }
    if is_link(copy_dir) {
        remove_link_only(copy_dir)?;
        return create_link_dir(canonical_src, copy_dir);
    }
    if !dirs_have_same_content(copy_dir, canonical_src)? {
        return Err("目标本地副本与中央技能库内容不一致，已中止切换为链接以免覆盖本地修改".into());
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "无法读取系统时间")?
        .as_nanos();
    let seq = BACKUP_SEQ.fetch_add(1, Ordering::Relaxed);
    let backup = copy_dir.with_file_name(format!(
        ".tokenscope-backup-{}-{}-{nanos}-{seq}",
        copy_dir.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id(),
    ));
    if fs::symlink_metadata(&backup).is_ok() {
        return Err("临时备份目录已存在，请稍后重试".into());
    }
    fs::rename(copy_dir, &backup).map_err(|e| format!("备份原目录失败：{e}"))?;
    if let Err(err) = create_link_dir(canonical_src, copy_dir) {
        if let Err(restore_err) = fs::rename(&backup, copy_dir) {
            return Err(format!(
                "{err}；恢复原目录也失败：{restore_err}（备份位于 {}）",
                display_path(&backup)
            ));
        }
        return Err(err);
    }
    if let Err(err) = fs::remove_dir_all(&backup) {
        return Err(format!(
            "已切换为链接，但清理临时备份失败（{}）：{err}",
            display_path(&backup)
        ));
    }
    Ok(())
}

fn validate_sync_mode(sync_mode: &str) -> Result<(), String> {
    if matches!(sync_mode, "link" | "copy") {
        Ok(())
    } else {
        Err("不支持的同步方式".into())
    }
}

pub(crate) fn set_provider_enabled(
    source_id: &CustomizationId,
    target_provider: &str,
    enabled: bool,
    sync_mode: &str,
) -> Result<bool, String> {
    validate_sync_mode(sync_mode)?;
    if !valid_skill_name(&source_id.name) {
        return Err("无效的 skill 名称".into());
    }
    let (source_root, source_file_path) = resolve(source_id)?;
    source_root.require_writable()?;
    if source_root.kind != "skill" {
        return Err("仅支持对 skill 切换启用状态".into());
    }
    let source_dir = source_file_path
        .parent()
        .ok_or("无效的 skill 目录")?
        .to_path_buf();
    let target_root_id = dedicated_skill_root_id(target_provider)?;
    require_skill_provider_installed(target_provider)?;
    let target_roots = roots(target_provider)?;
    let dedicated_root = target_roots
        .iter()
        .find(|r| r.id == target_root_id)
        .ok_or("找不到目标工具的技能目录")?;
    dedicated_root.require_writable()?;

    let existing_in_provider: Vec<(String, PathBuf)> = target_roots
        .iter()
        .filter(|r| r.kind == "skill" && !r.is_builtin())
        .filter_map(|r| {
            let dir = r.path.join(&source_id.name);
            if fs::symlink_metadata(&dir).is_ok() {
                Some((r.id.to_string(), dir))
            } else {
                None
            }
        })
        .collect();

    if enabled {
        // Make sure source is active before linking or copying
        ensure_active_skill_file(&source_dir)?;

        // Clean up any broken links in target provider
        let mut live_entries = Vec::new();
        for (root_id, dir) in existing_in_provider {
            if is_link(&dir) && !dir.exists() {
                remove_link_only(&dir)?;
                continue;
            }
            if dir.join("SKILL.md").is_file() || dir.join("SKILL.md.disabled").is_file() {
                live_entries.push((root_id, dir));
            }
        }

        if !live_entries.is_empty() {
            for (_, dir) in live_entries {
                if sync_mode == "copy" && is_link(&dir) {
                    remove_link_only(&dir)?;
                    copy_dir_recursive(&source_dir, &dir)?;
                } else if sync_mode == "link"
                    && !is_link(&dir)
                    && !same_canonical_dir(&dir, &source_dir)
                {
                    let anchor = ensure_central_anchor(&source_dir, &source_id.name)?;
                    replace_copy_with_link(&dir, &anchor)?;
                }
                ensure_active_skill_file(&dir)?;
            }
            return Ok(true);
        }

        fs::create_dir_all(&dedicated_root.path)
            .map_err(|e| format!("创建目标工具技能目录失败：{e}"))?;
        let dest_dir = dedicated_root.path.join(&source_id.name);
        if is_link(&dest_dir) && !dest_dir.exists() {
            remove_link_only(&dest_dir)?;
        }
        if fs::symlink_metadata(&dest_dir).is_ok() {
            ensure_active_skill_file(&dest_dir)?;
            return Ok(true);
        }
        let effective_src = if sync_mode == "link" {
            ensure_central_anchor(&source_dir, &source_id.name)?
        } else {
            source_dir
        };
        link_or_copy_skill_dir(&effective_src, &dest_dir, sync_mode)?;
        Ok(true)
    } else {
        if existing_in_provider.is_empty() {
            return Ok(false);
        }
        for (_, dir) in existing_in_provider {
            if is_link(&dir) && !dir.exists() {
                remove_link_only(&dir)?;
                continue;
            }
            if is_link(&dir) {
                let canon = fs::canonicalize(&dir)
                    .map_err(|e| format!("解析技能链接目标失败：{e}"))?;
                ensure_sibling_deployments(
                    target_provider,
                    &dir,
                    &canon,
                    &source_id.name,
                    sync_mode,
                )?;
                let others = count_other_deployments_for_target(&canon, &dir);
                if others > 0 {
                    remove_link_only(&dir)?;
                } else {
                    // Anchor into central hub first so disabling never loses the skill.
                    ensure_central_anchor(&canon, &source_id.name)?;
                    if count_other_deployments_for_target(&canon, &dir) > 0 {
                        remove_link_only(&dir)?;
                    } else {
                        disable_skill_file(&dir)?;
                    }
                }
            } else {
                let shares = !sibling_providers_sharing_dir(target_provider, &dir)?.is_empty();
                if shares {
                    let anchor = ensure_central_anchor(&dir, &source_id.name)?;
                    ensure_sibling_deployments(
                        target_provider,
                        &dir,
                        &anchor,
                        &source_id.name,
                        sync_mode,
                    )?;
                }
                disable_skill_file(&dir)?;
            }
        }
        Ok(false)
    }
}

fn set_all_providers_enabled(
    source_id: &CustomizationId,
    enabled: bool,
    sync_mode: &str,
    target_providers: Vec<String>,
    provider_sync_modes: &HashMap<String, String>,
) -> Result<bool, String> {
    validate_sync_mode(sync_mode)?;
    let mut providers_to_touch: Vec<String> = if target_providers.is_empty() {
        PROVIDERS.iter().map(|s| (*s).to_string()).collect()
    } else {
        target_providers
    };
    providers_to_touch.retain(|provider| skill_provider_installed(provider));
    if providers_to_touch.is_empty() {
        return Err("没有已安装的目标 Agent，请先安装并刷新技能库。".into());
    }

    // Resolve and anchor before mutating so removing the first provider's link
    // never invalidates source_id for subsequent providers.
    let (source_root, source_file_path) = resolve(source_id)?;
    source_root.require_writable()?;
    let source_dir = source_file_path
        .parent()
        .ok_or("无效的 skill 目录")?
        .to_path_buf();
    let stable_source_id = if enabled {
        ensure_active_skill_file(&source_dir)?;
        if is_under_central_hub(&source_dir) || source_id.provider == "library" {
            source_id.clone()
        } else {
            let _ = ensure_central_anchor(&source_dir, &source_id.name)?;
            CustomizationId {
                provider: "library".into(),
                root: "tokenscope-skills".into(),
                name: source_id.name.clone(),
            }
        }
    } else {
        let _ = ensure_central_anchor(&source_dir, &source_id.name)?;
        CustomizationId {
            provider: "library".into(),
            root: "tokenscope-skills".into(),
            name: source_id.name.clone(),
        }
    };

    let mode_for = |provider: &str| -> Result<&str, String> {
        let mode = provider_sync_modes
            .get(provider)
            .map(String::as_str)
            .unwrap_or(sync_mode);
        validate_sync_mode(mode)?;
        Ok(mode)
    };

    let mut applied = Vec::new();
    if enabled {
        let mut any_existing = false;
        for provider in &providers_to_touch {
            let p_roots = roots(provider)?;
            let has_entry = p_roots.iter().any(|r| {
                r.kind == "skill"
                    && !r.is_builtin()
                    && (r.path.join(&stable_source_id.name).join("SKILL.md").is_file()
                        || r.path
                            .join(&stable_source_id.name)
                            .join("SKILL.md.disabled")
                            .is_file())
            });
            if has_entry {
                any_existing = true;
                let mode = mode_for(provider)?;
                set_provider_enabled(&stable_source_id, provider, true, mode).map_err(|e| {
                    if applied.is_empty() {
                        format!("启用 {provider} 失败：{e}")
                    } else {
                        format!(
                            "启用 {provider} 失败：{e}（已生效：{}）",
                            applied.join("、")
                        )
                    }
                })?;
                applied.push(provider.as_str());
            }
        }
        if !any_existing {
            for provider in &providers_to_touch {
                let mode = mode_for(provider)?;
                set_provider_enabled(&stable_source_id, provider, true, mode).map_err(|e| {
                    if applied.is_empty() {
                        format!("启用 {provider} 失败：{e}")
                    } else {
                        format!(
                            "启用 {provider} 失败：{e}（已生效：{}）",
                            applied.join("、")
                        )
                    }
                })?;
                applied.push(provider.as_str());
            }
        }
        Ok(true)
    } else {
        for provider in &providers_to_touch {
            let mode = mode_for(provider)?;
            set_provider_enabled(&stable_source_id, provider, false, mode).map_err(|e| {
                if applied.is_empty() {
                    format!("停用 {provider} 失败：{e}")
                } else {
                    format!(
                        "停用 {provider} 失败：{e}（已生效：{}）",
                        applied.join("、")
                    )
                }
            })?;
            applied.push(provider.as_str());
        }
        Ok(false)
    }
}

fn convert_provider_sync_mode(
    target_provider: &str,
    sync_mode: &str,
    managed_keys: &[String],
) -> Result<usize, String> {
    validate_sync_mode(sync_mode)?;
    require_skill_provider_installed(target_provider)?;
    let managed_keys: HashSet<_> = managed_keys.iter().map(String::as_str).collect();
    if managed_keys.is_empty() {
        return Ok(0);
    }
    let target_roots = roots(target_provider)?;
    let mut converted = 0;

    for root in target_roots {
        if root.kind != "skill" || root.is_builtin() {
            continue;
        }
        let entries = match fs::read_dir(&root.path) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("读取技能目录失败：{e}")),
        };
        for item in entries {
            let item = item.map_err(|e| format!("读取技能目录失败：{e}"))?;
            let Some(name) = item.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !valid_skill_name(&name)
                || !managed_keys.contains(format!("skill:{}", name.to_ascii_lowercase()).as_str())
            {
                continue;
            }
            let dir = item.path();
            if !dir.join("SKILL.md").is_file() {
                continue;
            }
            let canon = fs::canonicalize(&dir)
                .map_err(|e| format!("解析技能目录失败：{e}"))?;
            let anchor = ensure_central_anchor(&canon, &name)?;
            if sync_mode == "copy" && is_link(&dir) {
                remove_link_only(&dir)?;
                copy_dir_recursive(&anchor, &dir)?;
                converted += 1;
            } else if sync_mode == "link" && !is_link(&dir) {
                replace_copy_with_link(&dir, &anchor)?;
                converted += 1;
            }
        }
    }
    Ok(converted)
}

#[tauri::command]
pub(crate) async fn list_skill_library(app: tauri::AppHandle) -> Result<SkillLibrary, String> {
    let cache_dir = summary_cache_dir(&app).ok();
    tauri::async_runtime::spawn_blocking(move || build_skill_library(cache_dir.as_deref()))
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
        let _guard = SKILL_MUTATION_LOCK
            .lock()
            .map_err(|_| "技能库操作锁暂不可用")?;
        set_provider_enabled(&source_id, &target_provider, enabled, &mode)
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
        let _guard = SKILL_MUTATION_LOCK
            .lock()
            .map_err(|_| "技能库操作锁暂不可用")?;
        set_all_providers_enabled(&source_id, enabled, &mode, providers, &mode_map)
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
        let _guard = SKILL_MUTATION_LOCK
            .lock()
            .map_err(|_| "技能库操作锁暂不可用")?;
        convert_provider_sync_mode(&target_provider, &sync_mode, &managed_keys)
    })
    .await
    .map_err(|_| "切换应用同步方式任务失败")?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_single_and_multiline_frontmatter_description() {
        let single =
            "---\nname: tdd\ndescription: \"Test-driven development workflow.\"\n---\n# TDD";
        assert_eq!(
            extract_frontmatter_description(single),
            "Test-driven development workflow."
        );

        let multi = "---\nname: demo\ndescription: >\n  First line of description\n  second line here.\nauthor: test\n---\nBody";
        assert_eq!(
            extract_frontmatter_description(multi),
            "First line of description second line here."
        );

        assert_eq!(extract_frontmatter_description("# No frontmatter"), "");
        assert_eq!(
            extract_frontmatter_description("\u{feff}---\nname: bom\ndescription: With BOM\n---\nBody"),
            "With BOM"
        );
        assert_eq!(
            extract_frontmatter_description("---\nmeta:\n  description: nested\n---\nBody"),
            ""
        );
        assert_eq!(
            extract_frontmatter_description("---\ndescription: unclosed\n# Body"),
            ""
        );
    }

    #[test]
    fn path_is_within_rejects_sibling_prefix_collision() {
        assert!(!path_is_within(
            Path::new(r"C:\Users\demo\.tokenscope\skills-other\foo"),
            Path::new(r"C:\Users\demo\.tokenscope\skills")
        ));
        assert!(path_is_within(
            Path::new(r"\\?\C:\Users\demo\.tokenscope\skills\foo"),
            Path::new(r"C:\Users\demo\.tokenscope\skills")
        ));
    }

    #[test]
    fn replace_copy_with_link_refuses_divergent_local_edits() {
        let base = std::env::temp_dir().join(format!(
            "tokenscope-lib-diff-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let central = base.join("central");
        let local = base.join("local");
        fs::create_dir_all(&central).unwrap();
        fs::create_dir_all(&local).unwrap();
        fs::write(central.join("SKILL.md"), "v1").unwrap();
        fs::write(local.join("SKILL.md"), "v2 edited").unwrap();
        assert!(replace_copy_with_link(&local, &central).is_err());
        assert_eq!(fs::read_to_string(local.join("SKILL.md")).unwrap(), "v2 edited");
        fs::remove_dir_all(&base).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn native_junction_supports_cmd_metacharacters_and_spaces() {
        let base = std::env::temp_dir().join(format!(
            "tokenscope-junc & test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let src = base.join("src dir");
        let dst = base.join("dst link");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("SKILL.md"), "junction ok").unwrap();
        create_junction(&src, &dst).unwrap();
        assert!(is_link(&dst));
        assert_eq!(fs::read_to_string(dst.join("SKILL.md")).unwrap(), "junction ok");
        remove_link_only(&dst).unwrap();
        assert!(src.join("SKILL.md").is_file());
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn normalizes_github_groups_from_various_refs() {
        assert_eq!(
            extract_github_owner_repo("mattpcock/skills/codebase-design"),
            Some((
                "mattpcock/skills".into(),
                "https://github.com/mattpcock/skills.git".into()
            ))
        );
        assert_eq!(
            extract_github_owner_repo("https://github.com/vercel-labs/agent-skills.git"),
            Some((
                "vercel-labs/agent-skills".into(),
                "https://github.com/vercel-labs/agent-skills.git".into()
            ))
        );
        assert_eq!(
            extract_github_owner_repo("git@github.com:pbakaus/impeccable.git"),
            Some((
                "pbakaus/impeccable".into(),
                "https://github.com/pbakaus/impeccable.git".into()
            ))
        );
    }
}
