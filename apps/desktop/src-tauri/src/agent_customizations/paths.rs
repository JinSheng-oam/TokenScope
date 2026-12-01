use super::{CustomizationId, Root};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

pub(super) fn home() -> Result<PathBuf, String> {
    env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .ok_or_else(|| "无法确定用户目录".into())
}
pub(super) fn configured(var: &str, fallback: PathBuf) -> PathBuf {
    env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or(fallback)
}
pub(super) fn path_has_command(names: &[&str]) -> bool {
    env::var_os("PATH").is_some_and(|path| {
        env::split_paths(&path).any(|dir| names.iter().any(|name| dir.join(name).is_file()))
    })
}

pub(super) fn skill_provider_installed(provider: &str) -> bool {
    let Ok(h) = home() else { return false };
    let (commands, config, markers): (&[&str], _, &[&str]) = match provider {
        "codex" => (
            &["codex", "codex.exe", "codex.cmd", "codex.ps1"],
            configured("CODEX_HOME", h.join(".codex")),
            &[
                "config.toml",
                "sessions",
                "archived_sessions",
                "skills/.system",
            ],
        ),
        "claude" => (
            &["claude", "claude.exe", "claude.cmd", "claude.ps1"],
            configured("CLAUDE_CONFIG_DIR", h.join(".claude")),
            &["settings.json", "projects", "history.jsonl"],
        ),
        "antigravity" => (
            &[
                "antigravity",
                "antigravity.exe",
                "antigravity.cmd",
                "agy",
                "agy.exe",
                "agy.cmd",
            ],
            configured("TOKENSCOPE_GEMINI_HOME", h.join(".gemini")),
            &[
                "antigravity/brain",
                "antigravity/conversations",
                "antigravity/installation_id",
                "antigravity-cli/installation_id",
            ],
        ),
        "pi" => (
            &["pi", "pi.exe", "pi.cmd", "pi.ps1"],
            configured("PI_CODING_AGENT_DIR", h.join(".pi/agent")),
            &["settings.json", "models.json", "sessions"],
        ),
        "deepseek" => (
            &["dsh", "dsh.exe", "dsh.cmd", "dsh.ps1"],
            configured("DSH_HOME", h.join(".dsh")),
            &["settings.yaml", "sessions", "dsh-session-archive"],
        ),
        _ => return false,
    };
    has_installation_markers(&config, markers)
        || path_has_command(commands)
        || (provider == "antigravity"
            && (env::var_os("LOCALAPPDATA").is_some_and(|appdata| {
                Path::new(&appdata)
                    .join("Programs/Antigravity/Antigravity.exe")
                    .is_file()
            }) || Path::new("/Applications/Antigravity.app/Contents/MacOS/Antigravity")
                .is_file()))
        || (provider == "pi"
            && env::var_os("PI_CODING_AGENT_SESSION_DIR")
                .filter(|path| !path.is_empty())
                .is_some_and(|path| Path::new(&path).is_dir()))
}

fn has_installation_markers(config: &Path, markers: &[&str]) -> bool {
    // A skills directory can be shared or left behind by a skill manager.
    markers.iter().any(|marker| config.join(marker).exists())
}

fn deepseek_bundled_skills() -> Option<PathBuf> {
    // The desktop installer puts dsh.cmd in resources/runtime/cli/bin.
    let path = env::var_os("PATH")?;
    env::split_paths(&path).find_map(|dir| {
        if !dir.join("dsh.cmd").is_file() && !dir.join("dsh").is_file() {
            return None;
        }
        let runtime = dir.parent()?.parent()?;
        let resources = runtime.parent()?;
        let skills = runtime.join("office-skills");
        (resources.join("app.asar").is_file() && skills.is_dir()).then_some(skills)
    })
}

