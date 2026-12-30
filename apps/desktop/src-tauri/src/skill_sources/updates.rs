use super::legacy::find_legacy_by_dir_name;
use super::source::{
    clone_source_sparse, discover, remote_revision_with_client, resolve_skill_dir_in_repo,
    run_git, source_from, validate_source, GIT_CLONE_TIMEOUT, GIT_QUERY_TIMEOUT,
};
use super::storage::{copy_skill, read_meta, skill_root, snapshot, stage, write_meta};
use super::{
    legacy_sources, DetectedSkillSource, LegacySource, Metadata, Source, UpdateInfo, UpdateOutcome,
};
use crate::{
    agent_customizations::{
        display_path, is_link,
        library::{sibling_skill_dirs, SKILL_MUTATION_LOCK},
        resolve, CustomizationId,
    },
    update_network::{build_git_http_client, UpdateNetworkConfig},
};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

pub(super) fn check(
    id: &CustomizationId,
    proxy: Option<&UpdateNetworkConfig>,
) -> Result<UpdateInfo, String> {
    CheckContext {
        proxy: proxy.cloned(),
        ..Default::default()
    }
    .check(id)
}

type RemoteQuery = Arc<OnceLock<Result<String, String>>>;

#[derive(Default)]
struct CheckContext {
    remote_queries: Mutex<HashMap<(String, Option<String>), RemoteQuery>>,
    legacy: OnceLock<HashMap<PathBuf, LegacySource>>,
    http_client: OnceLock<Option<reqwest::Client>>,
    proxy: Option<UpdateNetworkConfig>,
}

fn canonical_dir(dir: &Path) -> PathBuf {
    fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf())
}

impl CheckContext {
    fn http_client(&self) -> Option<&reqwest::Client> {
        self.http_client
            .get_or_init(|| build_git_http_client(self.proxy.as_ref()).ok())
            .as_ref()
    }

    fn revision(&self, source: &Source) -> Result<String, String> {
        validate_source(source)?;
        let query = self
            .remote_queries
            .lock()
            .map_err(|_| "远端版本查询锁不可用")?
            .entry((source.url.clone(), source.branch.clone()))
            .or_default()
            .clone();
        query
            .get_or_init(|| {
                remote_revision_with_client(source, self.proxy.as_ref(), self.http_client())
            })
            .clone()
    }

    fn check(&self, id: &CustomizationId) -> Result<UpdateInfo, String> {
        let (_, path) = resolve(id)?;
        let dir = canonical_dir(path.parent().ok_or("无效路径")?);
        let siblings = sibling_skill_dirs(id, &dir);
        check_source(&dir, &siblings, self)
    }
}

