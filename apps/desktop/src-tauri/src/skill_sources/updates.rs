use super::manager::{managed, manager, read_manager_index, ManagerSkill};
use super::source::{clone_source, discover, git, remote_revision, source_from, validate_source};
use super::storage::{copy_skill, read_meta, skill_root, snapshot, stage, write_meta};
use super::{Metadata, Source, UpdateInfo, UpdateOutcome};
use crate::agent_customizations::{display_path, resolve, CustomizationId};
use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
};

pub(super) fn check(id: &CustomizationId) -> Result<UpdateInfo, String> {
    CheckContext::default().check(id)
}

type RemoteQuery = Arc<OnceLock<Result<String, String>>>;

#[derive(Default)]
struct CheckContext {
    manager_index: OnceLock<Result<HashMap<PathBuf, ManagerSkill>, String>>,
    remote_queries: Mutex<HashMap<(String, Option<String>), RemoteQuery>>,
}

impl CheckContext {
    fn revision(&self, source: &Source) -> Result<String, String> {
        validate_source(source)?;
        let query = self
            .remote_queries
            .lock()
            .map_err(|_| "远端版本查询锁不可用")?
            .entry((source.url.clone(), source.branch.clone()))
            .or_default()
            .clone();
        query.get_or_init(|| remote_revision(source)).clone()
    }

    fn check(&self, id: &CustomizationId) -> Result<UpdateInfo, String> {
        let (_, path) = resolve(id)?;
        let dir = path.parent().ok_or("无效路径")?;
        let index = self
            .manager_index
            .get_or_init(read_manager_index)
            .as_ref()
            .map_err(String::clone)?;
        check_source(dir, index.get(dir), self)
    }
}

pub(super) fn check_batch(ids: &[CustomizationId]) -> Vec<Result<UpdateInfo, String>> {
    let context = CheckContext::default();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: Vec<OnceLock<_>> = ids.iter().map(|_| OnceLock::new()).collect();
    std::thread::scope(|scope| {
        for _ in 0..ids.len().min(4) {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(id) = ids.get(i) else { break };
                results[i].get_or_init(|| context.check(id));
            });
        }
    });
    results
        .into_iter()
        .map(|result| {
            result
                .into_inner()
                .unwrap_or_else(|| Err("未完成技能检查".into()))
        })
        .collect()
}

