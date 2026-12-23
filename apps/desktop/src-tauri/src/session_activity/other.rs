use super::{is_generating, tool_home, OutputSpeed, SessionActivity};
use notify::{event::ModifyKind, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use rusqlite::{Connection, OpenFlags};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex, OnceLock,
    },
    time::{SystemTime, UNIX_EPOCH},
};
use tokenscope_core_domain::{session_key, stable_record_id};

const PI_SPEED_TAIL_BYTES: u64 = 128 * 1024;
const PI_SPEED_MIN_MS: u64 = 200;
const PI_SPEED_MAX_TPS: u64 = 5_000;
const PI_SEED_MAX_AGE_MS: u64 = 30 * 60_000;
const PI_SEED_MAX_FILES: usize = 4;
const OTHER_ACTIVITY_RETENTION_MS: u64 = 30 * 60_000;
static PI_SPEED_SEEDED: AtomicBool = AtomicBool::new(false);

fn parse_pi_speed_from_tail(tail: &[u8], truncated: bool) -> Option<OutputSpeed> {
    let body = if truncated {
        let pos = tail.iter().position(|b| *b == b'\n')?;
        &tail[pos + 1..]
    } else {
        tail
    };
    for line in body.rsplit(|b| *b == b'\n') {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let Ok(row) = serde_json::from_slice::<serde_json::Value>(line) else {
            continue;
        };
        if row["type"].as_str() != Some("message") {
            continue;
        }
        let message = &row["message"];
        if message["role"].as_str() != Some("assistant") {
            continue;
        }
        let Some(generation_ms) = message["durationMs"].as_u64() else {
            continue;
        };
        let Some(output_tokens) = message["usage"]["output"].as_u64() else {
            continue;
        };
        if generation_ms < PI_SPEED_MIN_MS
            || output_tokens == 0
            || (output_tokens as u128) * 1_000 > (generation_ms as u128) * (PI_SPEED_MAX_TPS as u128)
        {
            continue;
        }
        let Some(completed_at_ms) = message["timestamp"]
            .as_i64()
            .or_else(|| row["timestamp"].as_i64())
        else {
            continue;
        };
        return Some(OutputSpeed {
            output_tokens,
            generation_ms,
            completed_at_ms,
            kind: "request_est",
            request_count: Some(1),
        });
    }
    None
}

fn parse_jsonl_active_from_tail(tool_id: &str, tail: &[u8], truncated: bool) -> Option<bool> {
    let body = if truncated {
        let pos = tail.iter().position(|b| *b == b'\n')?;
        &tail[pos + 1..]
    } else {
        tail
    };
    for line in body.rsplit(|b| *b == b'\n') {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let Ok(row) = serde_json::from_slice::<serde_json::Value>(line) else {
            continue;
        };
        let row_type = row["type"].as_str()?;
        match tool_id {
            "pi" => {
                if row_type != "message" {
                    continue;
                }
                let message = &row["message"];
                return match message["role"].as_str() {
                    Some("user" | "toolResult") => Some(true),
                    Some("assistant") => match message["stopReason"].as_str() {
                        Some("stop" | "length" | "error" | "aborted") => Some(false),
                        _ => Some(true),
                    },
                    _ => continue,
                };
            }
            "claude" => match row_type {
                "user" | "progress" => return Some(true),
                "system" => {
                    if matches!(
                        row["subtype"].as_str(),
                        Some("stop_hook_summary" | "turn_duration")
                    ) {
                        return Some(false);
                    }
                }
                "assistant" => {
                    return match row["message"]["stop_reason"].as_str() {
                        Some("end_turn" | "max_tokens" | "stop_sequence") => Some(false),
                        _ => Some(true),
                    };
                }
                _ => continue,
            },
            _ => return None,
        }
    }
    None
}

fn read_tail_bytes(path: &Path, limit: u64) -> Option<(Vec<u8>, bool)> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let truncated = len > limit;
    if truncated {
        file.seek(SeekFrom::Start(len - limit)).ok()?;
    }
    let mut buf = Vec::with_capacity(len.min(limit) as usize);
    file.take(limit).read_to_end(&mut buf).ok()?;
    Some((buf, truncated))
}

fn read_pi_speed(path: &Path) -> Option<OutputSpeed> {
    let (buf, truncated) = read_tail_bytes(path, PI_SPEED_TAIL_BYTES)?;
    parse_pi_speed_from_tail(&buf, truncated)
}

