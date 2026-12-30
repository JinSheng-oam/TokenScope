use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager};

mod codex;
mod history;
mod other;
use codex::{read_codex_activity, read_codex_speeds_for_sessions};
use other::{other_activities, read_other_speeds_for_sessions};

pub(crate) fn stop_watching() {
    other::stop_other_watchers();
}

const ACTIVE_TURN_RETENTION_MS: u64 = 20 * 60 * 1000;
const FRESH_FILE_ACTIVE_MS: u64 = 90 * 1000;
static ACTIVE_TURNS: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();
fn is_generating(session_id: &str, explicit: Option<bool>, modified_ms: u64, now_ms: u64) -> bool {
    let states = ACTIVE_TURNS.get_or_init(|| Mutex::new(HashMap::new()));
    let Ok(mut states) = states.lock() else {
        return explicit.unwrap_or(false)
            || now_ms.saturating_sub(modified_ms) <= FRESH_FILE_ACTIVE_MS;
    };
    states.retain(|_, last_activity| {
        now_ms.saturating_sub(*last_activity) <= ACTIVE_TURN_RETENTION_MS
    });
    if let Some(active) = explicit {
        if active {
            states.insert(session_id.to_owned(), modified_ms);
        } else {
            states.remove(session_id);
        }
        return active;
    }
    let fresh = now_ms.saturating_sub(modified_ms) <= FRESH_FILE_ACTIVE_MS;
    if fresh {
        states.insert(session_id.to_owned(), modified_ms);
        return true;
    }
    let Some(last_activity) = states.get(session_id).copied() else {
        return false;
    };
    if modified_ms > last_activity && now_ms.saturating_sub(modified_ms) <= ACTIVE_TURN_RETENTION_MS
    {
        states.insert(session_id.to_owned(), modified_ms);
        return true;
    }
    now_ms.saturating_sub(last_activity) <= ACTIVE_TURN_RETENTION_MS
}

fn remembered_active(session_id: &str, now_ms: u64) -> bool {
    ACTIVE_TURNS
        .get()
        .and_then(|states| states.lock().ok())
        .and_then(|states| states.get(session_id).copied())
        .is_some_and(|last_activity| {
            now_ms.saturating_sub(last_activity) <= ACTIVE_TURN_RETENTION_MS
        })
}

#[derive(Clone, Serialize)]
pub(crate) struct SessionActivity {
    pub(crate) tool_id: &'static str,
    pub(crate) session_id: String,
    pub(crate) state: &'static str,
    pub(crate) observed_at_ms: u64,
    pub(crate) display_name: Option<String>,
    pub(crate) model_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) output_speed: Option<OutputSpeed>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct OutputSpeed {
    pub(crate) output_tokens: u64,
    pub(crate) generation_ms: u64,
    pub(crate) completed_at_ms: i64,
    pub(crate) kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) request_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) ttft_ms: Option<u64>,
}

pub(crate) fn pi_sessions_root() -> Option<std::path::PathBuf> {
    std::env::var_os("PI_CODING_AGENT_SESSION_DIR")
        .filter(|path| !path.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| tool_home("PI_CODING_AGENT_DIR", ".pi/agent").map(|home| home.join("sessions")))
}

pub(crate) fn tool_home(env_name: &str, default_dir: &str) -> Option<std::path::PathBuf> {
    std::env::var_os(env_name)
        .filter(|value| !value.to_string_lossy().trim().is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(|path| std::path::PathBuf::from(path).join(default_dir))
        })
}

pub(crate) fn read_activity() -> Result<Vec<SessionActivity>, String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_millis() as u64;
    let mut activities = other_activities(now);
    if let Ok(mut codex) = read_codex_activity(now) {
        activities.append(&mut codex);
    }
    Ok(activities)
}

#[cfg(test)]
mod tests {
    use super::{codex::turn_active, is_generating};

    #[test]
    fn latest_turn_event_controls_status() {
        let start = br#"{"type":"event_msg","payload":{"type":"task_started"}}"#;
        let complete = br#"{"type":"event_msg","payload":{"type":"task_complete"}}"#;
        assert_eq!(turn_active(start), Some(true));
        assert_eq!(
            turn_active(&[start.as_slice(), b"\n", complete.as_slice()].concat()),
            Some(false)
        );
        assert_eq!(
            turn_active(&[complete.as_slice(), b"\n", start.as_slice()].concat()),
            Some(true)
        );
        assert_eq!(turn_active(b"truncated\n{\"type\":\"other\"}"), None);
    }

