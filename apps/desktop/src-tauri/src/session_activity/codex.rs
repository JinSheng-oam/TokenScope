use super::{is_generating, remembered_active, OutputSpeed, SessionActivity};
use rusqlite::{Connection, OpenFlags};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};
use tokenscope_core_domain::session_key;

const MAX_CODEX_INDEX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_CODEX_INDEX_LINE_BYTES: usize = 1024 * 1024;
const MAX_CODEX_INDEX_ROWS: usize = 100_000;
const MAX_CODEX_TURN_CACHE: usize = 128;

static CODEX_THREAD_TITLES: OnceLock<Mutex<CodexThreadTitleCache>> = OnceLock::new();
static CODEX_TURNS: OnceLock<Mutex<HashMap<PathBuf, CachedTurn>>> = OnceLock::new();

#[derive(Default)]
struct CodexThreadTitleCache {
    path: Option<PathBuf>,
    file_len: u64,
    modified: Option<SystemTime>,
    names: Arc<HashMap<String, String>>,
}

fn codex_thread_titles(home: &Path) -> Arc<HashMap<String, String>> {
    let path = home.join("session_index.jsonl");
    let before = match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => metadata,
        _ => return Arc::new(HashMap::new()),
    };
    if before.len() > MAX_CODEX_INDEX_BYTES {
        return Arc::new(HashMap::new());
    }
    let modified = before.modified().ok();
    let cache = CODEX_THREAD_TITLES.get_or_init(|| Mutex::new(CodexThreadTitleCache::default()));
    let Ok(mut cache) = cache.lock() else {
        return Arc::new(HashMap::new());
    };
    if cache.path.as_deref() == Some(path.as_path())
        && cache.file_len == before.len()
        && cache.modified == modified
    {
        return Arc::clone(&cache.names);
    }
    let fallback = if cache.path.as_deref() == Some(path.as_path()) {
        Arc::clone(&cache.names)
    } else {
        Arc::new(HashMap::new())
    };

    let file = match File::open(&path) {
        Ok(file) => file,
        Err(_) => return fallback,
    };
    let mut reader = BufReader::new(file);
    let mut line = Vec::new();
    let mut names = HashMap::new();
    let mut rows = 0usize;
    loop {
        line.clear();
        let bytes = match reader.read_until(b'\n', &mut line) {
            Ok(bytes) => bytes,
            Err(_) => return fallback,
        };
        if bytes == 0 {
            break;
        }
        rows = rows.saturating_add(1);
        if rows > MAX_CODEX_INDEX_ROWS || line.len() > MAX_CODEX_INDEX_LINE_BYTES {
            return fallback;
        }
        let has_newline = line.last() == Some(&b'\n');
        let value: serde_json::Value = match serde_json::from_slice(&line) {
            Ok(value) => value,
            Err(_) if !has_newline => break,
            Err(_) => continue,
        };
        let Some(id) = value.get("id").and_then(serde_json::Value::as_str) else {
            continue;
        };
        if !(8..=128).contains(&id.len())
            || !id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        {
            continue;
        }
        let Some(raw_name) = value.get("thread_name").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let normalized = raw_name.split_whitespace().collect::<Vec<_>>().join(" ");
        if normalized.is_empty() || normalized.chars().any(char::is_control) {
            continue;
        }
        names.insert(id.to_owned(), normalized.chars().take(200).collect());
    }

    let after = match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => metadata,
        _ => return fallback,
    };
    if before.len() != after.len() || before.modified().ok() != after.modified().ok() {
        return fallback;
    }
    cache.path = Some(path);
    cache.file_len = after.len();
    cache.modified = after.modified().ok();
    cache.names = Arc::new(names);
    Arc::clone(&cache.names)
}

