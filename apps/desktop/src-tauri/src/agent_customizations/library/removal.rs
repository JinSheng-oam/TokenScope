use super::{build_skill_library, display_path, is_link, remove_link_only, roots, PROVIDERS, SKILL_MUTATION_LOCK};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const TRASH: &str = ".tokenscope-trash";

#[derive(Clone, Debug, Serialize)]
pub(crate) struct TrashedSkillEntry {
    pub(crate) slot_path: String,
    pub(crate) original_root_path: String,
    pub(crate) skill_name: String,
    pub(crate) trashed_at_ms: i64,
    pub(crate) is_link: bool,
    pub(crate) exists_conflict: bool,
}

fn plan(key: &str) -> Result<BTreeSet<PathBuf>, String> {
    let item = build_skill_library(None)?
        .items
        .into_iter()
        .find(|item| item.key == key && !item.builtin)
        .ok_or("找不到可删除的用户技能，请刷新技能库")?;
    let mut paths = BTreeSet::new();
    for id in std::iter::once(item.primary_id).chain(item.deployments.into_iter().map(|row| row.id))
    {
        let root = roots(&id.provider)?
            .into_iter()
            .find(|r| r.id == id.root && r.kind == "skill")
            .ok_or("无法确认技能目录")?;
        root.require_writable()?;
        let path = fs::canonicalize(&root.path)
            .map_err(|e| format!("无法确认技能目录：{e}"))?
            .join(id.name);
        if !path.join("SKILL.md").is_file() && !path.join("SKILL.md.disabled").is_file() {
            return Err("技能文件已变化，请刷新技能库后重试".into());
        }
        paths.insert(path);
    }
    ensure_other_skills_are_safe(&paths)?;
    Ok(paths)
}

