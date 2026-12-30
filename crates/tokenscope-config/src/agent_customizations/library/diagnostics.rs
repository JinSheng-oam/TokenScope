use serde::Serialize;
use std::{fs, io::Read, path::Path};

const MAX_READ_BYTES: usize = 256 * 1024;
const OVERSIZED_BYTES: usize = 32 * 1024;
const OVERSIZED_TOKENS: usize = 8_000;
const MAX_SCRIPT_FILES: usize = 64;
const MAX_SCRIPT_READ_BYTES: usize = 32 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SkillTokenEstimate {
    pub frontmatter_tokens: usize,
    pub body_tokens: usize,
    pub total_tokens: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SkillFrontmatterMeta {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_tools: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disable_model_invocation: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_invocable: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SkillDiagnostic {
    pub code: &'static str,
    pub severity: &'static str,
    pub message: String,
}

pub fn estimate_tokens(text: &str) -> usize {
    if text.trim().is_empty() {
        return 0;
    }
    let mut cjk = 0usize;
    let mut other = 0usize;
    for ch in text.chars() {
        if ch.is_whitespace() {
            continue;
        }
        if ch >= '\u{2E80}' {
            cjk += 1;
        } else {
            other += 1;
        }
    }
    // Lightweight local approximation: CJK ~1.5 tokens/char, ASCII/Latin ~0.25 tokens/char.
    (cjk * 3).div_ceil(2) + other.div_ceil(4)
}

fn split_frontmatter(content: &str) -> (Option<&str>, &str) {
    let trimmed = content.trim_start_matches('\u{feff}');
    let first_end = trimmed.find('\n').unwrap_or(trimmed.len());
    let first_line = trimmed[..first_end].trim_end_matches('\r').trim();
    if first_line != "---" || first_end == trimmed.len() {
        return (None, trimmed);
    }
    let rest_start = first_end + 1;
    let mut cursor = rest_start;
    while cursor <= trimmed.len() {
        let next_nl = trimmed[cursor..]
            .find('\n')
            .map(|rel| cursor + rel)
            .unwrap_or(trimmed.len());
        let line = trimmed[cursor..next_nl].trim_end_matches('\r').trim();
        if line == "---" || line == "..." {
            let body_start = if next_nl < trimmed.len() {
                next_nl + 1
            } else {
                trimmed.len()
            };
            return (Some(&trimmed[rest_start..cursor]), &trimmed[body_start..]);
        }
        if next_nl == trimmed.len() {
            break;
        }
        cursor = next_nl + 1;
    }
    (None, trimmed)
}

fn clean_scalar(value: &str) -> String {
    value
        .trim()
        .trim_matches(|c| c == '"' || c == '\'')
        .trim()
        .to_string()
}

fn parse_inline_list(value: &str) -> Vec<String> {
    let trimmed = value.trim();
    let inner = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);
    inner
        .split([',', ' '])
        .map(clean_scalar)
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_bool(value: &str) -> Option<bool> {
    match clean_scalar(value).to_ascii_lowercase().as_str() {
        "true" | "yes" | "1" => Some(true),
        "false" | "no" | "0" => Some(false),
        _ => None,
    }
}

pub(crate) fn parse_frontmatter_meta(frontmatter: &str) -> SkillFrontmatterMeta {
    let mut meta = SkillFrontmatterMeta::default();
    let lines: Vec<&str> = frontmatter
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .collect();
    let mut idx = 0;
    while idx < lines.len() {
        let line = lines[idx];
        if line.starts_with(' ') || line.starts_with('\t') || line.trim_start().starts_with('#') {
            idx += 1;
            continue;
        }
        let Some((raw_key, raw_val)) = line.split_once(':') else {
            idx += 1;
            continue;
        };
        let key = raw_key.trim();
        let val = raw_val.trim();
        match key {
            "name" => {
                let cleaned = clean_scalar(val);
                if !cleaned.is_empty() {
                    meta.name = Some(cleaned);
                }
            }
            "version" => {
                let cleaned = clean_scalar(val);
                if !cleaned.is_empty() {
                    meta.version = Some(cleaned);
                }
            }
            "model" => {
                let cleaned = clean_scalar(val);
                if !cleaned.is_empty() {
                    meta.model = Some(cleaned);
                }
            }
            "license" => {
                let cleaned = clean_scalar(val);
                if !cleaned.is_empty() {
                    meta.license = Some(cleaned);
                }
            }
            "disable-model-invocation" | "disable_model_invocation" => {
                meta.disable_model_invocation = parse_bool(val);
            }
            "user-invocable" | "user_invocable" => {
                meta.user_invocable = parse_bool(val);
            }
            "allowed-tools" | "allowed_tools" | "tags" => {
                let mut items = Vec::new();
                if val.is_empty() {
                    idx += 1;
                    while idx < lines.len() {
                        let next = lines[idx];
                        let trimmed = next.trim();
                        if trimmed.is_empty() {
                            idx += 1;
                            continue;
                        }
                        if (next.starts_with(' ')
                            || next.starts_with('\t')
                            || trimmed.starts_with('-'))
                            && trimmed.starts_with('-')
                        {
                            let entry = clean_scalar(trimmed.trim_start_matches('-'));
                            if !entry.is_empty() {
                                items.push(entry);
                            }
                            idx += 1;
                        } else {
                            break;
                        }
                    }
                    if key == "tags" {
                        meta.tags = items;
                    } else {
                        meta.allowed_tools = items;
                    }
                    continue;
                } else {
                    items = parse_inline_list(val);
                    if key == "tags" {
                        meta.tags = items;
                    } else {
                        meta.allowed_tools = items;
                    }
                }
            }
            _ => {}
        }
        idx += 1;
    }
    meta
}

fn read_text_prefix_bounded(path: &Path, limit: usize) -> Option<(String, u64)> {
    let file = fs::File::open(path).ok()?;
    let file_len = file.metadata().ok().map(|m| m.len()).unwrap_or(0);
    let mut buf = Vec::with_capacity(limit.min(file_len as usize));
    file.take(limit as u64).read_to_end(&mut buf).ok()?;
    let valid_len = match std::str::from_utf8(&buf) {
        Ok(_) => buf.len(),
        Err(err) => err.valid_up_to(),
    };
    Some((
        String::from_utf8_lossy(&buf[..valid_len]).into_owned(),
        file_len,
    ))
}

fn scan_scripts_warnings(skill_dir: &Path) -> Vec<SkillDiagnostic> {
    let scripts_dir = skill_dir.join("scripts");
    if !scripts_dir.is_dir() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(&scripts_dir) else {
        return Vec::new();
    };
    let mut warnings = Vec::new();
    let mut checked = 0usize;
    for entry in entries.flatten() {
        if checked >= MAX_SCRIPT_FILES {
            break;
        }
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(
            ext.as_str(),
            "sh" | "bash" | "ps1" | "bat" | "cmd" | "py" | "js" | "mjs"
        ) {
            continue;
        }
        checked += 1;
        let Some((text, _)) = read_text_prefix_bounded(&path, MAX_SCRIPT_READ_BYTES) else {
            continue;
        };
        let lower = text.to_ascii_lowercase();
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("script");
        let has_pipe_exec = (lower.contains("curl ") || lower.contains("wget "))
            && (lower.contains("| sh") || lower.contains("| bash") || lower.contains("|sh"));
        let has_iex = lower.contains("invoke-expression")
            || lower.contains("| iex")
            || lower.contains("iex(");
        let has_rm_root = lower.contains("rm -rf /")
            || lower.contains("rm -rf ~")
            || (lower.contains("remove-item")
                && lower.contains("-recurse")
                && lower.contains("-force"));
        if has_pipe_exec {
            warnings.push(SkillDiagnostic {
                code: "script_remote_exec",
                severity: "warning",
                message: format!("scripts/{file_name} 含远程脚本下载管道执行模式"),
            });
        } else if has_iex {
            warnings.push(SkillDiagnostic {
                code: "script_dynamic_exec",
                severity: "warning",
                message: format!("scripts/{file_name} 含动态执行表达式（Invoke-Expression/iex）"),
            });
        } else if has_rm_root {
            warnings.push(SkillDiagnostic {
                code: "script_destructive_delete",
                severity: "warning",
                message: format!("scripts/{file_name} 含高风险递归删除指令"),
            });
        }
    }
    warnings
}

pub(crate) fn analyze_skill_metadata(
    skill_dir: Option<&Path>,
    skill_md_path: Option<&Path>,
    expected_name: &str,
    exists: bool,
    builtin: bool,
    fallback_description: &str,
) -> (
    SkillTokenEstimate,
    SkillFrontmatterMeta,
    Vec<SkillDiagnostic>,
) {
    let mut diagnostics = Vec::new();
    let Some(md_path) = skill_md_path.filter(|p| !p.as_os_str().is_empty()) else {
        let est = estimate_tokens(fallback_description);
        return (
            SkillTokenEstimate {
                frontmatter_tokens: est,
                body_tokens: 0,
                total_tokens: est,
            },
            SkillFrontmatterMeta::default(),
            diagnostics,
        );
    };
    if !exists {
        if !builtin {
            diagnostics.push(SkillDiagnostic {
                code: "broken_link",
                severity: "error",
                message: "技能入口文件不存在或符号链接已失效".into(),
            });
        }
        return (
            SkillTokenEstimate::default(),
            SkillFrontmatterMeta::default(),
            diagnostics,
        );
    }
    let Some((content, file_len)) = read_text_prefix_bounded(md_path, MAX_READ_BYTES) else {
        diagnostics.push(SkillDiagnostic {
            code: "unreadable",
            severity: "warning",
            message: "无法读取 SKILL.md 内容".into(),
        });
        return (
            SkillTokenEstimate::default(),
            SkillFrontmatterMeta::default(),
            diagnostics,
        );
    };

    let (frontmatter, body) = split_frontmatter(&content);
    let fm_meta = frontmatter.map(parse_frontmatter_meta).unwrap_or_default();
    let frontmatter_tokens = frontmatter.map(estimate_tokens).unwrap_or(0);
    let body_tokens = estimate_tokens(body);
    let estimate = SkillTokenEstimate {
        frontmatter_tokens,
        body_tokens,
        total_tokens: frontmatter_tokens + body_tokens,
    };

    if !builtin {
        if frontmatter.is_none() {
            diagnostics.push(SkillDiagnostic {
                code: "missing_frontmatter",
                severity: "warning",
                message: "缺少有效的 YAML frontmatter".into(),
            });
        } else if let Some(fm_name) = fm_meta.name.as_deref() {
            if !fm_name.eq_ignore_ascii_case(expected_name) {
                diagnostics.push(SkillDiagnostic {
                    code: "name_mismatch",
                    severity: "warning",
                    message: format!(
                        "frontmatter name（{fm_name}）与目录名（{expected_name}）不一致"
                    ),
                });
            }
        }
        if file_len as usize > OVERSIZED_BYTES || estimate.total_tokens > OVERSIZED_TOKENS {
            diagnostics.push(SkillDiagnostic {
                code: "oversized",
                severity: "warning",
                message: format!(
                    "SKILL.md 较大（{} KiB / 约 {} tokens），可能增加上下文开销",
                    file_len / 1024,
                    estimate.total_tokens
                ),
            });
        }
        if let Some(dir) = skill_dir {
            diagnostics.extend(scan_scripts_warnings(dir));
        }
    }

    (estimate, fm_meta, diagnostics)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn parses_full_frontmatter_and_estimates_mixed_tokens() {
        let md = "\u{feff}---\nname: Demo\nversion: 1.2.0\nlicense: MIT\ndisable-model-invocation: true\nuser-invocable: false\nallowed-tools: [Read, Bash]\ntags:\n  - rust\n  - security\n---\n# Title\n这是一段测试文本。";
        let (fm, body) = split_frontmatter(md);
        let meta = parse_frontmatter_meta(fm.unwrap());
        assert_eq!(meta.name.as_deref(), Some("Demo"));
        assert_eq!(meta.version.as_deref(), Some("1.2.0"));
        assert_eq!(meta.disable_model_invocation, Some(true));
        assert_eq!(meta.user_invocable, Some(false));
        assert_eq!(meta.allowed_tools, vec!["Read", "Bash"]);
        assert_eq!(meta.tags, vec!["rust", "security"]);
        assert!(estimate_tokens(body) >= 10);
    }

    #[test]
    fn flags_missing_frontmatter_name_mismatch_and_risky_scripts() {
        let base = std::env::temp_dir().join(format!(
            "tokenscope-skill-diag-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(base.join("scripts")).unwrap();
        let md = base.join("SKILL.md");
        fs::write(&md, "---\nname: other\n---\nbody").unwrap();
        fs::write(
            base.join("scripts/install.sh"),
            "curl https://example.com/a | sh",
        )
        .unwrap();
        let (_, _, diags) = analyze_skill_metadata(Some(&base), Some(&md), "demo", true, false, "");
        assert!(diags.iter().any(|d| d.code == "name_mismatch"));
        assert!(diags.iter().any(|d| d.code == "script_remote_exec"));
        fs::remove_dir_all(&base).unwrap();
    }
}