#[derive(Clone, Copy, Default)]
struct TurnObservation {
    active: Option<bool>,
    output_speed: Option<OutputSpeed>,
    last_completed_speed: Option<OutputSpeed>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct TailFingerprint {
    file_len: u64,
    modified: SystemTime,
    tail_limit: u64,
}

#[derive(Clone, Copy)]
struct CachedTurn {
    fingerprint: TailFingerprint,
    observation: TurnObservation,
}

fn observe_file_tail(path: &Path, fingerprint: TailFingerprint) -> Option<TurnObservation> {
    let cache = CODEX_TURNS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut cache) = cache.lock() {
        if let Some(entry) = cache.get(path) {
            if entry.fingerprint == fingerprint {
                return Some(entry.observation);
            }
            cache.remove(path);
        }
    }

    let mut file = File::open(path).ok()?;
    let offset = fingerprint.file_len.saturating_sub(fingerprint.tail_limit);
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut tail = Vec::new();
    file.take(fingerprint.tail_limit)
        .read_to_end(&mut tail)
        .ok()?;
    let observation = observe_turns(&tail);

    // Never cache a partial observation if the log changed while it was read.
    let unchanged = fs::metadata(path).ok().is_some_and(|after| {
        after.len() == fingerprint.file_len && after.modified().ok() == Some(fingerprint.modified)
    });
    if unchanged {
        if let Ok(mut cache) = cache.lock() {
            if cache.len() >= MAX_CODEX_TURN_CACHE && !cache.contains_key(path) {
                if let Some(evicted) = cache.keys().next().cloned() {
                    cache.remove(&evicted);
                }
            }
            cache.insert(
                path.to_path_buf(),
                CachedTurn {
                    fingerprint,
                    observation,
                },
            );
        }
    }
    Some(observation)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Usage {
    input: u64,
    output: u64,
}

impl Usage {
    fn read(value: &serde_json::Value) -> Option<Self> {
        Some(Self {
            input: value.get("input_tokens")?.as_u64()?,
            output: value.get("output_tokens")?.as_u64()?,
        })
    }
}

const MAX_REASONABLE_TPS: u64 = 5_000;
const MIN_SPEED_DURATION_MS: u64 = 200;

struct MeasuredTurn {
    id: Option<String>,
    invalid: bool,
    started_at_ms: Option<i64>,
    last_usage_at_ms: Option<i64>,
    output_tokens: Option<u64>,
    request_count: u32,
    has_non_message_item: bool,
    tool_intervals: Vec<(i64, i64)>,
}

fn parse_row_ts_ms(row: &serde_json::Value) -> Option<i64> {
    row["timestamp"]
        .as_str()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.timestamp_millis())
}

fn parse_unix_sec_ms(value: &serde_json::Value) -> Option<i64> {
    value.as_i64().and_then(|sec| sec.checked_mul(1_000))
}

fn is_sane_speed(output_tokens: u64, generation_ms: u64) -> bool {
    output_tokens > 0
        && generation_ms >= MIN_SPEED_DURATION_MS
        && (output_tokens as u128) * 1_000 <= (generation_ms as u128) * (MAX_REASONABLE_TPS as u128)
}

fn merge_interval_ms(intervals: &[(i64, i64)], window_start: i64, window_end: i64) -> u64 {
    if window_end <= window_start || intervals.is_empty() {
        return 0;
    }
    let mut clipped: Vec<(i64, i64)> = intervals
        .iter()
        .filter_map(|&(s, e)| {
            let cs = s.max(window_start);
            let ce = e.min(window_end);
            (ce > cs).then_some((cs, ce))
        })
        .collect();
    if clipped.is_empty() {
        return 0;
    }
    clipped.sort_unstable_by_key(|&(s, _)| s);
    let mut total: u64 = 0;
    let (mut cur_s, mut cur_e) = clipped[0];
    for &(s, e) in &clipped[1..] {
        if s <= cur_e {
            cur_e = cur_e.max(e);
        } else {
            total = total.saturating_add((cur_e - cur_s) as u64);
            cur_s = s;
            cur_e = e;
        }
    }
    total.saturating_add((cur_e - cur_s) as u64)
}