pub(crate) fn roots(provider: &str) -> Result<Vec<Root>, String> {
    let h = home()?;
    let shared = configured("DSH_AGENTS_HOME", h.join(".agents"));
    let codex = configured("CODEX_HOME", h.join(".codex"));
    let claude = configured("CLAUDE_CONFIG_DIR", h.join(".claude"));
    let gemini = configured("TOKENSCOPE_GEMINI_HOME", h.join(".gemini"));
    let pi = configured("PI_CODING_AGENT_DIR", h.join(".pi/agent"));
    let dsh = configured("DSH_HOME", h.join(".dsh"));
    let skill = |id, path: PathBuf| Root {
        id,
        path,
        kind: "skill",
        names: &[],
    };
    let instructions = |id, path: PathBuf, names| Root {
        id,
        path,
        kind: "instruction",
        names,
    };
    Ok(match provider {
        "codex" => vec![
            skill("shared-skills", h.join(".agents/skills")),
            skill("codex-skills", codex.join("skills")),
            skill("codex-system-skills", codex.join("skills/.system")),
            instructions(
                "codex-instructions",
                codex,
                &["AGENTS.md", "AGENTS.override.md"],
            ),
        ],
        "claude" => vec![
            skill("claude-skills", claude.join("skills")),
            instructions("claude-instructions", claude, &["CLAUDE.md"]),
        ],
        "pi" => vec![
            skill("pi-skills", pi.join("skills")),
            skill("pi-shared-skills", h.join(".agents/skills")),
            instructions(
                "pi-instructions",
                pi,
                &[
                    "AGENTS.md",
                    "AGENTS.override.md",
                    "CLAUDE.md",
                    "SYSTEM.md",
                    "APPEND_SYSTEM.md",
                ],
            ),
        ],
        "antigravity" => vec![
            skill("antigravity-skills", gemini.join("config/skills")),
            skill(
                "antigravity-cli-skills",
                gemini.join("antigravity-cli/skills"),
            ),
            skill("antigravity-cli-legacy-skills", gemini.join("skills")),
            skill(
                "antigravity-app-builtin",
                gemini.join("antigravity/builtin/skills"),
            ),
            skill(
                "antigravity-cli-builtin",
                gemini.join("antigravity-cli/builtin/skills"),
            ),
            instructions(
                "gemini-instructions",
                gemini.clone(),
                &["AGENTS.md", "GEMINI.md"],
            ),
            instructions(
                "gemini-config-instructions",
                gemini.join("config"),
                &["AGENTS.md", "GEMINI.md"],
            ),
        ],
        "deepseek" => {
            let mut result = vec![
                skill("dsh-skills", dsh.join("skills")),
                skill("dsh-shared-skills", shared.join("skills")),
                instructions("dsh-instructions", dsh, &["AGENTS.md"]),
                instructions("dsh-shared-instructions", shared, &["AGENTS.md"]),
            ];
            if let Some(path) = deepseek_bundled_skills() {
                result.push(skill("dsh-office-builtin", path));
            }
            result
        }
        "library" => vec![
            skill("tokenscope-skills", h.join(".tokenscope/skills")),
            skill("skills-manager-central", h.join(".skills-manager/skills")),
        ],
        _ => return Err("不支持的工具".into()),
    })
}
pub(crate) fn valid_skill_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name != ".system"
        && name != "."
        && name != ".."
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}
pub(crate) fn valid_instruction_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return false;
    }
    if !trimmed.to_ascii_lowercase().ends_with(".md") {
        return false;
    }
    let stem = &trimmed[..trimmed.len() - 3];
    if stem.is_empty() || stem == "." || stem == ".." {
        return false;
    }
    !stem.contains('/')
        && !stem.contains('\\')
        && !stem.contains(':')
        && stem
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_' || c == '.')
}
pub(crate) fn resolve(id: &CustomizationId) -> Result<(Root, PathBuf), String> {
    let root = roots(&id.provider)?
        .into_iter()
        .find(|r| r.id == id.root)
        .ok_or("不支持的文件位置")?;
    let path = if root.kind == "skill" {
        if !valid_skill_name(&id.name) {
            return Err("无效的 skill 名称".into());
        }
        let active = root.path.join(&id.name).join("SKILL.md");
        let disabled = root.path.join(&id.name).join("SKILL.md.disabled");
        if disabled.is_file() && !active.is_file() {
            disabled
        } else {
            active
        }
    } else {
        if !root.names.contains(&id.name.as_str()) && !valid_instruction_name(&id.name) {
            return Err("不支持的指令文件".into());
        }
        root.path.join(&id.name)
    };
    // Follow an explicitly listed skill/instruction link to its actual target.
    // Replacing the link itself would silently break skill-manager deployments.
    Ok((root, canonical_target(&path)?))
}
pub(super) fn canonical_target(path: &Path) -> Result<PathBuf, String> {
    let path = if path.exists() {
        fs::canonicalize(path).map_err(|e| format!("解析文件位置失败：{e}"))?
    } else if path.parent().is_some_and(Path::exists) {
        let parent = fs::canonicalize(path.parent().ok_or("无效路径")?)
            .map_err(|e| format!("解析文件位置失败：{e}"))?;
        parent.join(path.file_name().ok_or("无效路径")?)
    } else {
        path.to_path_buf()
    };
    Ok(path)
}
pub(crate) fn is_link(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}
pub(super) fn check_target(root: &Root, path: &Path) -> Result<(), String> {
    if (root.kind == "skill" && is_link(path.parent().ok_or("无效路径")?)) || is_link(path) {
        return Err("此文件或 skill 目录是符号链接，请在原位置管理".into());
    }
    Ok(())
}
pub(crate) fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skill_folders_do_not_prove_agent_installation() {
        let config = env::temp_dir().join(format!(
            "tokenscope-agent-installation-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let skill = config.join("skills/example");
        fs::create_dir_all(&skill).unwrap();
        fs::write(skill.join("SKILL.md"), "# Example").unwrap();
        let markers = &["settings.json", "sessions"];
        assert!(!has_installation_markers(&config, markers));
        assert!(!config.join("sessions").exists());
        fs::write(config.join("settings.json"), "{}").unwrap();
        assert!(has_installation_markers(&config, markers));
        fs::remove_dir_all(config).unwrap();
    }
}
