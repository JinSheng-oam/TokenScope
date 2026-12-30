//! GitHub-backed skill discovery and updates; no downloaded code is executed.
use crate::agent_customizations::{library::SKILL_MUTATION_LOCK, CustomizationId};
use crate::update_network::load_config;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tauri::AppHandle;

mod legacy;
mod source;
mod storage;
mod updates;
pub(crate) use legacy::{legacy_sources, LegacySource};
use source::inspect;
use std::collections::HashMap;
use storage::{install, install_multi};
pub(crate) use storage::LOCAL_IMPORT_META;
use updates::{adopt, check, check_batch, detect_source, detect_sources_batch, update};

const META: &str = ".tokenscope-source.json";
const MAX_FILES: usize = 500;
const MAX_BYTES: u64 = 20 * 1024 * 1024;

#[tauri::command]
pub(crate) async fn import_local_skill(path: String, name: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = SKILL_MUTATION_LOCK
            .lock()
            .map_err(|_| "技能库操作锁暂不可用")?;
        storage::import_local(&path, &name)
    })
    .await
    .map_err(|_| "本机技能导入任务失败")?
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Source {
    url: String,
    branch: Option<String>,
    subpath: Option<String>,
    skill: Option<String>,
}
#[derive(Clone, Serialize)]
pub(crate) struct Candidate {
    path: String,
    name: String,
    preview: String,
}
#[derive(Serialize)]
pub(crate) struct Inspection {
    source: Source,
    revision: String,
    candidates: Vec<Candidate>,
}
#[derive(Serialize, Deserialize)]
struct Metadata {
    source: Source,
    revision: String,
    skill_path: String,
    files: BTreeMap<String, String>,
}
#[derive(Serialize)]
pub(crate) struct DetectedSkillSource {
    id: CustomizationId,
    detected_source: Option<String>,
    detected_via: Option<String>,
    error: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct UpdateInfo {
    kind: String,
    source: Option<String>,
    status: String,
    detail: String,
}

#[derive(Serialize)]
pub(crate) struct UpdateOutcome {
    detail: String,
    updated_at_ms: Option<u64>,
}

impl UpdateOutcome {
    fn changed(detail: &str) -> Self {
        let updated_at_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .and_then(|duration| duration.as_millis().try_into().ok());
        Self {
            detail: detail.into(),
            updated_at_ms,
        }
    }

    fn current() -> Self {
        Self {
            detail: "当前已是最新版本".into(),
            updated_at_ms: None,
        }
    }
}

pub(crate) struct LocalSourceRecord {
    pub(crate) url: String,
    pub(crate) revision: String,
    pub(crate) subpath: String,
}

pub(crate) fn read_local_source_record(dir: &std::path::Path) -> Option<LocalSourceRecord> {
    let meta = storage::read_meta(dir).ok().flatten()?;
    Some(LocalSourceRecord {
        url: meta.source.url,
        revision: meta.revision,
        subpath: meta.skill_path,
    })
}

#[tauri::command]
pub(crate) async fn inspect_skill_source(
    app: AppHandle,
    input: String,
) -> Result<Inspection, String> {
    let proxy = load_config(&app);
    tauri::async_runtime::spawn_blocking(move || inspect(&input, Some(&proxy)))
        .await
        .map_err(|_| "预览任务失败")?
}
#[tauri::command]
pub(crate) async fn install_skill_source(
    app: AppHandle,
    id: CustomizationId,
    source: Source,
    revision: String,
    skill_path: String,
    target_providers: Option<Vec<String>>,
    sync_modes: Option<HashMap<String, String>>,
) -> Result<(), String> {
    let proxy = load_config(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = SKILL_MUTATION_LOCK
            .lock()
            .map_err(|_| "技能库操作锁暂不可用")?;
        if let Some(providers) = target_providers.filter(|list| !list.is_empty()) {
            install_multi(
                &id.name,
                source,
                &revision,
                &skill_path,
                &providers,
                &sync_modes.unwrap_or_default(),
                Some(&proxy),
            )
        } else {
            install(&id, source, &revision, &skill_path, Some(&proxy))
        }
    })
    .await
    .map_err(|_| "安装任务失败")?
}
#[tauri::command]
pub(crate) async fn check_skill_update(
    app: AppHandle,
    id: CustomizationId,
) -> Result<UpdateInfo, String> {
    let proxy = load_config(&app);
    tauri::async_runtime::spawn_blocking(move || check(&id, Some(&proxy)))
        .await
        .map_err(|_| "检查任务失败")?
}
#[tauri::command]
pub(crate) async fn check_skill_updates(
    app: AppHandle,
    ids: Vec<CustomizationId>,
) -> Result<Vec<Result<UpdateInfo, String>>, String> {
    let proxy = load_config(&app);
    tauri::async_runtime::spawn_blocking(move || check_batch(&ids, Some(&proxy)))
        .await
        .map_err(|_| "检查任务失败".into())
}