fn record_tool_interval(turn: &mut MeasuredTurn, payload: &serde_json::Value) {
    let item_type = payload["item"]["type"].as_str();
    if !matches!(item_type, Some("CommandExecution" | "McpToolCall")) {
        return;
    }
    if let (Some(start), Some(end)) = (
        payload["started_at_ms"].as_i64(),
        payload["completed_at_ms"].as_i64(),
    ) {
        if end > start {
            turn.tool_intervals.push((start, end));
            return;
        }
    }
    if let Some(end) = payload["completed_at_ms"].as_i64() {
        let secs = payload["item"]["duration"]["secs"].as_u64().unwrap_or(0);
        let nanos = payload["item"]["duration"]["nanos"].as_u64().unwrap_or(0);
        let dur_ms = secs.saturating_mul(1_000).saturating_add(nanos / 1_000_000);
        if dur_ms > 0 {
            turn.tool_intervals
                .push((end.saturating_sub(dur_ms as i64), end));
        }
    }
}

fn completed_speed(row: &serde_json::Value, turn: &MeasuredTurn) -> Option<OutputSpeed> {
    let payload = &row["payload"];
    if turn.invalid || turn.id.as_deref()? != payload["turn_id"].as_str()? {
        return None;
    }
    let output_tokens = turn.output_tokens.filter(|tokens| *tokens > 0)?;
    let duration_ms = payload["duration_ms"].as_u64()?;
    let ttft_ms = payload["time_to_first_token_ms"].as_u64();
    let completed_at_ms =
        parse_row_ts_ms(row).or_else(|| parse_unix_sec_ms(&payload["completed_at"]))?;

    if turn.request_count == 1 && !turn.has_non_message_item {
        if let Some(ttft) = ttft_ms {
            let generation_ms = duration_ms.checked_sub(ttft)?;
            if is_sane_speed(output_tokens, generation_ms) {
                return Some(OutputSpeed {
                    output_tokens,
                    generation_ms,
                    completed_at_ms,
                    kind: "decode",
                    request_count: Some(1),
                    ttft_ms: Some(ttft),
                });
            }
            return None;
        }
    }

    let window_start = turn
        .started_at_ms
        .or_else(|| parse_unix_sec_ms(&payload["started_at"]))
        .unwrap_or_else(|| completed_at_ms.saturating_sub(duration_ms as i64));
    let tool_ms = merge_interval_ms(&turn.tool_intervals, window_start, completed_at_ms);
    let generation_ms = duration_ms
        .saturating_sub(ttft_ms.unwrap_or(0))
        .saturating_sub(tool_ms);
    if !is_sane_speed(output_tokens, generation_ms) {
        return None;
    }
    Some(OutputSpeed {
        output_tokens,
        generation_ms,
        completed_at_ms,
        kind: "turn_est",
        request_count: (turn.request_count > 0).then_some(turn.request_count),
        ttft_ms,
    })
}

fn live_turn_speed(turn: &MeasuredTurn) -> Option<OutputSpeed> {
    if turn.invalid {
        return None;
    }
    let output_tokens = turn.output_tokens.filter(|tokens| *tokens > 0)?;
    let start_ms = turn.started_at_ms?;
    let last_usage_ms = turn.last_usage_at_ms?;
    if last_usage_ms <= start_ms {
        return None;
    }
    let elapsed_ms = (last_usage_ms - start_ms) as u64;
    let tool_ms = merge_interval_ms(&turn.tool_intervals, start_ms, last_usage_ms);
    let generation_ms = elapsed_ms.saturating_sub(tool_ms);
    if !is_sane_speed(output_tokens, generation_ms) {
        return None;
    }
    Some(OutputSpeed {
        output_tokens,
        generation_ms,
        completed_at_ms: last_usage_ms,
        kind: "live_turn_est",
        request_count: (turn.request_count > 0).then_some(turn.request_count),
        ttft_ms: None,
    })
}