pub(super) fn check_batch(
    ids: &[CustomizationId],
    proxy: Option<&UpdateNetworkConfig>,
) -> Vec<Result<UpdateInfo, String>> {
    let context = CheckContext {
        proxy: proxy.cloned(),
        ..Default::default()
    };
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: Vec<OnceLock<_>> = ids.iter().map(|_| OnceLock::new()).collect();
    std::thread::scope(|scope| {
        for _ in 0..ids.len().min(8) {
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

fn check_legacy_entry(
    legacy: &LegacySource,
    context: &CheckContext,
) -> Result<UpdateInfo, String> {
    let (status, detail) = if let Some(installed) = legacy.revision.as_deref() {
        if context
            .revision(&legacy.source)?
            .eq_ignore_ascii_case(installed)
        {
            ("current", "当前已是最新版本")
        } else {
            ("available", "检测到仓库更新")
        }
    } else {
        context.revision(&legacy.source)?;
        ("unknown", "已找到远端来源，旧技能缺少已安装的版本记录")
    };
    Ok(UpdateInfo {
        kind: "manager".into(),
        source: Some(legacy.reference.clone()),
        status: status.into(),
        detail: detail.into(),
    })
}

fn find_sibling_legacy<'a>(
    siblings: &'a [PathBuf],
    legacy_map: &'a HashMap<PathBuf, LegacySource>,
) -> Option<(&'a Path, &'a LegacySource)> {
    siblings.iter().find_map(|sib| {
        let key = canonical_dir(sib);
        legacy_map.get(&key).map(|entry| (sib.as_path(), entry))
    })
}

fn check_source(
    dir: &Path,
    siblings: &[PathBuf],
    context: &CheckContext,
) -> Result<UpdateInfo, String> {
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
        let proxy = context.proxy.as_ref();
        let dirty = !run_git(&["status", "--porcelain"], Some(dir), proxy, GIT_QUERY_TIMEOUT)
            .unwrap_or_default()
            .trim()
            .is_empty();
        let origin = run_git(
            &["config", "--get", "remote.origin.url"],
            Some(dir),
            proxy,
            GIT_QUERY_TIMEOUT,
        )
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
        let local_rev = if dirty {
            String::new()
        } else {
            run_git(&["rev-parse", "HEAD"], Some(dir), proxy, GIT_QUERY_TIMEOUT)
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        };
        let remote_rev = if dirty {
            String::new()
        } else if let Some(src) = origin
            .as_deref()
            .and_then(normalize_git_remote)
            .and_then(|url| source_from(&url).ok())
        {
            context.revision(&src).unwrap_or_default()
        } else {
            run_git(&["ls-remote", "origin", "HEAD"], Some(dir), proxy, GIT_QUERY_TIMEOUT)
                .ok()
                .and_then(|out| out.split_whitespace().next().map(str::to_owned))
                .unwrap_or_default()
        };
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
    let legacy_map = context.legacy.get_or_init(legacy_sources);
    let legacy_key = canonical_dir(dir);
    if let Some(legacy) = legacy_map.get(&legacy_key) {
        return check_legacy_entry(legacy, context);
    }
    if let Some((sibling_dir, legacy)) = find_sibling_legacy(siblings, legacy_map) {
        let same_content = match (snapshot(dir), snapshot(sibling_dir)) {
            (Ok(local_files), Ok(sibling_files)) => local_files == sibling_files,
            _ => false,
        };
        if !same_content {
            return Ok(UpdateInfo {
                kind: "manager".into(),
                source: Some(legacy.reference.clone()),
                status: "local_changes".into(),
                detail: "中央库副本与 Skills Manager 来源目录内容不一致，已锁定自动更新；可绑定来源以校准基线".into(),
            });
        }
        return check_legacy_entry(legacy, context);
    }
    Ok(UpdateInfo {
        kind: "unknown".into(),
        source: None,
        status: "unsupported".into(),
        detail: "本地或未绑定来源，暂不参与自动更新".into(),
    })
}

fn replace_dir_from_source(
    target: &Path,
    target_parent: &Path,
    from: &Path,
    files: &BTreeMap<String, String>,
    meta: Option<&Metadata>,
    expected_before: Option<&BTreeMap<String, String>>,
) -> Result<Option<PathBuf>, String> {
    let staging = stage(target_parent)?;
    let backup = stage(target_parent)?.with_extension("backup");
    let result = (|| {
        copy_skill(from, &staging, files)?;
        if let Some(meta) = meta {
            write_meta(&staging, meta)?;
        }
        if let Some(expected) = expected_before {
            if snapshot(target)? != *expected {
                return Err("文件在更新期间发生改变，已取消".into());
            }
        }
        fs::rename(target, &backup).map_err(|e| format!("准备更新失败：{e}"))?;
        if let Err(e) = fs::rename(&staging, target) {
            if fs::rename(&backup, target).is_err() {
                return Err(format!("更新失败，原文件保留在 {}", display_path(&backup)));
            }
            return Err(format!("更新失败，原文件已恢复：{e}"));
        }
        if fs::remove_dir_all(&backup).is_err() {
            return Ok(Some(backup));
        }
        Ok(None)
    })();
    if staging.exists() {
        let _ = fs::remove_dir_all(staging);
    }
    result
}
pub(super) fn update(
    id: &CustomizationId,
    proxy: Option<&UpdateNetworkConfig>,
) -> Result<UpdateOutcome, String> {
    skill_root(id)?;
    let (_, resolved_path) = resolve(id)?;
    let target = resolved_path.parent().ok_or("无效路径")?.to_path_buf();
    let target_parent = target.parent().ok_or("无效路径")?.to_path_buf();
    if read_meta(&target)?.is_none() && target.join(".git").exists() {
        let _guard = SKILL_MUTATION_LOCK
            .lock()
            .map_err(|_| "技能库操作锁暂不可用")?;
        let dirty = !run_git(&["status", "--porcelain"], Some(&target), proxy, GIT_QUERY_TIMEOUT)
            .unwrap_or_default()
            .trim()
            .is_empty();
        if dirty {
            return Err("本地 Git 工作区有修改，请先提交或还原后再更新".into());
        }
        let before = run_git(&["rev-parse", "HEAD"], Some(&target), proxy, GIT_QUERY_TIMEOUT)?;
        run_git(&["pull", "--ff-only"], Some(&target), proxy, GIT_CLONE_TIMEOUT)?;
        let after = run_git(&["rev-parse", "HEAD"], Some(&target), proxy, GIT_QUERY_TIMEOUT)?;
        return Ok(if before != after {
            UpdateOutcome::changed("Git 仓库已更新至最新版本")
        } else {
            UpdateOutcome::current()
        });
    }
    let Some(meta) = read_meta(&target)? else {
        let _guard = SKILL_MUTATION_LOCK
            .lock()
            .map_err(|_| "技能库操作锁暂不可用")?;
        let legacy_map = legacy_sources();
        let legacy_key = canonical_dir(&target);
        if let Some(legacy) = legacy_map.get(&legacy_key) {
            return legacy.update(proxy);
        }
        let siblings = sibling_skill_dirs(id, &legacy_key);
        let Some((sibling_dir, legacy)) = find_sibling_legacy(&siblings, &legacy_map) else {
            return Err("本地或未绑定来源，请先绑定远程仓库后再更新".into());
        };
        let local_files = snapshot(&target)?;
        let sibling_files = snapshot(sibling_dir)?;
        if local_files != sibling_files {
            return Err("中央库副本与 Skills Manager 来源目录内容不一致，请先备份或绑定来源后再更新".into());
        }
        let outcome = legacy.update(proxy)?;
        let refreshed_files = snapshot(sibling_dir)?;
        if refreshed_files != local_files {
            if let Some(backup) = replace_dir_from_source(
                &target,
                &target_parent,
                sibling_dir,
                &refreshed_files,
                None,
                Some(&local_files),
            )? {
                return Ok(UpdateOutcome::changed(&format!(
                    "Skills Manager 已更新并同步中央库副本（原文件备份保留在 {}）",
                    display_path(&backup)
                )));
            }
            return Ok(UpdateOutcome::changed("Skills Manager 已更新并同步中央库副本"));
        }
        return Ok(outcome);
    };
    if snapshot(&target)? != meta.files {
        return Err("本地文件已修改，请先备份或还原后再更新".into());
    }
    // Clone outside SKILL_MUTATION_LOCK so independent skill updates run concurrently.
    let subpath_hint = (!meta.skill_path.is_empty()).then_some(meta.skill_path.as_str());
    let (_tmp, repo, revision) = clone_source_sparse(&meta.source, subpath_hint, proxy)?;
    if revision == meta.revision {
        return Ok(UpdateOutcome::current());
    }
    if !discover(&repo, &meta.source)?
        .iter()
        .any(|c| c.path == meta.skill_path)
    {
        return Err("来源中找不到原 skill".into());
    }
    let from = resolve_skill_dir_in_repo(&repo, &meta.skill_path)?;
    let files = snapshot(&from)?;
    let _guard = SKILL_MUTATION_LOCK
        .lock()
        .map_err(|_| "技能库操作锁暂不可用")?;
    let current_meta = read_meta(&target)?.ok_or("来源记录在更新期间被移除，已取消")?;
    if current_meta.revision != meta.revision || current_meta.files != meta.files {
        return Err("来源记录在更新期间发生变化，已取消".into());
    }
    if snapshot(&target)? != meta.files {
        return Err("本地文件在更新期间被修改，已取消".into());
    }
    if files == meta.files {
        // Monorepo HEAD moved outside this skill; advance baseline without rewriting files.
        write_meta(
            &target,
            &Metadata {
                source: meta.source,
                revision,
                skill_path: meta.skill_path,
                files,
            },
        )?;
        return Ok(UpdateOutcome {
            detail: "远端仓库其他目录有变更，当前技能无变化，已同步版本记录".into(),
            updated_at_ms: None,
        });
    }
    let new_meta = Metadata {
        source: meta.source,
        revision,
        skill_path: meta.skill_path,
        files: files.clone(),
    };
    if let Some(backup) = replace_dir_from_source(
        &target,
        &target_parent,
        &from,
        &files,
        Some(&new_meta),
        Some(&meta.files),
    )? {
        return Ok(UpdateOutcome::changed(&format!(
            "skill 已更新（原文件备份保留在 {}）",
            display_path(&backup)
        )));
    }
    Ok(UpdateOutcome::changed("skill 已更新"))
}

fn normalize_git_remote(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized = if let Some(rem) = trimmed.strip_prefix("git@github.com:") {
        format!("https://github.com/{}", rem.trim_end_matches(".git"))
    } else if trimmed.starts_with("https://") {
        trimmed.trim_end_matches(".git").to_string()
    } else {
        return None;
    };
    source_from(&normalized).ok().map(|_| normalized)
}

fn detect_frontmatter_source(skill_md: &Path) -> Option<String> {
    let file = fs::File::open(skill_md).ok()?;
    let mut buf = Vec::with_capacity(4096);
    file.take(16 * 1024).read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let mut lines = text.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    for line in lines {
        let trimmed = line.trim();
        if trimmed == "---" || trimmed == "..." {
            break;
        }
        if line.starts_with(' ') || line.starts_with('\t') || trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        if !matches!(key.as_str(), "source" | "repository" | "repo" | "homepage" | "url") {
            continue;
        }
        let cleaned = value
            .trim()
            .trim_matches('"')
            .trim_matches('\'')
            .trim_end_matches(".git")
            .trim();
        if cleaned.is_empty() {
            continue;
        }
        if (cleaned.starts_with("https://github.com/") || cleaned.starts_with("https://skills.sh/"))
            && source_from(cleaned).is_ok()
        {
            return Some(cleaned.to_string());
        }
    }
    None
}

fn detect_git_origin(dir: &Path, proxy: Option<&UpdateNetworkConfig>) -> Option<String> {
    if !dir.join(".git").exists() {
        return None;
    }
    let url = run_git(
        &["config", "--get", "remote.origin.url"],
        Some(dir),
        proxy,
        GIT_QUERY_TIMEOUT,
    )
    .ok()?;
    normalize_git_remote(&url)
}

fn detect_source_with_legacy(
    id: &CustomizationId,
    proxy: Option<&UpdateNetworkConfig>,
    legacy: &HashMap<PathBuf, LegacySource>,
) -> Result<Option<(String, &'static str)>, String> {
    let (_, path) = resolve(id)?;
    let dir = canonical_dir(path.parent().ok_or("无效路径")?);
    if let Some(normalized) = detect_git_origin(&dir, proxy) {
        return Ok(Some((normalized, "git")));
    }
    if let Some(source) = legacy.get(&dir) {
        return Ok(Some((source.reference.clone(), "manager")));
    }
    let siblings = sibling_skill_dirs(id, &dir);
    for sib in &siblings {
        if let Some(normalized) = detect_git_origin(sib, proxy) {
            return Ok(Some((normalized, "git")));
        }
    }
    if let Some((_, source)) = find_sibling_legacy(&siblings, legacy) {
        return Ok(Some((source.reference.clone(), "manager")));
    }
    if let Some(source) = detect_frontmatter_source(&path) {
        return Ok(Some((source, "frontmatter")));
    }
    if let Some(source) = find_legacy_by_dir_name(legacy, &dir) {
        return Ok(Some((source.reference.clone(), "manager_name")));
    }
    Ok(None)
}

pub(super) fn detect_source(
    id: &CustomizationId,
    proxy: Option<&UpdateNetworkConfig>,
) -> Result<Option<String>, String> {
    let legacy = legacy_sources();
    Ok(detect_source_with_legacy(id, proxy, &legacy)?.map(|(url, _)| url))
}

pub(super) fn detect_sources_batch(
    ids: &[CustomizationId],
    proxy: Option<&UpdateNetworkConfig>,
) -> Vec<DetectedSkillSource> {
    let legacy = legacy_sources();
    ids.iter()
        .map(|id| match detect_source_with_legacy(id, proxy, &legacy) {
            Ok(Some((source, via))) => DetectedSkillSource {
                id: id.clone(),
                detected_source: Some(source),
                detected_via: Some(via.into()),
                error: None,
            },
            Ok(None) => DetectedSkillSource {
                id: id.clone(),
                detected_source: None,
                detected_via: None,
                error: None,
            },
            Err(err) => DetectedSkillSource {
                id: id.clone(),
                detected_source: None,
                detected_via: None,
                error: Some(err),
            },
        })
        .collect()
}

pub(super) fn adopt(
    id: &CustomizationId,
    source_input: &str,
    candidate_path: Option<&str>,
    proxy: Option<&UpdateNetworkConfig>,
) -> Result<UpdateInfo, String> {
    skill_root(id)?;
    let source = source_from(source_input)?;
    let (_tmp, repo, latest) =
        clone_source_sparse(&source, candidate_path.or(source.subpath.as_deref()), proxy)?;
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
    let canonical_dir = if is_link(dir) {
        fs::canonicalize(dir).map_err(|e| format!("解析符号链接失败：{e}"))?
    } else {
        dir.to_path_buf()
    };

    let remote_dir = resolve_skill_dir_in_repo(&repo, &matched.path)?;
    let remote_files = snapshot(&remote_dir)?;
    let local_files = snapshot(&canonical_dir)?;
    let baseline_matches = local_files == remote_files;
    // Record remote snapshot so divergent local files immediately surface as local_changes.
    write_meta(
        &canonical_dir,
        &Metadata {
            source: source.clone(),
            revision: latest,
            skill_path: matched.path,
            files: remote_files,
        },
    )?;

    Ok(UpdateInfo {
        kind: "independent".into(),
        source: Some(source.url),
        status: if baseline_matches {
            "current"
        } else {
            "local_changes"
        }
        .into(),
        detail: if baseline_matches {
            "已纳管，当前文件与远端一致"
        } else {
            "已纳管，但本地文件与远端基线不同，更新已锁定"
        }
        .into(),
    })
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
        let result = check_source(&temp.0, &[], &context).unwrap();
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

    #[test]
    fn a_legacy_install_uses_its_recorded_source_and_revision() {
        let temp = Temp::new().unwrap();
        let dir = fs::canonicalize(&temp.0).unwrap();
        let copy = dir.join("copied");
        fs::create_dir(&copy).unwrap();
        let copy = fs::canonicalize(copy).unwrap();
        let db = rusqlite::Connection::open(dir.join("skills-manager.db")).unwrap();
        db.execute_batch(
            "CREATE TABLE skills (
                id TEXT, source_type TEXT, source_ref TEXT, source_ref_resolved TEXT,
                source_subpath TEXT, source_branch TEXT, source_revision TEXT, central_path TEXT,
                content_hash TEXT
            );
            CREATE TABLE skill_targets (skill_id TEXT, target_path TEXT, source_hash TEXT);",
        )
        .unwrap();
        let installed = "a".repeat(40);
        db.execute(
            "INSERT INTO skills VALUES ('id', 'skillssh', 'example/skills/my-skill',
             'https://github.com/example/skills.git', 'skills\\my-skill', 'main', ?1, ?2, 'latest')",
            rusqlite::params![installed, dir.to_str()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO skill_targets VALUES ('id', ?1, 'stale')",
            [copy.to_str()],
        )
        .unwrap();
        let context = CheckContext::default();
        let legacy = super::super::legacy::read_sources(&dir).unwrap();
        let source = &legacy[&dir];
        assert_eq!(source.subpath.as_deref(), Some("skills/my-skill"));
        context.remote_queries.lock().unwrap().insert(
            (source.source.url.clone(), source.source.branch.clone()),
            Arc::new(OnceLock::from(Ok("b".repeat(40)))),
        );
        assert!(context.legacy.set(legacy).is_ok());
        let info = check_source(&dir, &[], &context).unwrap();
        assert_eq!(info.status, "available");
        assert_eq!(info.source.as_deref(), Some("example/skills/my-skill"));
        assert_eq!(check_source(&copy, &[], &context).unwrap().status, "unknown");
    }

    #[test]
    fn sibling_legacy_source_checks_matching_copy_and_locks_diverged_copy() {
        let temp = Temp::new().unwrap();
        let central = temp.0.join("manager/my-skill");
        let same_copy = temp.0.join("library/my-skill");
        let diverged_copy = temp.0.join("diverged/my-skill");
        fs::create_dir_all(&central).unwrap();
        fs::create_dir_all(&same_copy).unwrap();
        fs::create_dir_all(&diverged_copy).unwrap();
        fs::write(central.join("SKILL.md"), "# Same").unwrap();
        fs::write(same_copy.join("SKILL.md"), "# Same").unwrap();
        fs::write(diverged_copy.join("SKILL.md"), "# Edited").unwrap();
        let central = fs::canonicalize(&central).unwrap();
        let same_copy = fs::canonicalize(&same_copy).unwrap();
        let diverged_copy = fs::canonicalize(&diverged_copy).unwrap();

        let db = rusqlite::Connection::open(temp.0.join("skills-manager.db")).unwrap();
        db.execute_batch(
            "CREATE TABLE skills (
                id TEXT, source_type TEXT, source_ref TEXT, source_ref_resolved TEXT,
                source_subpath TEXT, source_branch TEXT, source_revision TEXT, central_path TEXT,
                content_hash TEXT
            );
            CREATE TABLE skill_targets (skill_id TEXT, target_path TEXT, source_hash TEXT);",
        )
        .unwrap();
        let installed = "a".repeat(40);
        db.execute(
            "INSERT INTO skills VALUES ('id', 'skillssh', 'example/skills/my-skill',
             'https://github.com/example/skills.git', 'skills/my-skill', 'main', ?1, ?2, 'h')",
            rusqlite::params![installed, central.to_str()],
        )
        .unwrap();

        let context = CheckContext::default();
        let legacy = super::super::legacy::read_sources(&temp.0).unwrap();
        let source = &legacy[&central];
        context.remote_queries.lock().unwrap().insert(
            (source.source.url.clone(), source.source.branch.clone()),
            Arc::new(OnceLock::from(Ok("b".repeat(40)))),
        );
        assert!(context.legacy.set(legacy).is_ok());

        let siblings = vec![central];
        let matched = check_source(&same_copy, &siblings, &context).unwrap();
        assert_eq!(matched.kind, "manager");
        assert_eq!(matched.status, "available");
        assert_eq!(matched.source.as_deref(), Some("example/skills/my-skill"));

        let diverged = check_source(&diverged_copy, &siblings, &context).unwrap();
        assert_eq!(diverged.kind, "manager");
        assert_eq!(diverged.status, "local_changes");
        assert_eq!(diverged.source.as_deref(), Some("example/skills/my-skill"));
    }

    #[test]
    fn frontmatter_source_detection_validates_urls_and_ignores_body() {
        let temp = Temp::new().unwrap();
        let valid = temp.0.join("valid.md");
        fs::write(
            &valid,
            "---\nname: demo\nrepository: \"https://github.com/owner/repo.git\"\n---\nbody\n",
        )
        .unwrap();
        assert_eq!(
            detect_frontmatter_source(&valid).as_deref(),
            Some("https://github.com/owner/repo")
        );

        let skillssh = temp.0.join("skillssh.md");
        fs::write(
            &skillssh,
            "---\nname: demo\nsource: https://skills.sh/owner/repo/demo\n---\n",
        )
        .unwrap();
        assert_eq!(
            detect_frontmatter_source(&skillssh).as_deref(),
            Some("https://skills.sh/owner/repo/demo")
        );

        let untrusted = temp.0.join("untrusted.md");
        fs::write(
            &untrusted,
            "---\nname: demo\nurl: https://evil.example/owner/repo\n---\nsource: https://github.com/owner/repo\n",
        )
        .unwrap();
        assert_eq!(detect_frontmatter_source(&untrusted), None);
    }
}