#[tauri::command]
pub(crate) async fn update_skill_source(
    app: AppHandle,
    id: CustomizationId,
) -> Result<UpdateOutcome, String> {
    let proxy = load_config(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = SKILL_MUTATION_LOCK
            .lock()
            .map_err(|_| "技能库操作锁暂不可用")?;
        update(&id, Some(&proxy))
    })
    .await
    .map_err(|_| "更新任务失败")?
}

#[tauri::command]
pub(crate) async fn detect_skill_source(
    app: AppHandle,
    id: CustomizationId,
) -> Result<Option<String>, String> {
    let proxy = load_config(&app);
    tauri::async_runtime::spawn_blocking(move || detect_source(&id, Some(&proxy)))
        .await
        .map_err(|_| "检测来源任务失败")?
}

#[tauri::command]
pub(crate) async fn detect_skill_sources_batch(
    app: AppHandle,
    ids: Vec<CustomizationId>,
) -> Result<Vec<DetectedSkillSource>, String> {
    let proxy = load_config(&app);
    tauri::async_runtime::spawn_blocking(move || detect_sources_batch(&ids, Some(&proxy)))
        .await
        .map_err(|_| "批量检测来源任务失败".into())
}

#[tauri::command]
pub(crate) async fn adopt_skill_source(
    app: AppHandle,
    id: CustomizationId,
    source_input: String,
    candidate_path: Option<String>,
) -> Result<UpdateInfo, String> {
    let proxy = load_config(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = SKILL_MUTATION_LOCK
            .lock()
            .map_err(|_| "技能库操作锁暂不可用")?;
        adopt(&id, &source_input, candidate_path.as_deref(), Some(&proxy))
    })
    .await
    .map_err(|_| "纳管任务失败")?
}

#[cfg(test)]
mod tests {
    use super::source::{discover, source_from, Temp};
    use super::storage::{copy_skill, snapshot};
    use std::fs;

    #[test]
    fn accepts_public_sources_and_rejects_untrusted_urls() {
        let source =
            source_from("https://skills.sh/vercel-labs/agent-skills/react-best-practices").unwrap();
        assert_eq!(
            source.url,
            "https://github.com/vercel-labs/agent-skills.git"
        );
        assert_eq!(source.skill.as_deref(), Some("react-best-practices"));
        assert_eq!(
            source_from("vercel-labs/agent-skills@react-best-practices")
                .unwrap()
                .skill,
            source.skill
        );
        let tree = source_from("https://github.com/owner/repo/tree/main/skills/demo").unwrap();
        assert_eq!(tree.branch.as_deref(), Some("main"));
        assert_eq!(tree.subpath.as_deref(), Some("skills/demo"));
        for bad in [
            "https://evil.example/owner/repo",
            "https://github.com/a/../repo",
            "https://github.com/user:pass@host/repo",
            "--upload-pack=evil/repo",
            "https://github.com/owner/repo?x=1",
        ] {
            assert!(source_from(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn discovery_and_snapshot_keep_all_skill_files_and_detect_changes() {
        let temp = Temp::new().unwrap();
        let repo = temp.0.join("repo");
        let skill = repo.join("skills/example");
        fs::create_dir_all(skill.join("references")).unwrap();
        fs::write(skill.join("SKILL.md"), "name: example").unwrap();
        fs::write(skill.join("references/guide.md"), "guide").unwrap();
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::write(repo.join(".git/config"), "not part of a skill").unwrap();
        let source = source_from("https://github.com/owner/repo").unwrap();
        let candidates = discover(&repo, &source).unwrap();
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].path, "skills/example");
        let before = snapshot(&skill).unwrap();
        assert_eq!(before.len(), 2);
        let staged = temp.0.join("staged");
        copy_skill(&skill, &staged, &before).unwrap();
        assert_eq!(snapshot(&staged).unwrap(), before);
        fs::write(staged.join("references/guide.md"), "changed").unwrap();
        assert_ne!(snapshot(&staged).unwrap(), before);
        assert!(!snapshot(&repo).unwrap().contains_key(".git/config"));
        fs::remove_file(staged.join("references/guide.md")).unwrap();
        assert_ne!(snapshot(&staged).unwrap(), before);
    }
}