fn observe_turns(tail: &[u8]) -> TurnObservation {
    // Own the turn ID because each JSON row is dropped before the next one.
    let mut turn: Option<MeasuredTurn> = None;
    let mut observation = TurnObservation::default();
    let mut previous_usage = None;
    let mut turn_base_output: Option<u64> = None;
    let mut saw_turn_usage_record = false;
    let mut last_terminal_end = None;
    let mut offset = 0usize;
    for line in tail.split(|b| *b == b'\n') {
        let line_end = offset.saturating_add(line.len());
        offset = line_end.saturating_add(1);
        let Ok(row) = serde_json::from_slice::<serde_json::Value>(line) else {
            if !line.iter().all(u8::is_ascii_whitespace) {
                if let Some(turn) = turn.as_mut() {
                    turn.invalid = true;
                }
            }
            continue;
        };
        let payload = &row["payload"];
        match (row["type"].as_str(), payload["type"].as_str()) {
            (Some("event_msg"), Some("task_started" | "turn_started")) => {
                observation.active = Some(true);
                last_terminal_end = None;
                turn_base_output = previous_usage.map(|usage: Usage| usage.output);
                saw_turn_usage_record = false;
                turn = Some(MeasuredTurn {
                    id: payload["turn_id"].as_str().map(str::to_owned),
                    invalid: false,
                    started_at_ms: parse_row_ts_ms(&row)
                        .or_else(|| parse_unix_sec_ms(&payload["started_at"])),
                    last_usage_at_ms: None,
                    output_tokens: None,
                    request_count: 0,
                    has_non_message_item: false,
                    tool_intervals: Vec::new(),
                });
            }
            (
                Some("event_msg"),
                Some("task_complete" | "turn_completed" | "task_aborted" | "turn_aborted"),
            ) => {
                observation.active = Some(false);
                last_terminal_end = Some(line_end);
                let completed = turn.take().and_then(|turn| {
                    if matches!(
                        payload["type"].as_str(),
                        Some("task_complete" | "turn_completed")
                    ) {
                        completed_speed(&row, &turn)
                    } else {
                        None
                    }
                });
                if let Some(speed) = completed {
                    observation.last_completed_speed = Some(speed);
                }
                observation.output_speed = completed;
                turn_base_output = None;
                saw_turn_usage_record = false;
            }
            (Some("token_usage_record"), _) => {
                if let Some(turn) = turn.as_mut() {
                    let record_turn_id = payload["turn_id"].as_str();
                    if turn.id.is_some()
                        && record_turn_id.is_some()
                        && turn.id.as_deref() != record_turn_id
                    {
                        continue;
                    }
                    if let Some(out) = payload["turn_token_usage"]["output_tokens"].as_u64() {
                        saw_turn_usage_record = true;
                        turn.output_tokens = Some(out);
                        turn.request_count = turn.request_count.saturating_add(1);
                        if let Some(ts) = parse_row_ts_ms(&row) {
                            turn.last_usage_at_ms = Some(ts);
                        }
                    }
                }
            }
            (Some("event_msg"), Some("token_count")) => {
                let info = &payload["info"];
                let Some(total) = Usage::read(&info["total_token_usage"]) else {
                    continue;
                };
                if previous_usage == Some(total) {
                    continue;
                }
                if let Some(turn) = turn.as_mut() {
                    if !saw_turn_usage_record {
                        let base = turn_base_output;
                        let last = Usage::read(&info["last_token_usage"]);
                        if turn.request_count == 0 {
                            let delta = base.map_or(Some(total.output), |prev_out| {
                                total.output.checked_sub(prev_out)
                            });
                            let matches_request = last.is_some_and(|last| {
                                delta == Some(last.output)
                                    && previous_usage.map_or(total.input == last.input, |prev| {
                                        total.input.checked_sub(prev.input) == Some(last.input)
                                    })
                            });
                            if matches_request {
                                turn.output_tokens = delta;
                                turn.request_count = 1;
                            } else if base.is_none() {
                                turn.invalid = true;
                            } else if let Some(d) = delta {
                                turn.output_tokens = Some(d);
                                turn.request_count = 1;
                            }
                        } else if let Some(base_out) = base {
                            if let Some(turn_out) = total.output.checked_sub(base_out) {
                                turn.output_tokens = Some(turn_out);
                                turn.request_count = turn.request_count.saturating_add(1);
                            }
                        }
                        if let Some(ts) = parse_row_ts_ms(&row) {
                            turn.last_usage_at_ms = Some(ts);
                        }
                    }
                } else {
                    // Unpaired usage after completion makes the last sample ambiguous.
                    observation.output_speed = None;
                }
                previous_usage = Some(total);
            }
            (Some("response_item"), Some(kind)) if !matches!(kind, "message" | "reasoning") => {
                if let Some(turn) = turn.as_mut() {
                    turn.has_non_message_item = true;
                }
            }
            (Some("event_msg"), Some("item_started" | "item_completed" | "context_compacted")) => {
                if let Some(turn) = turn.as_mut() {
                    if !matches!(
                        payload["item"]["type"].as_str(),
                        Some("AgentMessage" | "UserMessage" | "Reasoning" | "Plan")
                    ) {
                        turn.has_non_message_item = true;
                    }
                    if payload["type"].as_str() == Some("item_completed") {
                        record_tool_interval(turn, payload);
                    }
                }
            }
            _ => {}
        }
    }
    if observation.active == Some(true) {
        if let Some(active_turn) = turn.as_ref() {
            if let Some(live) = live_turn_speed(active_turn) {
                observation.output_speed = Some(live);
            }
        }
    }
    if observation.active == Some(false)
        && last_terminal_end.is_some_and(|end| tail.len().saturating_sub(end) > 8_192)
    {
        observation.active = None;
    }
    observation
}

