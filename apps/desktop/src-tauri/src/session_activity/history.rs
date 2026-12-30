use super::{OutputSpeed, SessionActivity};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

const FILE_VERSION: u32 = 1;
const MAX_SPEED_SNAPSHOTS: usize = 2_000;
const MAX_BACKFILL_PER_CALL: usize = 24;
const MAX_ATTEMPTED_CACHE: usize = 4_000;
const MAX_REASONABLE_TPS: u64 = 5_000;

static HISTORY: OnceLock<Mutex<SpeedHistory>> = OnceLock::new();

#[derive(Default)]
struct SpeedHistory {
    loaded_path: Option<PathBuf>,
    entries: HashMap<String, OutputSpeed>,
    attempted_missing: HashSet<String>,
}

#[derive(Serialize, Deserialize)]
struct PersistedFile {
    version: u32,
    entries: HashMap<String, PersistedSpeed>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PersistedSpeed {
    output_tokens: u64,
    generation_ms: u64,
    completed_at_ms: i64,
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    request_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ttft_ms: Option<u64>,
}

fn completed_kind(raw: &str) -> Option<&'static str> {
    match raw {
        "decode" => Some("decode"),
        "ag_decode" => Some("ag_decode"),
        "claude_decode" => Some("claude_decode"),
        "dsh_decode" => Some("dsh_decode"),
        "turn_est" => Some("turn_est"),
        "request_est" => Some("request_est"),
        _ => None,
    }
}

fn is_valid_completed_speed(speed: &OutputSpeed) -> bool {
    completed_kind(speed.kind).is_some()
        && speed.output_tokens > 0
        && speed.generation_ms > 0
        && speed.completed_at_ms > 0
        && (speed.output_tokens as u128) * 1_000
            <= (speed.generation_ms as u128) * (MAX_REASONABLE_TPS as u128)
}

impl PersistedSpeed {
    fn from_speed(speed: OutputSpeed) -> Self {
        Self {
            output_tokens: speed.output_tokens,
            generation_ms: speed.generation_ms,
            completed_at_ms: speed.completed_at_ms,
            kind: speed.kind.to_owned(),
            request_count: speed.request_count,
            ttft_ms: speed.ttft_ms,
        }
    }

    fn into_speed(self) -> Option<OutputSpeed> {
        let kind = completed_kind(&self.kind)?;
        let speed = OutputSpeed {
            output_tokens: self.output_tokens,
            generation_ms: self.generation_ms,
            completed_at_ms: self.completed_at_ms,
            kind,
            request_count: self.request_count,
            ttft_ms: self.ttft_ms,
        };
        is_valid_completed_speed(&speed).then_some(speed)
    }
}

pub(super) fn speed_key(tool_id: &str, session_id: &str) -> String {
    format!("{tool_id}:{session_id}")
}

fn load_entries(path: &Path) -> HashMap<String, OutputSpeed> {
    let Ok(raw) = fs::read_to_string(path) else {
        return HashMap::new();
    };
    let Ok(parsed) = serde_json::from_str::<PersistedFile>(&raw) else {
        return HashMap::new();
    };
    if parsed.version != FILE_VERSION {
        return HashMap::new();
    }
    let mut entries = HashMap::with_capacity(parsed.entries.len().min(MAX_SPEED_SNAPSHOTS));
    for (key, value) in parsed.entries {
        if key.is_empty() || key.len() > 1_200 {
            continue;
        }
        if let Some(speed) = value.into_speed() {
            entries.insert(key, speed);
        }
    }
    prune_entries(&mut entries);
    entries
}

fn prune_entries(entries: &mut HashMap<String, OutputSpeed>) {
    if entries.len() <= MAX_SPEED_SNAPSHOTS {
        return;
    }
    let mut ordered: Vec<(String, i64)> = entries
        .iter()
        .map(|(key, speed)| (key.clone(), speed.completed_at_ms))
        .collect();
    ordered.sort_unstable_by(|a, b| b.1.cmp(&a.1));
    let keep: HashSet<String> = ordered
        .into_iter()
        .take(MAX_SPEED_SNAPSHOTS)
        .map(|(key, _)| key)
        .collect();
    entries.retain(|key, _| keep.contains(key));
}

fn save_entries(path: &Path, entries: &HashMap<String, OutputSpeed>) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let payload = PersistedFile {
        version: FILE_VERSION,
        entries: entries
            .iter()
            .map(|(key, speed)| (key.clone(), PersistedSpeed::from_speed(*speed)))
            .collect(),
    };
    let json = serde_json::to_vec(&payload)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let mut temp = path.to_path_buf();
    temp.set_extension(format!("tmp-{}", std::process::id()));
    match fs::remove_file(&temp) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temp)?;
    file.write_all(&json)?;
    file.sync_all()?;
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            let _ = fs::remove_file(&temp);
            return Err(error);
        }
    }
    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    Ok(())
}

impl SpeedHistory {
    fn ensure_loaded(&mut self, path: &Path) {
        if self.loaded_path.as_deref() == Some(path) {
            return;
        }
        self.entries = load_entries(path);
        self.attempted_missing.clear();
        self.loaded_path = Some(path.to_path_buf());
    }

    fn insert_if_newer(&mut self, key: String, speed: OutputSpeed) -> bool {
        if !is_valid_completed_speed(&speed) {
            return false;
        }
        self.attempted_missing.remove(&key);
        match self.entries.get(&key) {
            Some(existing)
                if existing.completed_at_ms > speed.completed_at_ms || *existing == speed =>
            {
                false
            }
            _ => {
                self.entries.insert(key, speed);
                true
            }
        }
    }

