//! Read-only cached skill summary types and lookup helpers shared by the
//! desktop AI assistant and `tokenscope-cli`.

use crate::agent_customizations::display_path;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

pub const SUMMARY_FILE: &str = ".tokenscope-ai-summary.json";
pub const SUMMARY_CACHE_DIR: &str = "skill-summaries";
pub const SUMMARY_PROMPT_VERSION: u32 = 2;
pub const MAX_SKILL_MD_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SkillSummary {
    pub skill_name: String,
    #[serde(default)]
    pub brief: String,
    pub overview: String,
    #[serde(default)]
    pub scenarios: String,
    pub usage_guide: String,
    pub raw_response: String,
    pub model: String,
    pub updated_at_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_version: Option<u32>,
    #[serde(default)]
    pub stale: bool,
}

pub fn read_file_bounded(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let file = fs::File::open(path).map_err(|e| format!("读取文件失败：{e}"))?;
    let mut buf = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| format!("读取文件失败：{e}"))?;
    if buf.len() as u64 > limit {
        return Err(format!("文件超过大小上限（{} 字节）", limit));
    }
    Ok(buf)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn skill_md_hash(skill_md: &Path) -> Option<String> {
    let bytes = read_file_bounded(skill_md, MAX_SKILL_MD_BYTES).ok()?;
    Some(sha256_hex(&bytes))
}

pub fn summary_cache_path(cache_dir: &Path, skill_dir: &Path) -> PathBuf {
    let canon = fs::canonicalize(skill_dir).unwrap_or_else(|_| skill_dir.to_path_buf());
    let key = display_path(&canon);
    let normalized = if cfg!(windows) {
        key.to_ascii_lowercase()
    } else {
        key
    };
    let digest = Sha256::digest(normalized.as_bytes());
    cache_dir.join(format!("{digest:x}.json"))
}

pub fn read_cached_summary(
    cache_dir: Option<&Path>,
    skill_dir: &Path,
    skill_md_path: Option<&Path>,
) -> Option<SkillSummary> {
    let mut candidates = Vec::with_capacity(2);
    if let Some(dir) = cache_dir {
        candidates.push(summary_cache_path(dir, skill_dir));
    }
    candidates.push(skill_dir.join(SUMMARY_FILE));
    let mut parsed = None;
    for path in candidates {
        if !path.is_file() {
            continue;
        }
        let Ok(data) = read_file_bounded(&path, MAX_SKILL_MD_BYTES) else {
            eprintln!(
                "TokenScope summary cache skipped (unreadable or oversized): {}",
                display_path(&path)
            );
            continue;
        };
        match serde_json::from_slice::<SkillSummary>(&data) {
            Ok(summary) => {
                parsed = Some(summary);
                break;
            }
            Err(_) => {
                eprintln!(
                    "TokenScope summary cache corrupted, ignoring: {}",
                    display_path(&path)
                );
            }
        }
    }
    let mut summary = parsed?;
    let current_hash = skill_md_path.and_then(skill_md_hash);
    summary.stale = summary.prompt_version != Some(SUMMARY_PROMPT_VERSION)
        || match (current_hash.as_deref(), summary.content_hash.as_deref()) {
            (Some(now), Some(saved)) => now != saved,
            (Some(_), None) => true,
            _ => false,
        };
    Some(summary)
}