#[cfg(test)]
pub(super) fn turn_active(tail: &[u8]) -> Option<bool> {
    observe_turns(tail).active
}

fn effective_modified_ms(file_modified_ms: u64, updated_at_secs: Option<i64>, now_ms: u64) -> u64 {
    let updated_ms = updated_at_secs
        .filter(|secs| *secs > 0)
        .and_then(|secs| u64::try_from(secs).ok())
        .and_then(|secs| secs.checked_mul(1_000))
        .map(|ms| ms.min(now_ms))
        .unwrap_or(0);
    file_modified_ms.max(updated_ms)
}

fn codex_home_and_db() -> Option<(PathBuf, PathBuf, PathBuf)> {
    let home = std::env::var_os("CODEX_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(|p| std::path::PathBuf::from(p).join(".codex"))
        })?;
    let root = home.join("sessions").canonicalize().ok()?;
    let db = home.join("state_5.sqlite");
    if !db.is_file() {
        return None;
    }
    Some((home, root, db))
}

pub(super) fn read_codex_speeds_for_sessions(
    targets: &HashSet<String>,
) -> HashMap<String, OutputSpeed> {
    let mut result = HashMap::new();
    if targets.is_empty() {
        return result;
    }
    let Some((_, root, db)) = codex_home_and_db() else {
        return result;
    };
    let Ok(conn) = Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return result;
    };
    let _ = conn.busy_timeout(std::time::Duration::from_millis(250));
    let Ok(mut stmt) = conn.prepare(
        "SELECT id,rollout_path FROM threads WHERE archived=0 ORDER BY updated_at DESC LIMIT 500",
    ) else {
        return result;
    };
    let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
    else {
        return result;
    };
    for (id, raw_path) in rows.flatten() {
        if result.len() >= targets.len() {
            break;
        }
        let Ok(session_id) = session_key("codex", id.as_bytes()) else {
            continue;
        };
        if !targets.contains(&session_id) {
            continue;
        }
        let path = match Path::new(&raw_path).canonicalize() {
            Ok(p) if p.starts_with(&root) && p.extension().is_some_and(|v| v == "jsonl") => p,
            _ => continue,
        };
        let Ok(metadata) = fs::metadata(&path) else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let Ok(modified_at) = metadata.modified() else {
            continue;
        };
        let Some(observation) = observe_file_tail(
            &path,
            TailFingerprint {
                file_len: metadata.len(),
                modified: modified_at,
                tail_limit: 2 * 1024 * 1024,
            },
        ) else {
            continue;
        };
        if let Some(speed) = observation
            .output_speed
            .filter(|speed| speed.kind != "live_turn_est")
            .or(observation.last_completed_speed)
        {
            result.insert(session_id, speed);
        }
    }
    result
}