fn ensure_other_skills_are_safe(selected: &BTreeSet<PathBuf>) -> Result<(), String> {
    // A directory link is renamed as a link. Only real directories can
    // invalidate another Agent's entry when they move.
    let directories: Vec<_> = selected.iter().filter(|path| !is_link(path)).collect();
    if directories.is_empty() {
        return Ok(());
    }
    for provider in PROVIDERS.iter().copied().chain(std::iter::once("library")) {
        for root in roots(provider)?
            .into_iter()
            .filter(|root| root.kind == "skill")
        {
            let parent = match fs::canonicalize(&root.path) {
                Ok(parent) => parent,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(format!("无法检查技能是否共用：{e}")),
            };
            if root.is_builtin() && directories.iter().any(|dir| dir.starts_with(&parent)) {
                return Err("该目录包含 Agent 内置技能，无法删除".into());
            }
            if directories.iter().any(|dir| parent.starts_with(dir)) {
                return Err("待删除目录中包含另一个技能根目录".into());
            }
            for entry in fs::read_dir(parent).map_err(|e| format!("无法检查技能是否共用：{e}"))?
            {
                let path = entry.map_err(|e| format!("无法读取技能目录：{e}"))?.path();
                if selected.contains(&path) {
                    continue;
                }
                for candidate in [
                    path.clone(),
                    path.join("SKILL.md"),
                    path.join("SKILL.md.disabled"),
                ] {
                    if is_link(&candidate)
                        && fs::canonicalize(&candidate).is_ok_and(|target| {
                            directories.iter().any(|dir| target.starts_with(dir))
                        })
                    {
                        return Err(format!(
                            "还有技能入口指向待删除目录，请先移除该入口：{}",
                            display_path(&path)
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

fn display_paths(paths: &BTreeSet<PathBuf>) -> Vec<String> {
    paths.iter().map(|path| display_path(path)).collect()
}

fn move_to_trash(paths: &BTreeSet<PathBuf>) -> Result<Vec<String>, String> {
    let transaction = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "无法读取系统时间")?
        .as_nanos();
    let mut backups = Vec::<(PathBuf, PathBuf)>::new();
    for path in paths {
        let result = (|| {
            let parent = path.parent().ok_or("无效技能目录")?;
            let name = path.file_name().ok_or("无效技能名称")?.to_string_lossy();
            let trash = parent
                .parent()
                .ok_or("无法在技能根目录旁创建回收目录")?
                .join(TRASH);
            match fs::create_dir(&trash) {
                Ok(()) => {}
                Err(e)
                    if e.kind() == std::io::ErrorKind::AlreadyExists
                        && trash.is_dir()
                        && !is_link(&trash) => {}
                Err(e) => return Err(format!("无法创建技能回收目录：{e}")),
            }
            let root_name = parent
                .file_name()
                .ok_or("无效技能根目录")?
                .to_string_lossy();
            let slot = trash.join(format!(
                "{transaction}-{}-{}-{root_name}",
                std::process::id(),
                backups.len()
            ));
            fs::create_dir(&slot).map_err(|e| format!("无法预留技能备份位置：{e}"))?;
            let backup = slot.join(name.as_ref());
            if let Err(e) = fs::rename(path, &backup) {
                let _ = fs::remove_dir(&slot);
                return Err(format!("移动技能失败：{e}"));
            }
            Ok(backup)
        })();
        match result {
            Ok(backup) => backups.push((path.clone(), backup)),
            Err(error) => {
                let mut remaining = Vec::new();
                for (original, backup) in backups.into_iter().rev() {
                    if fs::symlink_metadata(&original).is_ok()
                        || fs::rename(&backup, &original).is_err()
                    {
                        remaining.push(display_path(&backup));
                    } else if let Some(parent) = backup.parent() {
                        let _ = fs::remove_dir(parent);
                    }
                }
                if remaining.is_empty() {
                    return Err(error);
                }
                return Err(format!(
                    "{error}。部分技能未能恢复，备份位于：{}",
                    remaining.join("、")
                ));
            }
        }
    }
    Ok(backups
        .iter()
        .map(|(_, backup)| display_path(backup))
        .collect())
}

fn known_trash_roots() -> Result<BTreeMap<PathBuf, Vec<PathBuf>>, String> {
    let mut map: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
    for provider in PROVIDERS.iter().copied().chain(std::iter::once("library")) {
        for root in roots(provider)?
            .into_iter()
            .filter(|r| r.kind == "skill" && !r.is_builtin())
        {
            let Some(parent) = root.path.parent() else {
                continue;
            };
            let trash = parent.join(TRASH);
            map.entry(trash).or_default().push(root.path);
        }
    }
    Ok(map)
}

fn parse_slot_meta(slot_name: &str) -> (i64, Option<&str>) {
    let mut parts = slot_name.splitn(4, '-');
    let nanos = parts.next().and_then(|s| s.parse::<u128>().ok());
    let _pid = parts.next();
    let _idx = parts.next();
    let root_name = parts.next();
    let trashed_at_ms = nanos
        .map(|n| (n / 1_000_000) as i64)
        .unwrap_or(0);
    (trashed_at_ms, root_name)
}

fn collect_trashed_entries_from_map(
    trash_map: &BTreeMap<PathBuf, Vec<PathBuf>>,
) -> Vec<(PathBuf, PathBuf, TrashedSkillEntry)> {
    let mut entries = Vec::new();
    for (trash_dir, root_paths) in trash_map {
        if !trash_dir.is_dir() || is_link(trash_dir) {
            continue;
        }
        let Ok(slots) = fs::read_dir(trash_dir) else {
            continue;
        };
        for slot in slots.flatten() {
            let slot_path = slot.path();
            if !slot_path.is_dir() || is_link(&slot_path) {
                continue;
            }
            let slot_name = slot.file_name().to_string_lossy().into_owned();
            let (trashed_at_ms, root_name_opt) = parse_slot_meta(&slot_name);
            let target_root = root_name_opt
                .and_then(|rn| {
                    root_paths
                        .iter()
                        .find(|p| p.file_name().and_then(|n| n.to_str()) == Some(rn))
                })
                .or_else(|| root_paths.first());
            let Some(target_root) = target_root else {
                continue;
            };
            let Ok(children) = fs::read_dir(&slot_path) else {
                continue;
            };
            for child in children.flatten() {
                let item_path = child.path();
                let skill_name = child.file_name().to_string_lossy().into_owned();
                let restore_target = target_root.join(&skill_name);
                let exists_conflict = fs::symlink_metadata(&restore_target).is_ok();
                entries.push((
                    slot_path.clone(),
                    item_path.clone(),
                    TrashedSkillEntry {
                        slot_path: display_path(&slot_path),
                        original_root_path: display_path(target_root),
                        skill_name,
                        trashed_at_ms,
                        is_link: is_link(&item_path),
                        exists_conflict,
                    },
                ));
                break;
            }
        }
    }
    entries.sort_by(|a, b| b.2.trashed_at_ms.cmp(&a.2.trashed_at_ms));
    entries
}

fn restore_from_map(
    trash_map: &BTreeMap<PathBuf, Vec<PathBuf>>,
    requested_slot: &str,
) -> Result<String, String> {
    let entries = collect_trashed_entries_from_map(trash_map);
    let (slot_path, item_path, meta) = entries
        .into_iter()
        .find(|(_, _, meta)| meta.slot_path == requested_slot)
        .ok_or("找不到该回收站技能记录，请刷新后重试")?;
    let target_root = PathBuf::from(&meta.original_root_path);
    let restore_target = target_root.join(&meta.skill_name);
    if fs::symlink_metadata(&restore_target).is_ok() {
        return Err(format!(
            "原位置已存在同名技能 {}，请先处理冲突后再恢复",
            meta.skill_name
        ));
    }
    fs::create_dir_all(&target_root).map_err(|e| format!("创建目标技能目录失败：{e}"))?;
    fs::rename(&item_path, &restore_target).map_err(|e| format!("恢复技能失败：{e}"))?;
    let _ = fs::remove_dir(&slot_path);
    Ok(display_path(&restore_target))
}

fn purge_from_map(
    trash_map: &BTreeMap<PathBuf, Vec<PathBuf>>,
    requested_slot: &str,
) -> Result<(), String> {
    let entries = collect_trashed_entries_from_map(trash_map);
    let (slot_path, item_path, _) = entries
        .into_iter()
        .find(|(_, _, meta)| meta.slot_path == requested_slot)
        .ok_or("找不到该回收站技能记录，请刷新后重试")?;
    if is_link(&item_path) {
        remove_link_only(&item_path)?;
    } else if item_path.is_dir() {
        fs::remove_dir_all(&item_path).map_err(|e| format!("清理技能失败：{e}"))?;
    } else if item_path.exists() {
        fs::remove_file(&item_path).map_err(|e| format!("清理技能文件失败：{e}"))?;
    }
    fs::remove_dir_all(&slot_path).map_err(|e| format!("清理回收槽位失败：{e}"))?;
    Ok(())
}

#[tauri::command]
pub(crate) async fn preview_skill_removal(key: String) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || plan(&key).map(|paths| display_paths(&paths)))
        .await
        .map_err(|_| "无法预览技能删除范围")?
}

#[tauri::command]
pub(crate) async fn delete_library_skill(
    key: String,
    expected_paths: Vec<String>,
) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = SKILL_MUTATION_LOCK
            .lock()
            .map_err(|_| "技能删除操作暂不可用")?;
        let paths = plan(&key)?;
        if display_paths(&paths) != expected_paths {
            return Err("技能部署范围已变化，请刷新后重新确认".into());
        }
        move_to_trash(&paths)
    })
    .await
    .map_err(|_| "技能删除任务失败")?
}

#[tauri::command]
pub(crate) async fn list_trashed_skills() -> Result<Vec<TrashedSkillEntry>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let map = known_trash_roots()?;
        Ok(collect_trashed_entries_from_map(&map)
            .into_iter()
            .map(|(_, _, entry)| entry)
            .collect())
    })
    .await
    .map_err(|_| "读取回收站任务失败")?
}

