use super::source::{
    format_command_stderr, run_command_with_timeout, source_from, valid_relative, validate_source,
};
use super::{Source, UpdateOutcome};
use crate::update_network::{apply_git_proxy, UpdateNetworkConfig};
use rusqlite::{Connection, OpenFlags};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

const LEGACY_CLI_TIMEOUT: Duration = Duration::from_secs(60);
const LEGACY_CLI_OUTPUT_LIMIT: u64 = 2 * 1024 * 1024;

#[derive(Clone)]
pub(crate) struct LegacySource {
    id: String,
    pub(crate) kind: String,
    pub(crate) reference: String,
    pub(crate) source: Source,
    pub(crate) subpath: Option<String>,
    pub(crate) revision: Option<String>,
}

fn manager_dir() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .map(|home| home.join(".skills-manager"))
}

pub(crate) fn legacy_sources() -> HashMap<PathBuf, LegacySource> {
    manager_dir()
        .and_then(|root| read_sources(&root).ok())
        .unwrap_or_default()
}

pub(super) fn read_sources(root: &Path) -> rusqlite::Result<HashMap<PathBuf, LegacySource>> {
    let db = Connection::open_with_flags(
        root.join("skills-manager.db"),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let mut stmt = db.prepare(
        "SELECT id, source_type, source_ref, source_ref_resolved, source_subpath,
                source_branch, source_revision, central_path FROM skills
         WHERE source_type IN ('git', 'github', 'skillssh', 'skills.sh')",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, Option<String>>(4)?,
            row.get::<_, Option<String>>(5)?,
            row.get::<_, Option<String>>(6)?,
            row.get::<_, String>(7)?,
        ))
    })?;
    let mut index = HashMap::new();
    for row in rows {
        let (id, kind, reference, resolved, subpath, branch, revision, central) = row?;
        let Some(reference) = reference.or_else(|| resolved.clone()) else {
            continue;
        };
        let Ok(mut source) = source_from(&reference)
            .or_else(|_| source_from(resolved.as_deref().unwrap_or_default()))
        else {
            continue;
        };
        if let Some(branch) = branch.filter(|branch| !branch.is_empty()) {
            source.branch = Some(branch);
        }
        if validate_source(&source).is_err() {
            continue;
        }
        let Ok(path) = fs::canonicalize(central) else {
            continue;
        };
        let subpath = subpath
            .map(|s| s.replace('\\', "/"))
            .filter(|s| valid_relative(s));
        let revision =
            revision.filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()));
        index.insert(
            path,
            LegacySource {
                id,
                kind,
                reference,
                source,
                subpath,
                revision,
            },
        );
    }
    // Copied deployments do not resolve to the central directory. Use the
    // recorded target path, never a match on the skill's display name.
    if let Ok(mut stmt) = db.prepare(
        "SELECT s.central_path, t.target_path,
                COALESCE(t.source_hash = s.content_hash, 0)
         FROM skill_targets t
         JOIN skills s ON s.id=t.skill_id",
    ) {
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, bool>(2)?,
            ))
        })?;
        let mut copies = HashMap::<PathBuf, Option<LegacySource>>::new();
        for row in rows {
            let (central, target, current_copy) = row?;
            let (Ok(central), Ok(target)) = (fs::canonicalize(central), fs::canonicalize(target))
            else {
                continue;
            };
            if let Some(source) = index.get(&central) {
                let mut deployed = source.clone();
                if !current_copy {
                    deployed.revision = None;
                }
                copies
                    .entry(target)
                    .and_modify(|current| {
                        if current.as_ref().is_some_and(|item| item.id != source.id) {
                            *current = None;
                        }
                    })
                    .or_insert(Some(deployed));
            }
        }
        for (path, source) in copies {
            if let Some(source) = source {
                index.entry(path).or_insert(source);
            }
        }
    }
    Ok(index)
}

impl LegacySource {
    pub(super) fn same_skill(&self, other: &Self) -> bool {
        self.id == other.id
    }

    pub(crate) fn url(&self) -> &str {
        &self.source.url
    }