fn read_jsonl_active(tool_id: &str, path: &Path) -> Option<bool> {
    let (buf, truncated) = read_tail_bytes(path, PI_SPEED_TAIL_BYTES)?;
    parse_jsonl_active_from_tail(tool_id, &buf, truncated)
}

fn collect_recent_jsonl(root: &Path, now: u64, out: &mut Vec<(u64, std::path::PathBuf)>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        if file_type.is_dir() {
            collect_recent_jsonl(&path, now, out);
        } else if file_type.is_file() && path.extension().is_some_and(|ext| ext == "jsonl") {
            let Some(modified) = entry
                .metadata()
                .ok()
                .and_then(|meta| meta.modified().ok())
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map(|dur| dur.as_millis() as u64)
            else {
                continue;
            };
            if now.saturating_sub(modified) <= PI_SEED_MAX_AGE_MS {
                out.push((modified, path));
            }
        }
    }
}

fn seed_recent_pi_speeds(now: u64) {
    if PI_SPEED_SEEDED.swap(true, Ordering::AcqRel) {
        return;
    }
    let Some(root) = super::pi_sessions_root().filter(|path| path.is_dir()) else {
        return;
    };
    let mut candidates = Vec::new();
    collect_recent_jsonl(&root, now, &mut candidates);
    candidates.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    candidates.truncate(PI_SEED_MAX_FILES);
    if candidates.is_empty() {
        return;
    }
    let states = OTHER_ACTIVITY.get_or_init(|| Mutex::new(HashMap::new()));
    let Ok(mut states) = states.lock() else {
        return;
    };
    for (modified, path) in candidates {
        let Some(session_id) = jsonl_session_id("pi", &path) else {
            continue;
        };
        if states.contains_key(&session_id) {
            continue;
        }
        let Some(speed) = read_pi_speed(&path) else {
            continue;
        };
        let explicit_active = if now.saturating_sub(modified) > 20 * 60_000 {
            Some(false)
        } else {
            read_jsonl_active("pi", &path)
        };
        let generating = is_generating(&session_id, explicit_active, modified, now);
        states.insert(
            session_id.clone(),
            SessionActivity {
                tool_id: "pi",
                session_id,
                state: if generating { "generating" } else { "recent" },
                observed_at_ms: modified,
                display_name: None,
                model_id: None,
                output_speed: Some(speed),
            },
        );
    }
}

static OTHER_ACTIVITY: OnceLock<Mutex<HashMap<String, SessionActivity>>> = OnceLock::new();
static OTHER_WATCHER: OnceLock<Mutex<Option<RecommendedWatcher>>> = OnceLock::new();
static ANTIGRAVITY_REFRESH: ActivityRefresh = ActivityRefresh::new();

struct ActivityRefresh {
    dirty: AtomicBool,
    last_check_ms: AtomicU64,
}

const ANTIGRAVITY_REFRESH_MS: u64 = 5_000;

impl ActivityRefresh {
    const fn new() -> Self {
        Self {
            dirty: AtomicBool::new(true),
            last_check_ms: AtomicU64::new(0),
        }
    }

    fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::Release);
    }

    fn should_refresh(&self, now: u64) -> bool {
        let changed = self.dirty.swap(false, Ordering::AcqRel);
        let last = self.last_check_ms.load(Ordering::Acquire);
        if !changed && now.saturating_sub(last) < ANTIGRAVITY_REFRESH_MS {
            return false;
        }
        if self
            .last_check_ms
            .compare_exchange(last, now, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            true
        } else {
            if changed {
                self.mark_dirty();
            }
            false
        }
    }
}

fn active_roots() -> Vec<(std::path::PathBuf, &'static str, bool)> {
    let mut roots = Vec::new();
    if let Some(home) = tool_home("CLAUDE_CONFIG_DIR", ".claude") {
        let path = home.join("projects");
        if path.is_dir() {
            roots.push((path, "claude", true));
        }
    }
    if let Some(path) = super::pi_sessions_root() {
        if path.is_dir() {
            roots.push((path, "pi", true));
        }
    }
    if let Some(home) = tool_home("DSH_HOME", ".dsh") {
        let path = home.join("sessions");
        if path.is_dir() {
            roots.push((path, "deepseek-harness", true));
        }
    }
    if let Some(home) = tool_home("TOKENSCOPE_GEMINI_HOME", ".gemini") {
        for product in [
            "antigravity",
            "antigravity-ide",
            "antigravity-backup",
            "antigravity-cli",
        ] {
            let summary_db = home.join(product).join("conversation_summaries.db");
            if summary_db.is_file() {
                if let Some(path) = summary_db.parent() {
                    roots.push((path.to_path_buf(), "antigravity-summary", false));
                }
            }
        }
    }
    roots
}