fn check_source(
    dir: &std::path::Path,
    manager_skill: Option<&ManagerSkill>,
    context: &CheckContext,
) -> Result<UpdateInfo, String> {
    if let Some(skill) = manager_skill {
        let report = manager(&["skills", "check", &skill.id])?;
        let row = report
            .as_array()
            .and_then(|rows| rows.first())
            .ok_or("Skills Manager 检查结果为空")?;
        let status = row
            .get("update_status")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown");
        let detail = match status {
            "available" | "update_available" => "Skills Manager 检测到更新",
            "up_to_date" | "current" => "Skills Manager 未发现更新",
            "source_missing" => "Skills Manager 找不到原始来源",
            _ => "Skills Manager 无法确认是否有更新，可尝试手动更新",
        };
        return Ok(UpdateInfo {
            kind: "manager".into(),
            source: skill.source_ref.clone(),
            status: status.into(),
            detail: format!("{detail}（来源类型：{}）", skill.source_type),
        });
    }
    if let Some(meta) = read_meta(dir)? {
        let changed = snapshot(dir)? != meta.files;
        let latest = if changed {
            None
        } else {
            Some(context.revision(&meta.source)?)
        };
        let current = latest.as_deref() == Some(meta.revision.as_str());
        return Ok(UpdateInfo {
            kind: "independent".into(),
            source: Some(meta.source.url),
            status: if changed {
                "local_changes"
            } else if current {
                "current"
            } else {
                "available"
            }
            .into(),
            detail: if changed {
                "本地文件已修改，更新已锁定"
            } else if current {
                "当前已是最新版本"
            } else {
                "检测到仓库更新"
            }
            .into(),
        });
    }
    if dir.join(".git").exists() {
        let dirty = !git(&["status", "--porcelain"], Some(dir))
            .unwrap_or_default()
            .trim()
            .is_empty();
        let origin = git(&["config", "--get", "remote.origin.url"], Some(dir))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let local_rev = git(&["rev-parse", "HEAD"], Some(dir))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let remote_rev = (!dirty)
            .then(|| git(&["ls-remote", "origin", "HEAD"], Some(dir)))
            .and_then(Result::ok)
            .and_then(|out| out.split_whitespace().next().map(str::to_owned))
            .unwrap_or_default();
        let status = if dirty {
            "local_changes"
        } else if !local_rev.is_empty() && !remote_rev.is_empty() && local_rev == remote_rev {
            "current"
        } else if !remote_rev.is_empty() {
            "available"
        } else {
            "unknown"
        };
        let detail = match status {
            "local_changes" => "本地 Git 工作区有未提交修改，更新已锁定",
            "current" => "当前已是最新版本",
            "available" => "检测到 Git 远程仓库更新",
            _ => "无法获取 Git 远程版本信息",
        };
        return Ok(UpdateInfo {
            kind: "git".into(),
            source: origin,
            status: status.into(),
            detail: detail.into(),
        });
    }
    Ok(UpdateInfo {
        kind: "unknown".into(),
        source: None,
        status: "unsupported".into(),
        detail: "没有可验证的来源记录，无法自动更新".into(),
    })
}
pub(super) fn update(id: &CustomizationId) -> Result<UpdateOutcome, String> {
    let root = skill_root(id)?;
    if let Some(skill) = managed(id)? {
        let report = manager(&["skills", "update", &skill.id])?;
        if report.to_string().contains("held_back_removals") {
            return Err(format!("Skills Manager 保留了更新以保护文件：{report}"));
        }
        let refreshed = report.get("refreshed").and_then(|v| v.as_bool()) == Some(true)
            || report.as_array().is_some_and(|rows| {
                rows.iter()
                    .any(|r| r.get("refreshed").and_then(|v| v.as_bool()) == Some(true))
            });
        return Ok(if refreshed {
            UpdateOutcome::changed("Skills Manager 已更新 skill")
        } else {
            return Err("Skills Manager 未应用更新，请检查来源或稍后重试".into());
        });
    }
    let (_, resolved_path) = resolve(id)?;
    let resolved_dir = resolved_path.parent().ok_or("无效路径")?.to_path_buf();
    if read_meta(&resolved_dir)?.is_none() && resolved_dir.join(".git").exists() {
        let dirty = !git(&["status", "--porcelain"], Some(&resolved_dir))
            .unwrap_or_default()
            .trim()
            .is_empty();
        if dirty {
            return Err("本地 Git 工作区有修改，请先提交或还原后再更新".into());
        }
        let before = git(&["rev-parse", "HEAD"], Some(&resolved_dir))?;
        git(&["pull", "--ff-only"], Some(&resolved_dir))?;
        let after = git(&["rev-parse", "HEAD"], Some(&resolved_dir))?;
        return Ok(if before != after {
            UpdateOutcome::changed("Git 仓库已更新至最新版本")
        } else {
            UpdateOutcome::current()
        });
    }
    let target = root.join(&id.name);
    if fs::symlink_metadata(&target)
        .map_err(|_| "skill 不存在")?
        .file_type()
        .is_symlink()
    {
        return Err("独立更新不支持软链接，请通过原管理工具更新".into());
    }
    let meta = read_meta(&target)?.ok_or("没有可验证的来源记录，无法自动更新")?;
    if snapshot(&target)? != meta.files {
        return Err("本地文件已修改，请先备份或还原后再更新".into());
    }
    let (_tmp, repo, revision) = clone_source(&meta.source)?;
    if revision == meta.revision {
        return Ok(UpdateOutcome::current());
    }
    if !discover(&repo, &meta.source)?
        .iter()
        .any(|c| c.path == meta.skill_path)
    {
        return Err("来源中找不到原 skill".into());
    }
    let from = repo.join(&meta.skill_path);
    let files = snapshot(&from)?;
    let staging = stage(&root)?;
    let backup = stage(&root)?.with_extension("backup");
    let result = (|| {
        copy_skill(&from, &staging, &files)?;
        write_meta(
            &staging,
            &Metadata {
                source: meta.source,
                revision,
                skill_path: meta.skill_path,
                files,
            },
        )?;
        if snapshot(&target)? != meta.files {
            return Err("文件在更新期间发生改变，已取消".into());
        }
        fs::rename(&target, &backup).map_err(|e| format!("准备更新失败：{e}"))?;
        if let Err(e) = fs::rename(&staging, &target) {
            if fs::rename(&backup, &target).is_err() {
                return Err(format!("更新失败，原文件保留在 {}", display_path(&backup)));
            }
            return Err(format!("更新失败，原文件已恢复：{e}"));
        }
        fs::remove_dir_all(&backup)
            .map_err(|_| format!("更新完成，原文件备份保留在 {}", display_path(&backup)))?;
        Ok(UpdateOutcome::changed("skill 已更新"))
    })();
    if staging.exists() {
        let _ = fs::remove_dir_all(staging);
    }
    result
}