pub(super) fn read_codex_activity(now: u64) -> Result<Vec<SessionActivity>, String> {
    let Some((home, root, db)) = codex_home_and_db() else {
        return Ok(Vec::new());
    };
    let conn = match Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        Ok(conn) => conn,
        Err(error) => return Err(error.to_string()),
    };
    conn.busy_timeout(std::time::Duration::from_millis(250))
        .map_err(|e| e.to_string())?;
    let thread_titles = codex_thread_titles(&home);
    let mut stmt = conn.prepare("SELECT id,rollout_path,title,model,updated_at FROM threads WHERE archived=0 ORDER BY updated_at DESC LIMIT 128").map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<i64>>(4)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut result = Vec::new();
    for (index, row) in rows.flatten().enumerate() {
        let (id, raw_path, display_name, model_id, updated_at) = row;
        let Ok(session_id) = session_key("codex", id.as_bytes()) else {
            continue;
        };
        let path = match Path::new(&raw_path).canonicalize() {
            Ok(p) if p.starts_with(&root) && p.extension().is_some_and(|v| v == "jsonl") => p,
            _ => continue,
        };
        let metadata = match fs::metadata(&path) {
            Ok(m) if m.is_file() => m,
            _ => continue,
        };
        let modified_at = match metadata.modified() {
            Ok(time) => time,
            Err(_) => continue,
        };
        let file_modified = match modified_at.duration_since(UNIX_EPOCH) {
            Ok(time) => time.as_millis() as u64,
            Err(_) => continue,
        };
        // Windows may leave rollout file mtime stale while the handle stays open;
        // state_5.sqlite updated_at reflects the latest turn accurately.
        let modified = effective_modified_ms(file_modified, updated_at, now);
        let age = now.saturating_sub(modified);
        let remembered = remembered_active(&session_id, now);
        let initial_recent_candidate = index < 6 && age <= 30 * 60_000;
        if modified > now.saturating_add(5_000)
            || (age > 90_000 && !remembered && !initial_recent_candidate)
        {
            continue;
        }
        let tail_limit = 2 * 1024 * 1024;
        let Some(observation) = observe_file_tail(
            &path,
            TailFingerprint {
                file_len: metadata.len(),
                modified: modified_at,
                tail_limit,
            },
        ) else {
            continue;
        };
        let explicit_active = if age > 20 * 60_000 {
            Some(false)
        } else {
            observation.active
        };
        let generating = is_generating(&session_id, explicit_active, modified, now);
        result.push(SessionActivity {
            tool_id: "codex",
            output_speed: observation.output_speed,
            session_id,
            state: if generating { "generating" } else { "recent" },
            observed_at_ms: modified,
            display_name: thread_titles
                .get(&id)
                .cloned()
                .or(display_name)
                .map(|name| name.chars().take(200).collect()),
            model_id: model_id.map(|name| name.chars().take(128).collect()),
        });
    }
    Ok(result)
}