    pub(super) fn update(
        &self,
        proxy: Option<&UpdateNetworkConfig>,
    ) -> Result<UpdateOutcome, String> {
        if self.id.is_empty()
            || self.id.starts_with('-')
            || self.id.chars().any(|c| {
                c.is_control() || c.is_whitespace() || matches!(c, '/' | '\\')
            })
        {
            return Err("旧技能的来源标识无效".into());
        }
        let bin = manager_dir().ok_or("找不到旧技能的管理目录")?.join("bin");
        let exe = bin.join(if cfg!(windows) {
            "skills-manager-cli.exe"
        } else {
            "skills-manager-cli"
        });
        if !exe.is_file() {
            return Err("此技能仍由 Skills Manager 管理。请在原工具中更新".into());
        }
        let mut command = Command::new(exe);
        command.args(["--json", "skills", "update", "--", &self.id]);
        if let Some(cfg) = proxy {
            apply_git_proxy(&mut command, cfg);
        }
        let (status, stdout, stderr) = run_command_with_timeout(
            command,
            LEGACY_CLI_TIMEOUT,
            LEGACY_CLI_OUTPUT_LIMIT,
            "Skills Manager 更新",
        )?;
        if !status.success() {
            let stderr_text = String::from_utf8_lossy(&stderr);
            let stdout_text = String::from_utf8_lossy(&stdout);
            let raw = if !stderr_text.trim().is_empty() {
                stderr_text.into_owned()
            } else {
                extract_cli_reason(&stdout).unwrap_or_else(|| stdout_text.into_owned())
            };
            return Err(format_command_stderr("Skills Manager 更新失败", &raw));
        }
        let report: serde_json::Value =
            serde_json::from_slice(&stdout).map_err(|_| "Skills Manager 返回格式无效")?;
        let rows = report
            .as_array()
            .map_or_else(|| std::slice::from_ref(&report), Vec::as_slice);
        if rows.iter().any(|r| r.get("held_back_removals").is_some()) {
            return Err("Skills Manager 为保护本地文件暂缓了更新".into());
        }
        if rows.iter().any(|r| r["refreshed"].as_bool() == Some(true)) {
            Ok(UpdateOutcome::changed("Skills Manager 已更新 skill"))
        } else if let Some(reason) = extract_cli_reason(&stdout) {
            Err(format!("Skills Manager 未应用更新：{reason}"))
        } else {
            Err("Skills Manager 未应用更新，请检查原工具中的状态".into())
        }
    }
}

fn extract_cli_reason(bytes: &[u8]) -> Option<String> {
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let rows = value
        .as_array()
        .map_or_else(|| std::slice::from_ref(&value), Vec::as_slice);
    for row in rows {
        for key in ["error", "message", "reason", "skipped_reason", "status"] {
            if let Some(text) = row.get(key).and_then(|v| v.as_str()).map(str::trim) {
                if !text.is_empty() {
                    return Some(text.chars().take(180).collect());
                }
            }
        }
    }
    None
}

pub(super) fn find_legacy_by_dir_name<'a>(
    legacy: &'a HashMap<PathBuf, LegacySource>,
    dir: &Path,
) -> Option<&'a LegacySource> {
    let want = dir.file_name()?.to_str()?.to_ascii_lowercase();
    let mut matched: Option<&LegacySource> = None;
    for (path, source) in legacy {
        let matches_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.to_ascii_lowercase() == want);
        if !matches_name {
            continue;
        }
        match matched {
            None => matched = Some(source),
            Some(prev) if prev.same_skill(source) => {
                if prev.revision.is_none() && source.revision.is_some() {
                    matched = Some(source);
                }
            }
            Some(_) => return None,
        }
    }
    matched
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_legacy(id: &str, url: &str, revision: Option<&str>) -> LegacySource {
        LegacySource {
            id: id.into(),
            kind: "skillssh".into(),
            reference: url.into(),
            source: source_from(url).unwrap(),
            subpath: None,
            revision: revision.map(str::to_owned),
        }
    }

    #[test]
    fn find_legacy_by_dir_name_handles_copies_and_rejects_ambiguity() {
        let mut index = HashMap::new();
        let rev = "a".repeat(40);
        index.insert(
            PathBuf::from("manager/my-skill"),
            sample_legacy("skill-1", "example/skills/my-skill", Some(&rev)),
        );
        index.insert(
            PathBuf::from("copied/my-skill"),
            sample_legacy("skill-1", "example/skills/my-skill", None),
        );
        let found = find_legacy_by_dir_name(&index, Path::new("library/My-Skill")).unwrap();
        assert_eq!(found.revision.as_deref(), Some(rev.as_str()));

        index.insert(
            PathBuf::from("manager-a/dup"),
            sample_legacy("dup-1", "example/a/dup", None),
        );
        index.insert(
            PathBuf::from("manager-b/dup"),
            sample_legacy("dup-2", "example/b/dup", None),
        );
        assert!(find_legacy_by_dir_name(&index, Path::new("library/dup")).is_none());
    }
}