#[tauri::command]
pub(crate) async fn restore_trashed_skill(slot_path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = SKILL_MUTATION_LOCK
            .lock()
            .map_err(|_| "技能库操作锁暂不可用")?;
        let map = known_trash_roots()?;
        restore_from_map(&map, &slot_path)
    })
    .await
    .map_err(|_| "恢复技能任务失败")?
}

#[tauri::command]
pub(crate) async fn purge_trashed_skill(slot_path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = SKILL_MUTATION_LOCK
            .lock()
            .map_err(|_| "技能库操作锁暂不可用")?;
        let map = known_trash_roots()?;
        purge_from_map(&map, &slot_path)
    })
    .await
    .map_err(|_| "清理回收站任务失败")?
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new(suffix: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "tokenscope-skill-removal-{}-{suffix}",
                std::process::id()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn skill(&self, name: &str, file: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join(file), "content").unwrap();
            path
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn moves_a_disabled_skill_with_its_assets() {
        let temp = TestDirectory::new("assets");
        let skill = temp.skill("skills/demo", "SKILL.md.disabled");
        fs::write(skill.join("example.txt"), "asset").unwrap();
        let backup = move_to_trash(&BTreeSet::from([skill.clone()])).unwrap();
        assert!(!skill.exists());
        let backup = Path::new(&backup[0]);
        assert!(backup.starts_with(temp.0.join(TRASH)));
        assert!(backup.join("SKILL.md.disabled").is_file());
        assert!(backup.join("example.txt").is_file());
    }

    #[test]
    fn moving_a_deployment_link_keeps_its_source() {
        let temp = TestDirectory::new("link");
        let source = temp.skill("central/demo", "SKILL.md");
        let deployed = temp.0.join("skills/demo");
        fs::create_dir(deployed.parent().unwrap()).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&source, &deployed).unwrap();
        #[cfg(windows)]
        {
            let status = std::process::Command::new("pwsh.exe")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    "New-Item -ItemType Junction -Path $env:TOKENSCOPE_TEST_LINK -Target $env:TOKENSCOPE_TEST_SOURCE -ErrorAction Stop | Out-Null",
                ])
                .env("TOKENSCOPE_TEST_LINK", &deployed)
                .env("TOKENSCOPE_TEST_SOURCE", &source)
                .status()
                .unwrap();
            assert!(status.success());
        }
        let backup = move_to_trash(&BTreeSet::from([deployed.clone()])).unwrap();
        assert!(fs::symlink_metadata(deployed).is_err());
        assert!(is_link(Path::new(&backup[0])));
        assert!(source.join("SKILL.md").is_file());
    }

    #[test]
    fn rolls_back_when_a_later_directory_cannot_be_moved() {
        let temp = TestDirectory::new("rollback");
        let first = temp.skill("agent-a/skills/demo", "SKILL.md");
        let second = temp.skill("agent-b/skills/demo", "SKILL.md");
        fs::write(temp.0.join("agent-b").join(TRASH), "blocked").unwrap();
        let backup = move_to_trash(&BTreeSet::from([first.clone(), second.clone()])).unwrap_err();
        assert!(!backup.is_empty());
        assert!(first.join("SKILL.md").is_file());
        assert!(second.join("SKILL.md").is_file());
    }

    #[test]
    fn lists_restores_rejects_conflict_and_purges_trash_safely() {
        let temp = TestDirectory::new("trash-ops");
        let root = temp.0.join("skills");
        let skill = temp.skill("skills/demo", "SKILL.md");
        move_to_trash(&BTreeSet::from([skill.clone()])).unwrap();
        let map = BTreeMap::from([(temp.0.join(TRASH), vec![root.clone()])]);
        let entries = collect_trashed_entries_from_map(&map);
        assert_eq!(entries.len(), 1);
        let slot = entries[0].2.slot_path.clone();
        assert_eq!(entries[0].2.skill_name, "demo");
        assert!(!entries[0].2.exists_conflict);
        restore_from_map(&map, &slot).unwrap();
        assert!(skill.join("SKILL.md").is_file());

        // Move again and create conflict at original path.
        move_to_trash(&BTreeSet::from([skill.clone()])).unwrap();
        let entries = collect_trashed_entries_from_map(&map);
        let slot = entries[0].2.slot_path.clone();
        fs::create_dir_all(&skill).unwrap();
        assert!(restore_from_map(&map, &slot).is_err());
        purge_from_map(&map, &slot).unwrap();
        assert!(collect_trashed_entries_from_map(&map).is_empty());
        assert!(skill.is_dir());
    }
}