    #[test]
    fn completed_turn_after_large_response_stays_completed() {
        let response =
            serde_json::json!({"type":"response_item","payload":{"text":"x".repeat(10_000)}});
        let tail = format!(
            "{}\n{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"task_complete\"}}}}\n",
            response
        );
        assert_eq!(turn_active(tail.as_bytes()), Some(false));
        assert!(!is_generating(
            "completed-large-response",
            turn_active(tail.as_bytes()),
            1_000_000,
            1_000_000
        ));
    }

    #[test]
    fn recent_log_updates_hold_active_state_until_completion() {
        let key = "activity-state-retention-test";
        let now = 2_000_000_000_000;
        assert!(is_generating(key, None, now - 1_000, now));
        assert!(is_generating(key, None, now - 1_000, now + 5 * 60_000));
        assert!(!is_generating(
            key,
            Some(false),
            now + 5 * 60_000,
            now + 5 * 60_000
        ));
        assert!(!is_generating(
            key,
            None,
            now - 30 * 60_000,
            now + 30 * 60_000
        ));
    }
}

#[derive(Deserialize)]
pub(crate) struct SessionSpeedKey {
    tool_id: String,
    session_id: String,
}

fn speed_history_path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_local_data_dir()
        .ok()
        .map(|dir| dir.join("session-speed-snapshots.json"))
}

fn backfill_speeds(missing: &[(String, String)]) -> Vec<(String, String, OutputSpeed)> {
    let mut codex_targets = HashSet::new();
    let mut claude_targets = HashSet::new();
    let mut dsh_targets = HashSet::new();
    let mut ag_targets = HashSet::new();
    let mut pi_targets = HashSet::new();
    for (tool_id, session_id) in missing {
        match tool_id.as_str() {
            "codex" => {
                codex_targets.insert(session_id.clone());
            }
            "claude" => {
                claude_targets.insert(session_id.clone());
            }
            "deepseek-harness" => {
                dsh_targets.insert(session_id.clone());
            }
            "antigravity" => {
                ag_targets.insert(session_id.clone());
            }
            "pi" => {
                pi_targets.insert(session_id.clone());
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    if !codex_targets.is_empty() {
        for (session_id, speed) in read_codex_speeds_for_sessions(&codex_targets) {
            found.push(("codex".to_owned(), session_id, speed));
        }
    }
    if !claude_targets.is_empty()
        || !dsh_targets.is_empty()
        || !ag_targets.is_empty()
        || !pi_targets.is_empty()
    {
        for (tool_id, session_id, speed) in read_other_speeds_for_sessions(
            &claude_targets,
            &dsh_targets,
            &ag_targets,
            &pi_targets,
        ) {
            found.push((tool_id.to_owned(), session_id, speed));
        }
    }
    found
}

#[tauri::command]
pub(crate) async fn recent_session_activity(
    app: AppHandle,
) -> Result<Vec<SessionActivity>, String> {
    let history_path = speed_history_path(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let activities = read_activity()?;
        if let Some(path) = history_path.as_deref() {
            history::record_activities(path, &activities);
        }
        Ok(activities)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) async fn get_session_speed_history(
    app: AppHandle,
    sessions: Vec<SessionSpeedKey>,
) -> Result<HashMap<String, OutputSpeed>, String> {
    let Some(history_path) = speed_history_path(&app) else {
        return Ok(HashMap::new());
    };
    let mut requested = Vec::with_capacity(sessions.len().min(200));
    for item in sessions.into_iter().take(200) {
        if !matches!(
            item.tool_id.as_str(),
            "codex" | "claude" | "deepseek-harness" | "antigravity" | "pi"
        ) {
            continue;
        }
        if item.session_id.is_empty()
            || item.session_id.len() > 1_024
            || item.session_id.chars().any(char::is_control)
        {
            continue;
        }
        requested.push((item.tool_id, item.session_id));
    }
    if requested.is_empty() {
        return Ok(HashMap::new());
    }
    tauri::async_runtime::spawn_blocking(move || {
        Ok(history::lookup_and_backfill(
            &history_path,
            &requested,
            backfill_speeds,
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}