#[cfg(test)]
mod output_speed_tests {
    use super::{observe_file_tail, observe_turns, TailFingerprint, CODEX_TURNS};
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    const BASE: &str = r#"{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":300,"output_tokens":500}}}}"#;
    const START: &str = r#"{"type":"event_msg","payload":{"type":"task_started","turn_id":"t1"}}"#;
    const USAGE: &str = r#"{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":1000,"output_tokens":620},"last_token_usage":{"input_tokens":700,"output_tokens":120,"reasoning_output_tokens":20}}}}"#;
    const END: &str = r#"{"timestamp":"2026-11-11T12:00:00Z","type":"event_msg","payload":{"type":"task_complete","turn_id":"t1","duration_ms":4100,"time_to_first_token_ms":1100}}"#;

    #[test]
    fn measures_one_request_and_deduplicates_repeated_usage() {
        let log = [BASE, START, USAGE, USAGE, END].join("\n");
        let speed = observe_turns(log.as_bytes()).output_speed.unwrap();
        assert_eq!(
            (speed.output_tokens, speed.generation_ms, speed.kind),
            (120, 3000, "decode")
        );
    }

    #[test]
    fn estimates_multi_tool_turn_with_merged_intervals() {
        let start = r#"{"timestamp":"2026-11-11T12:00:00Z","type":"event_msg","payload":{"type":"task_started","turn_id":"t1"}}"#;
        // Overlapping tool calls [1000..4000] and [2000..5000] -> merged 4000ms (NOT 6000ms)
        let tool1 = r#"{"timestamp":"2026-11-11T12:00:04Z","type":"event_msg","payload":{"type":"item_completed","started_at_ms":1794398401000,"completed_at_ms":1794398404000,"item":{"type":"CommandExecution"}}}"#;
        let tool2 = r#"{"timestamp":"2026-11-11T12:00:05Z","type":"event_msg","payload":{"type":"item_completed","started_at_ms":1794398402000,"completed_at_ms":1794398405000,"item":{"type":"McpToolCall"}}}"#;
        let usage = r#"{"timestamp":"2026-11-11T12:00:08Z","type":"token_usage_record","payload":{"turn_id":"t1","turn_token_usage":{"output_tokens":200}}}"#;
        let end = r#"{"timestamp":"2026-11-11T12:00:10Z","type":"event_msg","payload":{"type":"task_complete","turn_id":"t1","duration_ms":10000,"time_to_first_token_ms":1000}}"#;
        let log = [start, tool1, tool2, usage, end].join("\n");
        let speed = observe_turns(log.as_bytes()).output_speed.unwrap();
        assert_eq!(
            (speed.output_tokens, speed.generation_ms, speed.kind),
            (200, 5000, "turn_est")
        );
    }

    #[test]
    fn estimates_live_in_progress_codex_turn() {
        let start = r#"{"timestamp":"2026-11-11T12:00:00Z","type":"event_msg","payload":{"type":"task_started","turn_id":"t1"}}"#;
        let tool = r#"{"timestamp":"2026-11-11T12:00:03Z","type":"event_msg","payload":{"type":"item_completed","started_at_ms":1794398401000,"completed_at_ms":1794398403000,"item":{"type":"CommandExecution"}}}"#;
        let usage = r#"{"timestamp":"2026-11-11T12:00:06Z","type":"token_usage_record","payload":{"turn_id":"t1","turn_token_usage":{"output_tokens":160}}}"#;
        let log = [start, tool, usage].join("\n");
        let obs = observe_turns(log.as_bytes());
        assert_eq!(obs.active, Some(true));
        let speed = obs.output_speed.unwrap();
        assert_eq!(
            (speed.output_tokens, speed.generation_ms, speed.kind),
            (160, 4000, "live_turn_est")
        );
    }

