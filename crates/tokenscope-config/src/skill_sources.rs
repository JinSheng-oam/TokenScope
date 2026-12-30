//! GitHub-backed skill discovery and updates; no downloaded code is executed.
use crate::agent_customizations::{library::SKILL_MUTATION_LOCK, CustomizationId};
use crate::update_network::UpdateNetworkConfig;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

mod source;
mod storage;
mod updates;

pub use source::inspect;
pub use storage::LOCAL_IMPORT_META;
pub use updates::{adopt, check, check_batch, detect_source, detect_sources_batch, update};

const META: &str = ".tokenscope-source.json";
const MAX_FILES: usize = 500;
const MAX_BYTES: u64 = 20 * 1024 * 1024;

pub fn import_local(path: &str, name: &str) -> Result<(), String> {
    let _guard = SKILL_MUTATION_LOCK
        .lock()
        .map_err(|_| "技能库操作锁暂不可用")?;
    storage::import_local(path, name)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Source {
    pub url: String,
    pub branch: Option<String>,
    pub subpath: Option<String>,
    pub skill: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Candidate {
    pub path: String,
    pub name: String,
    pub preview: String,
}
#[derive(Debug, Serialize)]
pub struct Inspection {
    pub source: Source,
    pub revision: String,
    pub candidates: Vec<Candidate>,
}
#[derive(Serialize, Deserialize)]
struct Metadata {
    source: Source,
    revision: String,
    skill_path: String,
    files: BTreeMap<String, String>,
}
#[derive(Debug, Serialize)]
pub struct DetectedSkillSource {
    pub id: CustomizationId,
    pub detected_source: Option<String>,
    pub detected_via: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct UpdateInfo {
    pub kind: String,
    pub source: Option<String>,
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Serialize)]
pub struct UpdateOutcome {
    pub detail: String,
    pub updated_at_ms: Option<u64>,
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

pub struct LocalSourceRecord {
    pub url: String,
    pub revision: String,
    pub subpath: String,
}

pub fn read_local_source_record(dir: &std::path::Path) -> Option<LocalSourceRecord> {
    let meta = storage::read_meta(dir).ok().flatten()?;
    Some(LocalSourceRecord {
        url: meta.source.url,
        revision: meta.revision,
        subpath: meta.skill_path,
    })
}

pub fn install_source(
    id: &CustomizationId,
    source: Source,
    revision: &str,
    skill_path: &str,
    target_providers: Option<&[String]>,
    sync_modes: Option<&HashMap<String, String>>,
    proxy: Option<&UpdateNetworkConfig>,
) -> Result<(), String> {
    let _guard = SKILL_MUTATION_LOCK
        .lock()
        .map_err(|_| "技能库操作锁暂不可用")?;
    if let Some(providers) = target_providers.filter(|list| !list.is_empty()) {
        let empty = HashMap::new();
        storage::install_multi(
            &id.name,
            source,
            revision,
            skill_path,
            providers,
            sync_modes.unwrap_or(&empty),
            proxy,
        )
    } else {
        storage::install(id, source, revision, skill_path, proxy)
    }
}

pub fn adopt_source(
    id: &CustomizationId,
    source_input: &str,
    candidate_path: Option<&str>,
    proxy: Option<&UpdateNetworkConfig>,
) -> Result<UpdateInfo, String> {
    let _guard = SKILL_MUTATION_LOCK
        .lock()
        .map_err(|_| "技能库操作锁暂不可用")?;
    adopt(id, source_input, candidate_path, proxy)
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