fn jsonl_session_id(tool_id: &str, path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    let reader = BufReader::new(file);
    let mut line = Vec::new();
    reader.take(65_536).read_until(b'\n', &mut line).ok()?;
    let header: serde_json::Value = serde_json::from_slice(&line).ok()?;
    if header.get("type")?.as_str()? != "session" {
        return None;
    }
    let id = header.get("id")?.as_str()?;
    if id.is_empty() || id.len() > 200 || id.chars().any(char::is_control) {
        return None;
    }
    session_key(tool_id, id.as_bytes()).ok()
}

fn activity_from_path(
    path: &Path,
    roots: &[(std::path::PathBuf, &'static str, bool)],
    now: u64,
) -> Option<SessionActivity> {
    let mut source_path = path.to_path_buf();
    if let Some(raw) = path.file_name().and_then(|name| name.to_str()) {
        if let Some(database) = raw.strip_suffix("-wal") {
            source_path.set_file_name(database);
        }
    }
    let (root, tool_id, _) = roots
        .iter()
        .find(|(root, tool, _)| *tool != "antigravity-summary" && source_path.starts_with(root))?;
    let metadata = fs::symlink_metadata(&source_path).ok()?;
    if !metadata.file_type().is_file() || metadata.file_type().is_symlink() {
        return None;
    }
    let session_id = match *tool_id {
        "claude" => {
            if source_path.extension().is_none_or(|e| e != "jsonl") {
                return None;
            }
            let relative = source_path.strip_prefix(root).ok()?.to_str()?;
            session_key("claude", relative.as_bytes()).ok()?
        }
        "deepseek-harness" | "pi" => {
            if source_path.extension().is_none_or(|e| e != "jsonl") {
                return None;
            }
            jsonl_session_id(tool_id, &source_path)?
        }
        _ => return None,
    };
    let output_speed = if *tool_id == "pi" {
        read_pi_speed(&source_path)
    } else {
        None
    };
    let modified_ms = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|dur| dur.as_millis() as u64)
        .unwrap_or(now);
    let explicit_active = match *tool_id {
        "pi" | "claude" => read_jsonl_active(tool_id, &source_path),
        _ => None,
    };
    let state = if is_generating(&session_id, explicit_active, modified_ms, now) {
        "generating"
    } else {
        "recent"
    };
    Some(SessionActivity {
        tool_id,
        session_id,
        state,
        observed_at_ms: now,
        display_name: None,
        model_id: None,
        output_speed,
    })
}

fn clean_activity_text(raw: Option<&str>, max_chars: usize) -> Option<String> {
    let joined = raw?.split_whitespace().collect::<Vec<_>>().join(" ");
    if joined.is_empty() || joined.chars().any(char::is_control) {
        return None;
    }
    Some(joined.chars().take(max_chars).collect())
}

fn read_antigravity_active(db: &Path, now: u64) -> Option<Vec<SessionActivity>> {
    let meta = fs::symlink_metadata(db).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return None;
    }
    let conn = Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    conn.busy_timeout(std::time::Duration::from_millis(100))
        .ok()?;
    let mut cols = std::collections::HashSet::new();
    if let Ok(mut info) = conn.prepare("PRAGMA table_info(conversation_summaries)") {
        if let Ok(mut rows) = info.query([]) {
            while let Ok(Some(row)) = rows.next() {
                if let Ok(name) = row.get::<_, String>(1) {
                    cols.insert(name);
                }
            }
        }
    }
    let has_preview = cols.contains("preview");
    let has_parent = cols.contains("parent_conversation_id");
    let has_agent = cols.contains("agent_name");
    let sql = format!(
        "SELECT c.conversation_id, c.title, {}, {}, {}, {} \
         FROM conversation_summaries c{} \
         WHERE c.not_fully_idle=1 AND c.killed=0 AND COALESCE(c.status,'')<>'CASCADE_RUN_STATUS_IDLE' \
         ORDER BY c.last_modified_time DESC LIMIT 32",
        if has_preview { "c.preview" } else { "NULL" },
        if has_agent { "c.agent_name" } else { "NULL" },
        if has_parent {
            "c.parent_conversation_id"
        } else {
            "NULL"
        },
        if has_parent {
            if has_preview {
                "COALESCE(NULLIF(TRIM(p.title),''), p.preview)"
            } else {
                "p.title"
            }
        } else {
            "NULL"
        },
        if has_parent {
            " LEFT JOIN conversation_summaries p ON p.conversation_id = c.parent_conversation_id"
        } else {
            ""
        }
    );
    let mut stmt = conn.prepare(&sql).ok()?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
            ))
        })
        .ok()?;
    Some(
        rows.flatten()
            .filter_map(
                |(id, title, preview, agent_name, parent_id, parent_title)| {
                    if id.is_empty() || id.len() > 200 || id.chars().any(char::is_control) {
                        return None;
                    }
                    let session_id =
                        stable_record_id("antigravity", b"conversation", id.as_bytes()).ok()?;
                    let display_name = clean_activity_text(title.as_deref(), 80)
                        .or_else(|| clean_activity_text(preview.as_deref(), 80))
                        .or_else(|| {
                            let agent = clean_activity_text(agent_name.as_deref(), 32);
                            let parent = clean_activity_text(parent_title.as_deref(), 80);
                            match (agent, parent) {
                                (Some(agent), Some(parent)) => {
                                    clean_activity_text(Some(&format!("[{agent}] {parent}")), 80)
                                }
                                (None, Some(parent)) => {
                                    clean_activity_text(Some(&format!("[子代理] {parent}")), 80)
                                }
                                (Some(agent), None) => {
                                    clean_activity_text(Some(&format!("子代理 ({agent})")), 80)
                                }
                                (None, None)
                                    if parent_id
                                        .as_deref()
                                        .is_some_and(|p| !p.trim().is_empty()) =>
                                {
                                    Some("[子代理]".to_owned())
                                }
                                (None, None) => None,
                            }
                        });
                    Some(SessionActivity {
                        tool_id: "antigravity",
                        session_id,
                        state: "generating",
                        observed_at_ms: now,
                        display_name,
                        model_id: None,
                        output_speed: None,
                    })
                },
            )
            .collect(),
    )
}