    fn flush_if_dirty(&mut self, path: &Path, dirty: bool) {
        if !dirty {
            return;
        }
        prune_entries(&mut self.entries);
        let _ = save_entries(path, &self.entries);
    }
}

pub(super) fn record_activities(path: &Path, activities: &[SessionActivity]) {
    let mut updates = Vec::new();
    for activity in activities {
        if let Some(speed) = activity.output_speed {
            if is_valid_completed_speed(&speed) {
                updates.push((speed_key(activity.tool_id, &activity.session_id), speed));
            }
        }
    }
    if updates.is_empty() {
        return;
    }
    let state = HISTORY.get_or_init(|| Mutex::new(SpeedHistory::default()));
    let Ok(mut history) = state.lock() else {
        return;
    };
    history.ensure_loaded(path);
    let mut dirty = false;
    for (key, speed) in updates {
        if history.insert_if_newer(key, speed) {
            dirty = true;
        }
    }
    history.flush_if_dirty(path, dirty);
}

pub(super) fn lookup_and_backfill<F>(
    path: &Path,
    requested: &[(String, String)],
    backfill: F,
) -> HashMap<String, OutputSpeed>
where
    F: FnOnce(&[(String, String)]) -> Vec<(String, String, OutputSpeed)>,
{
    let state = HISTORY.get_or_init(|| Mutex::new(SpeedHistory::default()));
    let mut result = HashMap::new();
    let mut missing = Vec::new();
    {
        let Ok(mut history) = state.lock() else {
            return result;
        };
        history.ensure_loaded(path);
        for (tool_id, session_id) in requested {
            let key = speed_key(tool_id, session_id);
            if let Some(speed) = history.entries.get(&key).copied() {
                result.insert(key, speed);
            } else if missing.len() < MAX_BACKFILL_PER_CALL
                && !history.attempted_missing.contains(&key)
            {
                if history.attempted_missing.len() >= MAX_ATTEMPTED_CACHE {
                    history.attempted_missing.clear();
                }
                history.attempted_missing.insert(key.clone());
                missing.push((tool_id.clone(), session_id.clone()));
            }
        }
    }
    if missing.is_empty() {
        return result;
    }
    let found = backfill(&missing);
    if found.is_empty() {
        return result;
    }
    let Ok(mut history) = state.lock() else {
        return result;
    };
    history.ensure_loaded(path);
    let mut dirty = false;
    for (tool_id, session_id, speed) in found {
        if !is_valid_completed_speed(&speed) {
            continue;
        }
        let key = speed_key(&tool_id, &session_id);
        if history.insert_if_newer(key.clone(), speed) {
            dirty = true;
        }
        if let Some(current) = history.entries.get(&key).copied() {
            result.insert(key, current);
        }
    }
    history.flush_if_dirty(path, dirty);
    result
}

#[cfg(test)]
mod tests {
    use super::{
        load_entries, save_entries, speed_key, OutputSpeed, SpeedHistory, MAX_SPEED_SNAPSHOTS,
    };
    use std::{
        fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn temp_path(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "tokenscope-speed-history-{name}-{}-{nanos}.json",
            std::process::id()
        ))
    }

    fn sample(kind: &'static str, completed_at_ms: i64, output_tokens: u64) -> OutputSpeed {
        OutputSpeed {
            output_tokens,
            generation_ms: 4_000,
            completed_at_ms,
            kind,
            request_count: Some(1),
            ttft_ms: Some(1_000),
        }
    }

    #[test]
    fn roundtrips_completed_speeds_and_ignores_live_estimates() {
        let path = temp_path("roundtrip");
        let mut history = SpeedHistory::default();
        history.ensure_loaded(&path);
        assert!(history.insert_if_newer(speed_key("codex", "s1"), sample("decode", 10_000, 120)));
        assert!(!history.insert_if_newer(
            speed_key("codex", "s-live"),
            sample("live_turn_est", 20_000, 160)
        ));
        // Older timestamp does not overwrite newer completed speed.
        assert!(!history.insert_if_newer(speed_key("codex", "s1"), sample("decode", 9_000, 999)));
        // Newer timestamp replaces completed speed.
        assert!(history.insert_if_newer(speed_key("codex", "s1"), sample("turn_est", 11_000, 200)));
        history.flush_if_dirty(&path, true);

        let loaded = load_entries(&path);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded["codex:s1"].output_tokens, 200);
        assert_eq!(loaded["codex:s1"].kind, "turn_est");
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn recovers_gracefully_from_corrupt_file_and_caps_entry_count() {
        let path = temp_path("cap");
        fs::write(&path, b"{not valid json").unwrap();
        assert!(load_entries(&path).is_empty());

        let mut entries = std::collections::HashMap::new();
        for i in 0..(MAX_SPEED_SNAPSHOTS + 50) {
            entries.insert(
                format!("codex:s-{i}"),
                sample("decode", 1_000 + i as i64, 100),
            );
        }
        save_entries(&path, &entries).unwrap();
        let loaded = load_entries(&path);
        assert_eq!(loaded.len(), MAX_SPEED_SNAPSHOTS);
        assert!(!loaded.contains_key("codex:s-0"));
        assert!(loaded.contains_key(&format!("codex:s-{}", MAX_SPEED_SNAPSHOTS + 49)));
        let _ = fs::remove_file(&path);
    }
}