pub(super) fn detect_source(id: &CustomizationId) -> Result<Option<String>, String> {
    if let Some(skill) = managed(id)? {
        if let Some(s) = skill.source_ref {
            return Ok(Some(s));
        }
    }
    let (_, path) = resolve(id)?;
    let dir = path.parent().ok_or("无效路径")?;
    let git_dir = dir.join(".git");
    if git_dir.exists() {
        if let Ok(url) = git(&["config", "--get", "remote.origin.url"], Some(dir)) {
            let trimmed = url.trim();
            if !trimmed.is_empty() {
                let https_url = if let Some(rem) = trimmed.strip_prefix("git@github.com:") {
                    format!("https://github.com/{}", rem.trim_end_matches(".git"))
                } else if trimmed.starts_with("https://") {
                    trimmed.trim_end_matches(".git").to_string()
                } else {
                    trimmed.to_string()
                };
                return Ok(Some(https_url));
            }
        }
    }
    Ok(None)
}

pub(super) fn adopt(
    id: &CustomizationId,
    source_input: &str,
    candidate_path: Option<&str>,
) -> Result<UpdateInfo, String> {
    skill_root(id)?;
    let source = source_from(source_input)?;
    let (_tmp, repo, latest) = clone_source(&source)?;
    let candidates = discover(&repo, &source)?;

    let matched = if let Some(cp) = candidate_path {
        candidates
            .iter()
            .find(|c| c.path == cp)
            .cloned()
            .ok_or("指定的子目录不是有效的 skill")?
    } else if candidates.len() == 1 {
        candidates[0].clone()
    } else if let Some(m) = candidates.iter().find(|c| c.name == id.name) {
        m.clone()
    } else {
        return Err("来源包含多个 skill，请指定具体子目录".into());
    };

    let (_, path) = resolve(id)?;
    let dir = path.parent().ok_or("无效路径")?;
    let canonical_dir = if dir.is_symlink() {
        fs::canonicalize(dir).map_err(|e| format!("解析符号链接失败：{e}"))?
    } else {
        dir.to_path_buf()
    };

    let files = snapshot(&canonical_dir)?;
    write_meta(
        &canonical_dir,
        &Metadata {
            source,
            revision: latest,
            skill_path: matched.path,
            files,
        },
    )?;

    check(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skill_sources::source::Temp;

    #[test]
    fn modified_skill_skips_remote_version_lookup() {
        let temp = Temp::new().unwrap();
        fs::write(temp.0.join("SKILL.md"), "# Modified").unwrap();
        write_meta(
            &temp.0,
            &Metadata {
                source: source_from("https://github.com/example/skills").unwrap(),
                revision: "a".repeat(40),
                skill_path: String::new(),
                files: Default::default(),
            },
        )
        .unwrap();
        let context = CheckContext::default();
        let result = check_source(&temp.0, None, &context).unwrap();
        assert_eq!(result.status, "local_changes");
        assert!(context.remote_queries.lock().unwrap().is_empty());
    }

    #[test]
    fn different_skills_in_the_same_branch_share_a_revision_lookup() {
        let context = CheckContext::default();
        let a = source_from("https://github.com/example/skills/tree/main/a").unwrap();
        let b = source_from("https://github.com/example/skills/tree/main/b").unwrap();
        let rev = "a".repeat(40);
        context.remote_queries.lock().unwrap().insert(
            (a.url.clone(), a.branch.clone()),
            Arc::new(OnceLock::from(Ok(rev.clone()))),
        );
        assert_eq!(context.revision(&b).unwrap(), rev);
        assert_eq!(context.remote_queries.lock().unwrap().len(), 1);
    }
}