fn ensure_other_watchers() {
    let Some(mut lock) = OTHER_WATCHER.get_or_init(|| Mutex::new(None)).lock().ok() else {
        return;
    };
    if lock.is_some() {
        return;
    }
    let roots = active_roots()
        .into_iter()
        .filter_map(|(path, tool, recursive)| {
            path.canonicalize().ok().map(|path| (path, tool, recursive))
        })
        .collect::<Vec<_>>();
    if roots.is_empty() {
        return;
    }
    let watcher_roots = roots.clone();
    let watcher = notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
        let Ok(event) = result else {
            return;
        };
        if !matches!(
            event.kind,
            EventKind::Create(_) | EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Any)
        ) {
            return;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or_default();
        let mut changed = Vec::new();
        for path in event.paths {
            let summary_changed = watcher_roots.iter().any(|(root, tool, _)| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| {
                        *tool == "antigravity-summary"
                            && path.parent() == Some(root.as_path())
                            && (name == "conversation_summaries.db"
                                || name == "conversation_summaries.db-wal")
                    })
            });
            if summary_changed {
                // A database can emit many events per response. Defer the read
                // until the UI next asks for activity, coalescing the burst.
                ANTIGRAVITY_REFRESH.mark_dirty();
            } else if let Some(activity) = activity_from_path(&path, &watcher_roots, now) {
                changed.push(activity);
            }
        }
        if !changed.is_empty() {
            let states = OTHER_ACTIVITY.get_or_init(|| Mutex::new(HashMap::new()));
            if let Ok(mut states) = states.lock() {
                states.retain(|_, activity| {
                    let limit = if activity.output_speed.is_some() {
                        OTHER_ACTIVITY_RETENTION_MS
                    } else {
                        120_000
                    };
                    now.saturating_sub(activity.observed_at_ms) <= limit
                });
                for activity in changed {
                    states.insert(activity.session_id.clone(), activity);
                }
            }
        }
    });
    let Ok(mut watcher) = watcher else {
        return;
    };
    let mut watched = 0usize;
    for (path, _, recursive) in &roots {
        let mode = if *recursive {
            RecursiveMode::Recursive
        } else {
            RecursiveMode::NonRecursive
        };
        if watcher.watch(path, mode).is_ok() {
            watched += 1;
        }
    }
    if watched > 0 {
        ANTIGRAVITY_REFRESH.mark_dirty();
        *lock = Some(watcher);
    }
}

pub(super) fn stop_other_watchers() {
    let watcher = OTHER_WATCHER
        .get()
        .and_then(|slot| slot.lock().ok())
        .and_then(|mut slot| slot.take());
    drop(watcher);
}