    #[test]
    fn ambiguous_or_incomplete_turns_have_no_speed() {
        let second = r#"{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":1900,"output_tokens":650},"last_token_usage":{"input_tokens":900,"output_tokens":30}}}}"#;
        let invalid_duration = END.replace("4100", "1100");
        let different_turn = END.replace("t1", "t2");
        for rows in [
            vec![BASE, START, USAGE],
            vec![START, USAGE, END],
            vec![BASE, START, USAGE, END, second],
            vec![BASE, START, USAGE, &invalid_duration],
            vec![BASE, START, USAGE, &different_turn],
        ] {
            assert!(observe_turns(rows.join("\n").as_bytes())
                .output_speed
                .is_none());
        }
    }

    #[test]
    fn effective_modified_uses_newer_thread_updated_at_without_exceeding_now() {
        let now = 1_800_000_000_000u64;
        let stale_mtime = now - 40 * 60_000;
        let fresh_secs = ((now - 23 * 60_000) / 1_000) as i64;
        assert_eq!(
            super::effective_modified_ms(stale_mtime, Some(fresh_secs), now),
            (fresh_secs as u64) * 1_000
        );
        let future_secs = ((now + 60_000) / 1_000) as i64;
        assert_eq!(
            super::effective_modified_ms(stale_mtime, Some(future_secs), now),
            now
        );
        assert_eq!(
            super::effective_modified_ms(now - 5_000, Some(fresh_secs), now),
            now - 5_000
        );
    }

    #[test]
    fn preserves_last_completed_speed_when_later_turn_is_aborted_or_active() {
        let aborted = r#"{"timestamp":"2026-11-11T12:00:05Z","type":"event_msg","payload":{"type":"turn_aborted","turn_id":"t2"}}"#;
        let start2 = r#"{"timestamp":"2026-11-11T12:00:02Z","type":"event_msg","payload":{"type":"task_started","turn_id":"t2"}}"#;
        let log = [BASE, START, USAGE, END, start2, aborted].join("\n");
        let obs = observe_turns(log.as_bytes());
        assert!(obs.output_speed.is_none());
        let saved = obs.last_completed_speed.unwrap();
        assert_eq!(
            (saved.output_tokens, saved.generation_ms, saved.kind),
            (120, 3000, "decode")
        );
    }

    #[test]
    fn unchanged_tail_is_cached_and_appends_invalidate_it() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "tokenscope-codex-turn-{}-{unique}.jsonl",
            std::process::id()
        ));
        let started = b"{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_started\"}}\n";
        let completed = b"{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\"}}\n";
        fs::write(&path, started).unwrap();
        let meta = fs::metadata(&path).unwrap();
        let first = TailFingerprint {
            file_len: meta.len(),
            modified: meta.modified().unwrap(),
            tail_limit: 65_536,
        };
        assert_eq!(observe_file_tail(&path, first).unwrap().active, Some(true));
        assert!(CODEX_TURNS
            .get()
            .unwrap()
            .lock()
            .unwrap()
            .contains_key(&path));
        assert_eq!(observe_file_tail(&path, first).unwrap().active, Some(true));

        fs::write(&path, [started.as_slice(), completed.as_slice()].concat()).unwrap();
        let meta = fs::metadata(&path).unwrap();
        let changed = TailFingerprint {
            file_len: meta.len(),
            modified: meta.modified().unwrap(),
            tail_limit: 65_536,
        };
        assert_eq!(
            observe_file_tail(&path, changed).unwrap().active,
            Some(false)
        );
        let wider = TailFingerprint {
            tail_limit: 2 * 1024 * 1024,
            ..changed
        };
        assert_eq!(observe_file_tail(&path, wider).unwrap().active, Some(false));
        assert!(CODEX_TURNS.get().unwrap().lock().unwrap()[&path].fingerprint == wider);

        CODEX_TURNS.get().unwrap().lock().unwrap().remove(&path);
        fs::remove_file(path).unwrap();
    }
}