pub(super) fn other_activities(now: u64) -> Vec<SessionActivity> {
    ensure_other_watchers();
    seed_recent_pi_speeds(now);
    // Quiet generations still need a heartbeat if no file events are received.
    if ANTIGRAVITY_REFRESH.should_refresh(now) {
        let mut active = Vec::new();
        let mut succeeded = false;
        for (root, tool, _) in active_roots() {
            if tool == "antigravity-summary" {
                if let Some(rows) =
                    read_antigravity_active(&root.join("conversation_summaries.db"), now)
                {
                    active.extend(rows);
                    succeeded = true;
                }
            }
        }
        if succeeded {
            if let Ok(mut states) = OTHER_ACTIVITY
                .get_or_init(|| Mutex::new(HashMap::new()))
                .lock()
            {
                states.retain(|_, a| a.tool_id != "antigravity");
                for a in active {
                    states.insert(a.session_id.clone(), a);
                }
            }
        }
    }
    OTHER_ACTIVITY
        .get()
        .and_then(|states| states.lock().ok())
        .map(|mut states| {
            states.retain(|_, activity| {
                let limit = if activity.output_speed.is_some() {
                    OTHER_ACTIVITY_RETENTION_MS
                } else {
                    120_000
                };
                now.saturating_sub(activity.observed_at_ms) <= limit
            });
            states.values().cloned().collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::ActivityRefresh;

    #[test]
    fn summary_events_coalesce_until_activity_is_requested() {
        let refresh = ActivityRefresh::new();
        assert!(refresh.should_refresh(1_000));
        for _ in 0..100 {
            refresh.mark_dirty();
        }
        assert!(refresh.should_refresh(11_000));
        assert!(!refresh.should_refresh(11_001));
        assert!(!refresh.should_refresh(15_999));
        assert!(refresh.should_refresh(16_000));
    }

    #[test]
    fn event_during_a_read_is_retained_for_the_next_request() {
        let refresh = ActivityRefresh::new();
        assert!(refresh.should_refresh(1_000));
        refresh.mark_dirty();
        assert!(refresh.should_refresh(11_000));
        assert!(!refresh.should_refresh(11_001));
    }

    #[test]
    fn parses_latest_pi_assistant_request_speed() {
        let log = [
            r#"{"type":"message","message":{"role":"assistant","durationMs":10000,"timestamp":1000,"usage":{"output":200}}}"#,
            r#"{"type":"message","message":{"role":"toolResult","durationMs":500,"timestamp":2000}}"#,
            r#"{"type":"message","message":{"role":"assistant","durationMs":12000,"timestamp":3000,"usage":{"output":328}}}"#,
        ]
        .join("\n");
        let speed = super::parse_pi_speed_from_tail(log.as_bytes(), false).unwrap();
        assert_eq!(
            (
                speed.output_tokens,
                speed.generation_ms,
                speed.completed_at_ms,
                speed.kind
            ),
            (328, 12_000, 3_000, "request_est")
        );
    }

    #[test]
    fn detects_active_vs_completed_states_for_pi_and_claude() {
        let pi_tool = br#"{"type":"message","message":{"role":"toolResult"}}"#;
        let pi_tool_use = br#"{"type":"message","message":{"role":"assistant","stopReason":"toolUse"}}"#;
        let pi_done = br#"{"type":"message","message":{"role":"assistant","stopReason":"stop"}}"#;
        assert_eq!(super::parse_jsonl_active_from_tail("pi", pi_tool, false), Some(true));
        assert_eq!(super::parse_jsonl_active_from_tail("pi", pi_tool_use, false), Some(true));
        assert_eq!(super::parse_jsonl_active_from_tail("pi", pi_done, false), Some(false));

        let cl_user = br#"{"type":"user"}"#;
        let cl_tool = br#"{"type":"assistant","message":{"stop_reason":"tool_use"}}"#;
        let cl_done = br#"{"type":"assistant","message":{"stop_reason":"end_turn"}}"#;
        let cl_hook = br#"{"type":"system","subtype":"stop_hook_summary"}"#;
        assert_eq!(super::parse_jsonl_active_from_tail("claude", cl_user, false), Some(true));
        assert_eq!(super::parse_jsonl_active_from_tail("claude", cl_tool, false), Some(true));
        assert_eq!(super::parse_jsonl_active_from_tail("claude", cl_done, false), Some(false));
        assert_eq!(super::parse_jsonl_active_from_tail("claude", cl_hook, false), Some(false));
    }
}
