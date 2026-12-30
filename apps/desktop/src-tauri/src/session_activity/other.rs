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
const CLAUDE_SPEED_TAIL_BYTES: u64 = 256 * 1024;
const CLAUDE_SPEED_MIN_MS: u64 = 200;
const CLAUDE_SPEED_MAX_MS: u64 = 15 * 60_000;
const CLAUDE_TTFT_MAX_MS: u64 = 5 * 60_000;
const CLAUDE_SPEED_MAX_TPS: u64 = 5_000;
const PI_SEED_MAX_AGE_MS: u64 = 30 * 60_000;
const PI_SEED_MAX_FILES: usize = 4;
const DSH_MAX_DECOMPRESSED_BYTES: u64 = 64 * 1024 * 1024;
const DSH_MAX_LINE_BYTES: usize = 16 * 1024 * 1024;
const OTHER_ACTIVITY_RETENTION_MS: u64 = 30 * 60_000;
static PI_SPEED_SEEDED: AtomicBool = AtomicBool::new(false);
static CLAUDE_SPEED_SEEDED: AtomicBool = AtomicBool::new(false);
static DSH_SPEED_SEEDED: AtomicBool = AtomicBool::new(false);

fn parse_dsh_generation(name: &str) -> Option<(u32, bool)> {
    let (stem, compressed) = if let Some(stem) = name.strip_suffix(".jsonl.zstd") {
        (stem, true)
    } else {
        (name.strip_suffix(".jsonl")?, false)
    };
    if stem == "session" {
        return Some((0, compressed));
    }
    let digits = stem.strip_prefix("session.v")?;
    if digits.is_empty() || digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let generation = digits.parse::<u32>().ok()?;
    (generation > 0).then_some((generation, compressed))
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

fn dsh_json_time(value: Option<&serde_json::Value>) -> Option<i64> {
    let value = value?;
    value
        .as_i64()
        .or_else(|| value.as_u64().and_then(|n| i64::try_from(n).ok()))
        .filter(|t| *t >= 0)
}

fn dsh_bounded_line<R: BufRead>(reader: &mut R) -> Option<(Vec<u8>, bool)> {
    let mut output = Vec::new();
    loop {
        let chunk = reader.fill_buf().ok()?;
        if chunk.is_empty() {
            return if output.is_empty() {
                None
            } else {
                Some((output, false))
            };
        }
        let until = chunk
            .iter()
            .position(|&b| b == b'\n')
            .map_or(chunk.len(), |idx| idx + 1);
        if output
            .len()
            .checked_add(until)
            .is_none_or(|len| len > DSH_MAX_LINE_BYTES)
        {
            return None;
        }
        let complete = chunk[until - 1] == b'\n';
        output.extend_from_slice(&chunk[..until]);
        reader.consume(until);
        if complete {
            return Some((output, true));
        }
    }
}

struct DshSessionSnapshot {
    session_id: String,
    active: Option<bool>,
    output_speed: Option<OutputSpeed>,
}

fn dsh_speed_from_event(
    data: &serde_json::Value,
    event_time: Option<i64>,
    last_step_start_ms: Option<i64>,
) -> Option<OutputSpeed> {
    let output_tokens = data
        .get("usage")
        .and_then(|u| u.get("outputTokens"))
        .and_then(serde_json::Value::as_u64)
        .filter(|&v| v > 0)?;
    if let Some(stream) = data.get("stream").and_then(serde_json::Value::as_array) {
        let mut first_ms: Option<i64> = None;
        let mut last_ms: Option<i64> = None;
        for item in stream {
            let item_start =
                dsh_json_time(item.get("time")).or_else(|| dsh_json_time(item.get("time0")));
            let Some(start) = item_start else {
                continue;
            };
            let item_end = if item.get("time").is_some() {
                start
            } else if let Some(deltas) = item.get("dt").and_then(serde_json::Value::as_array) {
                let sum: i64 = deltas
                    .iter()
                    .filter_map(|v| v.as_i64().filter(|&d| d >= 0))
                    .fold(0i64, i64::saturating_add);
                start.saturating_add(sum)
            } else {
                start
            };
            first_ms = Some(first_ms.map_or(start, |cur| cur.min(start)));
            last_ms = Some(last_ms.map_or(item_end, |cur| cur.max(item_end)));
        }
        if let (Some(first), Some(last)) = (first_ms, last_ms) {
            if let Some(generation_ms) = last.checked_sub(first).and_then(|d| u64::try_from(d).ok())
            {
                if claude_sane_speed(output_tokens, generation_ms, CLAUDE_SPEED_MAX_MS) {
                    let ttft_ms = last_step_start_ms.and_then(|step_start| {
                        let wait = u64::try_from(first.checked_sub(step_start)?).ok()?;
                        (wait <= CLAUDE_TTFT_MAX_MS).then_some(wait)
                    });
                    return Some(OutputSpeed {
                        output_tokens,
                        generation_ms,
                        completed_at_ms: last,
                        kind: "dsh_decode",
                        request_count: Some(1),
                        ttft_ms,
                    });
                }
            }
        }
    }
    let step_start = last_step_start_ms?;
    let completed = event_time?;
    let total_ms = u64::try_from(completed.checked_sub(step_start)?).ok()?;
    if !claude_sane_speed(output_tokens, total_ms, CLAUDE_TTFT_MAX_MS) {
        return None;
    }
    Some(OutputSpeed {
        output_tokens,
        generation_ms: total_ms,
        completed_at_ms: completed,
        kind: "request_est",
        request_count: Some(1),
        ttft_ms: None,
    })
}

fn parse_dsh_session_snapshot<R: Read>(raw_reader: R) -> Option<DshSessionSnapshot> {
    let mut reader = BufReader::new(raw_reader.take(DSH_MAX_DECOMPRESSED_BYTES));
    let (header_line, complete) = dsh_bounded_line(&mut reader)?;
    if !complete {
        return None;
    }
    let header: serde_json::Value = serde_json::from_slice(&header_line).ok()?;
    if header.get("type")?.as_str()? != "session" {
        return None;
    }
    let id = header.get("id")?.as_str()?;
    if id.is_empty() || id.len() > 200 || id.chars().any(char::is_control) {
        return None;
    }
    let session_id = session_key("deepseek-harness", id.as_bytes()).ok()?;
    let mut own_started = !header
        .get("isSeeded")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
        || header.get("seedLength").is_some();
    let seed_length = header
        .get("seedLength")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let mut last_step_start_ms: Option<i64> = None;
    let mut active: Option<bool> = None;
    let mut output_speed: Option<OutputSpeed> = None;

    while let Some((line, complete)) = dsh_bounded_line(&mut reader) {
        if !complete {
            break;
        }
        if !contains_bytes(&line, b"\"turn/")
            && !contains_bytes(&line, b"\"step/start\"")
            && !contains_bytes(&line, b"\"assistant/")
            && !contains_bytes(&line, b"\"tool/")
            && !contains_bytes(&line, b"\"user/message\"")
            && !contains_bytes(&line, b"\"session/end-seed\"")
        {
            continue;
        }
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(&line) else {
            continue;
        };
        let Some(event_type) = value.get("type").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let data = value.get("data").unwrap_or(&serde_json::Value::Null);
        if event_type == "session/end-seed" {
            if data.get("inherited").and_then(serde_json::Value::as_bool) == Some(true) {
                own_started = true;
                output_speed = None;
                last_step_start_ms = None;
            }
            continue;
        }
        let seq = value
            .get("seq")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(u64::MAX);
        if !own_started || seq < seed_length {
            continue;
        }
        let event_time = dsh_json_time(value.get("time"));
        match event_type {
            "turn/start" | "step/start" => {
                active = Some(true);
                if event_time.is_some() {
                    last_step_start_ms = event_time;
                }
            }
            "user/message" | "tool/call" | "tool/result" => {
                active = Some(true);
                if event_type == "user/message" && last_step_start_ms.is_none() {
                    last_step_start_ms = event_time;
                }
            }
            "assistant/message" | "assistant/attempt" => {
                active = Some(true);
                if let Some(speed) = dsh_speed_from_event(data, event_time, last_step_start_ms) {
                    output_speed = Some(speed);
                }
            }
            "turn/end" => {
                active = Some(false);
            }
            _ => {}
        }
    }

    Some(DshSessionSnapshot {
        session_id,
        active,
        output_speed,
    })
}

fn read_dsh_session_snapshot(path: &Path, compressed: bool) -> Option<DshSessionSnapshot> {
    let file = File::open(path).ok()?;
    if compressed {
        let decoder = zstd::stream::read::Decoder::new(file).ok()?;
        parse_dsh_session_snapshot(decoder)
    } else {
        parse_dsh_session_snapshot(file)
    }
}

fn collect_latest_dsh_files(
    root: &Path,
    min_modified_ms: Option<u64>,
    out: &mut Vec<(u64, std::path::PathBuf, bool)>,
) {
    let Ok(projects) = fs::read_dir(root) else {
        return;
    };
    for project_entry in projects.flatten() {
        let Ok(project_type) = project_entry.file_type() else {
            continue;
        };
        if project_type.is_symlink() || !project_type.is_dir() {
            continue;
        }
        let Ok(sessions) = fs::read_dir(project_entry.path()) else {
            continue;
        };
        for session_entry in sessions.flatten() {
            let Ok(session_type) = session_entry.file_type() else {
                continue;
            };
            if session_type.is_symlink() || !session_type.is_dir() {
                continue;
            }
            let Ok(files) = fs::read_dir(session_entry.path()) else {
                continue;
            };
            let mut best: Option<(u32, u64, std::path::PathBuf, bool)> = None;
            for file_entry in files.flatten() {
                let Ok(file_type) = file_entry.file_type() else {
                    continue;
                };
                if file_type.is_symlink() || !file_type.is_file() {
                    continue;
                }
                let Some(name) = file_entry.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                let Some((generation, compressed)) = parse_dsh_generation(&name) else {
                    continue;
                };
                let modified = file_entry
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                if best
                    .as_ref()
                    .is_none_or(|(prev_gen, _, _, _)| generation > *prev_gen)
                {
                    best = Some((generation, modified, file_entry.path(), compressed));
                }
            }
            if let Some((_, modified, path, compressed)) = best {
                if min_modified_ms.is_none_or(|limit| modified >= limit) {
                    out.push((modified, path, compressed));
                }
            }
        }
    }
}

fn seed_recent_dsh_speeds(now: u64) {
    if DSH_SPEED_SEEDED.swap(true, Ordering::AcqRel) {
        return;
    }
    let Some(home) = tool_home("DSH_HOME", ".dsh") else {
        return;
    };
    let root = home.join("sessions");
    if !root.is_dir() {
        return;
    }
    let mut candidates = Vec::new();
    collect_latest_dsh_files(
        &root,
        Some(now.saturating_sub(PI_SEED_MAX_AGE_MS)),
        &mut candidates,
    );
    candidates.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    candidates.truncate(PI_SEED_MAX_FILES);
    if candidates.is_empty() {
        return;
    }
    let states = OTHER_ACTIVITY.get_or_init(|| Mutex::new(HashMap::new()));
    let Ok(mut states) = states.lock() else {
        return;
    };
    for (modified, path, compressed) in candidates {
        let Some(snap) = read_dsh_session_snapshot(&path, compressed) else {
            continue;
        };
        let Some(speed) = snap.output_speed else {
            continue;
        };
        if states.contains_key(&snap.session_id) {
            continue;
        }
        let explicit_active = if now.saturating_sub(modified) > 20 * 60_000 {
            Some(false)
        } else {
            snap.active
        };
        let generating = is_generating(&snap.session_id, explicit_active, modified, now);
        states.insert(
            snap.session_id.clone(),
            SessionActivity {
                tool_id: "deepseek-harness",
                session_id: snap.session_id,
                state: if generating { "generating" } else { "recent" },
                observed_at_ms: modified,
                display_name: None,
                model_id: None,
                output_speed: Some(speed),
            },
        );
    }
}

fn parse_rfc3339_ms(value: &serde_json::Value) -> Option<i64> {
    value
        .as_str()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.timestamp_millis())
}

struct ClaudeMsgGroup {
    order: usize,
    trigger_ts: Option<i64>,
    first_ts: i64,
    last_ts: i64,
    first_row_dur_ms: Option<u64>,
    output_tokens: u64,
    has_stop_reason: bool,
}

fn claude_sane_speed(output_tokens: u64, duration_ms: u64, max_ms: u64) -> bool {
    output_tokens > 0
        && duration_ms >= CLAUDE_SPEED_MIN_MS
        && duration_ms <= max_ms
        && (output_tokens as u128) * 1_000 <= (duration_ms as u128) * (CLAUDE_SPEED_MAX_TPS as u128)
}

fn parse_claude_speed_from_tail(tail: &[u8], truncated: bool) -> Option<OutputSpeed> {
    let body = if truncated {
        let pos = tail.iter().position(|b| *b == b'\n')?;
        &tail[pos + 1..]
    } else {
        tail
    };
    let mut last_user_ts: Option<i64> = None;
    let mut groups: HashMap<String, ClaudeMsgGroup> = HashMap::new();
    let mut next_order = 0usize;
    for line in body.split(|b| *b == b'\n') {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let Ok(row) = serde_json::from_slice::<serde_json::Value>(line) else {
            continue;
        };
        let Some(row_type) = row["type"].as_str() else {
            continue;
        };
        match row_type {
            "user" => {
                if let Some(ts) = parse_rfc3339_ms(&row["timestamp"]) {
                    last_user_ts = Some(ts);
                }
            }
            "assistant" => {
                let Some(ts) = parse_rfc3339_ms(&row["timestamp"]) else {
                    continue;
                };
                let msg = &row["message"];
                let Some(msg_id) = msg["id"].as_str().filter(|s| !s.is_empty()) else {
                    continue;
                };
                let row_output = msg["usage"]["output_tokens"].as_u64().unwrap_or(0);
                let row_has_stop = msg["stop_reason"].as_str().is_some_and(|s| !s.is_empty());
                let row_dur_ms = row["thinkingDurationMs"]
                    .as_u64()
                    .or_else(|| row["toolInputStreamMs"].as_u64())
                    .filter(|d| *d > 0 && *d <= CLAUDE_SPEED_MAX_MS);
                if let Some(group) = groups.get_mut(msg_id) {
                    if ts < group.first_ts {
                        group.first_ts = ts;
                        group.first_row_dur_ms = row_dur_ms;
                    }
                    if ts > group.last_ts {
                        group.last_ts = ts;
                    }
                    if row_output > group.output_tokens {
                        group.output_tokens = row_output;
                    }
                    group.has_stop_reason |= row_has_stop;
                } else {
                    groups.insert(
                        msg_id.to_owned(),
                        ClaudeMsgGroup {
                            order: next_order,
                            trigger_ts: last_user_ts,
                            first_ts: ts,
                            last_ts: ts,
                            first_row_dur_ms: row_dur_ms,
                            output_tokens: row_output,
                            has_stop_reason: row_has_stop,
                        },
                    );
                    next_order += 1;
                }
            }
            _ => continue,
        }
    }

    let mut best: Option<((i64, usize), OutputSpeed)> = None;
    for group in groups.into_values() {
        if !group.has_stop_reason || group.output_tokens == 0 {
            continue;
        }
        let speed = group
            .first_row_dur_ms
            .and_then(|dur_ms| {
                let first_start = group.first_ts.checked_sub(i64::try_from(dur_ms).ok()?)?;
                let generation_ms = u64::try_from(group.last_ts.checked_sub(first_start)?).ok()?;
                if !claude_sane_speed(group.output_tokens, generation_ms, CLAUDE_SPEED_MAX_MS) {
                    return None;
                }
                let ttft_ms = group.trigger_ts.and_then(|trigger| {
                    let wait = u64::try_from(first_start.checked_sub(trigger)?).ok()?;
                    (wait <= CLAUDE_TTFT_MAX_MS).then_some(wait)
                });
                Some(OutputSpeed {
                    output_tokens: group.output_tokens,
                    generation_ms,
                    completed_at_ms: group.last_ts,
                    kind: "claude_decode",
                    request_count: Some(1),
                    ttft_ms,
                })
            })
            .or_else(|| {
                let trigger = group.trigger_ts?;
                let total_ms = u64::try_from(group.last_ts.checked_sub(trigger)?).ok()?;
                if !claude_sane_speed(group.output_tokens, total_ms, CLAUDE_TTFT_MAX_MS) {
                    return None;
                }
                Some(OutputSpeed {
                    output_tokens: group.output_tokens,
                    generation_ms: total_ms,
                    completed_at_ms: group.last_ts,
                    kind: "request_est",
                    request_count: Some(1),
                    ttft_ms: None,
                })
            });
        if let Some(speed) = speed {
            let rank = (group.last_ts, group.order);
            if best.as_ref().is_none_or(|(prev, _)| rank > *prev) {
                best = Some((rank, speed));
            }
        }
    }
    best.map(|(_, speed)| speed)
}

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
            || (output_tokens as u128) * 1_000
                > (generation_ms as u128) * (PI_SPEED_MAX_TPS as u128)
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
            ttft_ms: None,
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

fn read_claude_speed(path: &Path) -> Option<OutputSpeed> {
    let (buf, truncated) = read_tail_bytes(path, CLAUDE_SPEED_TAIL_BYTES)?;
    parse_claude_speed_from_tail(&buf, truncated)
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

fn seed_recent_claude_speeds(now: u64) {
    if CLAUDE_SPEED_SEEDED.swap(true, Ordering::AcqRel) {
        return;
    }
    let Some(home) = tool_home("CLAUDE_CONFIG_DIR", ".claude") else {
        return;
    };
    let root = home.join("projects");
    if !root.is_dir() {
        return;
    }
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
        let Some(relative) = path.strip_prefix(&root).ok().and_then(|p| p.to_str()) else {
            continue;
        };
        let Ok(session_id) = session_key("claude", relative.as_bytes()) else {
            continue;
        };
        if states.contains_key(&session_id) {
            continue;
        }
        let Some(speed) = read_claude_speed(&path) else {
            continue;
        };
        let explicit_active = if now.saturating_sub(modified) > 20 * 60_000 {
            Some(false)
        } else {
            read_jsonl_active("claude", &path)
        };
        let generating = is_generating(&session_id, explicit_active, modified, now);
        states.insert(
            session_id.clone(),
            SessionActivity {
                tool_id: "claude",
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
    let modified_ms = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|dur| dur.as_millis() as u64)
        .unwrap_or(now);
    let (session_id, output_speed, explicit_active) = match *tool_id {
        "claude" => {
            if source_path.extension().is_none_or(|e| e != "jsonl") {
                return None;
            }
            let relative = source_path.strip_prefix(root).ok()?.to_str()?;
            let session_id = session_key("claude", relative.as_bytes()).ok()?;
            (
                session_id,
                read_claude_speed(&source_path),
                read_jsonl_active("claude", &source_path),
            )
        }
        "pi" => {
            if source_path.extension().is_none_or(|e| e != "jsonl") {
                return None;
            }
            let session_id = jsonl_session_id("pi", &source_path)?;
            (
                session_id,
                read_pi_speed(&source_path),
                read_jsonl_active("pi", &source_path),
            )
        }
        "deepseek-harness" => {
            let file_name = source_path.file_name().and_then(|n| n.to_str())?;
            let (_, compressed) = parse_dsh_generation(file_name)?;
            let snap = read_dsh_session_snapshot(&source_path, compressed)?;
            (snap.session_id, snap.output_speed, snap.active)
        }
        _ => return None,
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

const MAX_AG_PROTO_BYTES: usize = 256 * 1024;
const AG_SPEED_MIN_MS: u64 = 1_000;
const AG_SPEED_MAX_TPS: u64 = 2_000;

fn ag_varint(data: &[u8], pos: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    for i in 0..10 {
        let byte = *data.get(*pos)?;
        *pos += 1;
        if i == 9 && byte > 1 {
            return None;
        }
        value |= u64::from(byte & 0x7f) << (i * 7);
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

fn ag_proto_bytes(data: &[u8], requested: u64) -> Option<&[u8]> {
    let mut pos = 0;
    while pos < data.len() {
        let tag = ag_varint(data, &mut pos)?;
        let field = tag >> 3;
        if field == 0 {
            return None;
        }
        match tag & 7 {
            0 => {
                ag_varint(data, &mut pos)?;
            }
            1 => pos = pos.checked_add(8)?,
            2 => {
                let len = usize::try_from(ag_varint(data, &mut pos)?).ok()?;
                let end = pos.checked_add(len)?;
                let slice = data.get(pos..end)?;
                if field == requested {
                    return Some(slice);
                }
                pos = end;
            }
            5 => pos = pos.checked_add(4)?,
            _ => return None,
        }
        if pos > data.len() {
            return None;
        }
    }
    None
}

fn ag_proto_varint(data: &[u8], requested: u64) -> Option<u64> {
    let mut pos = 0;
    while pos < data.len() {
        let tag = ag_varint(data, &mut pos)?;
        let field = tag >> 3;
        if field == 0 {
            return None;
        }
        match tag & 7 {
            0 => {
                let value = ag_varint(data, &mut pos)?;
                if field == requested {
                    return Some(value);
                }
            }
            1 => pos = pos.checked_add(8)?,
            2 => {
                let len = usize::try_from(ag_varint(data, &mut pos)?).ok()?;
                pos = pos.checked_add(len)?;
            }
            5 => pos = pos.checked_add(4)?,
            _ => return None,
        }
        if pos > data.len() {
            return None;
        }
    }
    None
}

fn ag_timestamp_ms(data: &[u8]) -> Option<i64> {
    let secs = i64::try_from(ag_proto_varint(data, 1)?).ok()?;
    if secs < 1_600_000_000 {
        return None;
    }
    let nanos = ag_proto_varint(data, 2).unwrap_or(0);
    if nanos >= 1_000_000_000 {
        return None;
    }
    secs.checked_mul(1_000)?
        .checked_add(i64::try_from(nanos / 1_000_000).ok()?)
}

fn parse_antigravity_step_sample(metadata: &[u8]) -> Option<(Option<u64>, OutputSpeed)> {
    if metadata.is_empty() || metadata.len() > MAX_AG_PROTO_BYTES {
        return None;
    }
    let started_ms = ag_proto_bytes(metadata, 1).and_then(ag_timestamp_ms);
    let first_token_ms = ag_proto_bytes(metadata, 6).and_then(ag_timestamp_ms)?;
    let completed_ms = ag_proto_bytes(metadata, 7)
        .and_then(ag_timestamp_ms)
        .or_else(|| ag_proto_bytes(metadata, 8).and_then(ag_timestamp_ms))
        .or_else(|| ag_proto_bytes(metadata, 32).and_then(ag_timestamp_ms))?;
    if completed_ms <= first_token_ms {
        return None;
    }
    let generation_ms = u64::try_from(completed_ms - first_token_ms).ok()?;
    let usage = ag_proto_bytes(metadata, 9)?;
    let output_tokens = ag_proto_varint(usage, 3).filter(|v| *v > 0)?;
    if let (Some(reasoning), Some(visible)) =
        (ag_proto_varint(usage, 9), ag_proto_varint(usage, 10))
    {
        if reasoning.checked_add(visible) != Some(output_tokens) {
            return None;
        }
    }
    if generation_ms < AG_SPEED_MIN_MS
        || (output_tokens as u128) * 1_000 > (generation_ms as u128) * (AG_SPEED_MAX_TPS as u128)
    {
        return None;
    }
    let ttft_ms = started_ms
        .filter(|start| first_token_ms >= *start)
        .and_then(|start| u64::try_from(first_token_ms - start).ok());
    let model_enum = ag_proto_varint(metadata, 11);
    Some((
        model_enum,
        OutputSpeed {
            output_tokens,
            generation_ms,
            completed_at_ms: completed_ms,
            kind: "ag_decode",
            request_count: Some(1),
            ttft_ms,
        },
    ))
}

#[cfg(test)]
fn parse_antigravity_step_speed(metadata: &[u8]) -> Option<OutputSpeed> {
    parse_antigravity_step_sample(metadata).map(|(_, speed)| speed)
}

fn aggregate_antigravity_speeds(samples: &[(Option<u64>, OutputSpeed)]) -> Option<OutputSpeed> {
    let latest_model = samples.iter().find_map(|(model, _)| *model);
    let same_model: Vec<OutputSpeed> = samples
        .iter()
        .filter(|(model, _)| match (latest_model, *model) {
            (Some(target), Some(current)) => current == target,
            _ => true,
        })
        .map(|(_, speed)| *speed)
        .collect();
    if same_model.is_empty() {
        return None;
    }
    let latest_completed_at_ms = same_model
        .iter()
        .map(|s| s.completed_at_ms)
        .max()
        .unwrap_or(same_model[0].completed_at_ms);

    // Filter out steps whose first-token timestamp was delayed by server-side
    // tool-call buffering (inflated TTFT shrinks the measured decode window and
    // artificially spikes output tokens/sec).
    let mut ttfts: Vec<u64> = same_model.iter().filter_map(|s| s.ttft_ms).collect();
    let mut used = if ttfts.len() >= 3 {
        ttfts.sort_unstable();
        let med_ttft = ttfts[(ttfts.len() - 1) / 2];
        let ttft_limit = (med_ttft.saturating_mul(3) / 2).max(med_ttft.saturating_add(2_000));
        let unbuffered: Vec<OutputSpeed> = same_model
            .iter()
            .copied()
            .filter(|s| s.ttft_ms.is_none_or(|t| t <= ttft_limit))
            .collect();
        if unbuffered.len() >= 3 {
            unbuffered
        } else {
            same_model
        }
    } else {
        same_model
    };

    used.sort_unstable_by(|a, b| {
        let lhs = (a.output_tokens as u128).saturating_mul(b.generation_ms as u128);
        let rhs = (b.output_tokens as u128).saturating_mul(a.generation_ms as u128);
        lhs.cmp(&rhs)
    });
    let mut median = used[(used.len() - 1) / 2];
    median.completed_at_ms = latest_completed_at_ms;
    median.request_count = Some(used.len() as u32);
    Some(median)
}

fn read_antigravity_speed(summary_db: &Path, conversation_id: &str) -> Option<OutputSpeed> {
    if !(8..=128).contains(&conversation_id.len())
        || !conversation_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    let conv_db = summary_db
        .parent()?
        .join("conversations")
        .join(format!("{conversation_id}.db"));
    let meta = fs::symlink_metadata(&conv_db).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return None;
    }
    let conn = Connection::open_with_flags(
        conv_db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    conn.busy_timeout(std::time::Duration::from_millis(100))
        .ok()?;
    let mut stmt = conn
        .prepare("SELECT metadata FROM steps WHERE step_type=15 AND metadata IS NOT NULL ORDER BY idx DESC LIMIT 40")
        .ok()?;
    let mut rows = stmt.query([]).ok()?;
    let mut samples = Vec::new();
    while let Ok(Some(row)) = rows.next() {
        if let Ok(blob) = row.get::<_, Vec<u8>>(0) {
            if let Some(sample) = parse_antigravity_step_sample(&blob) {
                samples.push(sample);
            }
        }
    }
    aggregate_antigravity_speeds(&samples)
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
                    let output_speed = read_antigravity_speed(db, &id);
                    Some(SessionActivity {
                        tool_id: "antigravity",
                        session_id,
                        state: "generating",
                        observed_at_ms: now,
                        display_name,
                        model_id: None,
                        output_speed,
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

fn collect_pi_jsonl_for_backfill(
    root: &Path,
    targets: &std::collections::HashSet<String>,
    remaining: &mut usize,
    out: &mut Vec<(String, OutputSpeed)>,
) {
    if *remaining == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        if *remaining == 0 {
            break;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        if file_type.is_dir() {
            collect_pi_jsonl_for_backfill(&path, targets, remaining, out);
        } else if file_type.is_file() && path.extension().is_some_and(|ext| ext == "jsonl") {
            let Some(session_id) = jsonl_session_id("pi", &path) else {
                continue;
            };
            if !targets.contains(&session_id) {
                continue;
            }
            if let Some(speed) = read_pi_speed(&path) {
                out.push((session_id, speed));
                *remaining = remaining.saturating_sub(1);
            }
        }
    }
}

fn collect_claude_jsonl_for_backfill(
    base_root: &Path,
    dir: &Path,
    targets: &std::collections::HashSet<String>,
    remaining: &mut usize,
    out: &mut Vec<(String, OutputSpeed)>,
) {
    if *remaining == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if *remaining == 0 {
            break;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        if file_type.is_dir() {
            collect_claude_jsonl_for_backfill(base_root, &path, targets, remaining, out);
        } else if file_type.is_file() && path.extension().is_some_and(|ext| ext == "jsonl") {
            let Some(relative) = path.strip_prefix(base_root).ok().and_then(|p| p.to_str()) else {
                continue;
            };
            let Ok(session_id) = session_key("claude", relative.as_bytes()) else {
                continue;
            };
            if !targets.contains(&session_id) {
                continue;
            }
            if let Some(speed) = read_claude_speed(&path) {
                out.push((session_id, speed));
                *remaining = remaining.saturating_sub(1);
            }
        }
    }
}

pub(super) fn read_other_speeds_for_sessions(
    claude_targets: &std::collections::HashSet<String>,
    dsh_targets: &std::collections::HashSet<String>,
    ag_targets: &std::collections::HashSet<String>,
    pi_targets: &std::collections::HashSet<String>,
) -> Vec<(&'static str, String, OutputSpeed)> {
    let mut found = Vec::new();
    if !claude_targets.is_empty() {
        if let Some(home) = tool_home("CLAUDE_CONFIG_DIR", ".claude") {
            let root = home.join("projects");
            if root.is_dir() {
                let mut remaining = claude_targets.len();
                let mut matched = Vec::new();
                collect_claude_jsonl_for_backfill(
                    &root,
                    &root,
                    claude_targets,
                    &mut remaining,
                    &mut matched,
                );
                for (session_id, speed) in matched {
                    found.push(("claude", session_id, speed));
                }
            }
        }
    }
    if !dsh_targets.is_empty() {
        if let Some(home) = tool_home("DSH_HOME", ".dsh") {
            let root = home.join("sessions");
            if root.is_dir() {
                let mut candidates = Vec::new();
                collect_latest_dsh_files(&root, None, &mut candidates);
                candidates.sort_unstable_by(|a, b| b.0.cmp(&a.0));
                let mut remaining = dsh_targets.len();
                for (_, path, compressed) in candidates {
                    if remaining == 0 {
                        break;
                    }
                    let Some(snap) = read_dsh_session_snapshot(&path, compressed) else {
                        continue;
                    };
                    if !dsh_targets.contains(&snap.session_id) {
                        continue;
                    }
                    if let Some(speed) = snap.output_speed {
                        found.push(("deepseek-harness", snap.session_id, speed));
                        remaining = remaining.saturating_sub(1);
                    }
                }
            }
        }
    }
    if !ag_targets.is_empty() {
        let mut seen = std::collections::HashSet::new();
        for (root, tool, _) in active_roots() {
            if tool != "antigravity-summary" {
                continue;
            }
            let db = root.join("conversation_summaries.db");
            let Ok(meta) = fs::symlink_metadata(&db) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_file() {
                continue;
            }
            let Ok(conn) = Connection::open_with_flags(
                &db,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            ) else {
                continue;
            };
            let _ = conn.busy_timeout(std::time::Duration::from_millis(100));
            let Ok(mut stmt) = conn.prepare(
                "SELECT conversation_id FROM conversation_summaries WHERE killed=0 ORDER BY last_modified_time DESC LIMIT 500",
            ) else {
                continue;
            };
            let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) else {
                continue;
            };
            for id in rows.flatten() {
                if seen.len() >= ag_targets.len() {
                    break;
                }
                if id.is_empty() || id.len() > 200 || id.chars().any(char::is_control) {
                    continue;
                }
                let Ok(session_id) =
                    stable_record_id("antigravity", b"conversation", id.as_bytes())
                else {
                    continue;
                };
                if !ag_targets.contains(&session_id) || seen.contains(&session_id) {
                    continue;
                }
                if let Some(speed) = read_antigravity_speed(&db, &id) {
                    seen.insert(session_id.clone());
                    found.push(("antigravity", session_id, speed));
                }
            }
        }
    }
    if !pi_targets.is_empty() {
        if let Some(root) = super::pi_sessions_root().filter(|path| path.is_dir()) {
            let mut remaining = pi_targets.len();
            let mut matched = Vec::new();
            collect_pi_jsonl_for_backfill(&root, pi_targets, &mut remaining, &mut matched);
            for (session_id, speed) in matched {
                found.push(("pi", session_id, speed));
            }
        }
    }
    found
}

pub(super) fn other_activities(now: u64) -> Vec<SessionActivity> {
    ensure_other_watchers();
    seed_recent_pi_speeds(now);
    seed_recent_claude_speeds(now);
    seed_recent_dsh_speeds(now);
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
                let active_ids: std::collections::HashSet<&str> =
                    active.iter().map(|a| a.session_id.as_str()).collect();
                states.retain(|id, a| {
                    if a.tool_id != "antigravity" || active_ids.contains(id.as_str()) {
                        return true;
                    }
                    a.output_speed.is_some()
                        && now.saturating_sub(a.observed_at_ms) <= OTHER_ACTIVITY_RETENTION_MS
                });
                for (id, a) in states.iter_mut() {
                    if a.tool_id == "antigravity" && !active_ids.contains(id.as_str()) {
                        a.state = "recent";
                    }
                }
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
    fn parses_dsh_generation_names() {
        assert_eq!(
            super::parse_dsh_generation("session.jsonl"),
            Some((0, false))
        );
        assert_eq!(
            super::parse_dsh_generation("session.v4.jsonl.zstd"),
            Some((4, true))
        );
        assert_eq!(super::parse_dsh_generation("session.v0.jsonl"), None);
        assert_eq!(super::parse_dsh_generation("session.v04.jsonl.zstd"), None);
        assert_eq!(super::parse_dsh_generation("notes.jsonl.zstd"), None);
    }

    #[test]
    fn parses_concatenated_zstd_dsh_activity_and_decode_speed() {
        use std::io::Write;
        let frame1 = concat!(
            "{\"type\":\"session\",\"version\":4,\"id\":\"dsh-s1\",\"createdAt\":1797397900000,\"isSeeded\":false}\n",
            "{\"type\":\"step/start\",\"seq\":1,\"time\":1797397936793,\"data\":{\"turn\":2,\"step\":8}}\n"
        );
        let frame2 = concat!(
            "{\"type\":\"assistant/message\",\"seq\":2,\"time\":1797397946082,\"data\":{\"turn\":2,\"step\":8,\"usage\":{\"outputTokens\":663},\"stream\":[{\"type\":\"chunk\",\"time\":1797397940553,\"chunk\":{\"type\":\"block-start\"}},{\"type\":\"text-chunks\",\"time0\":1797397943351,\"dt\":[10,20],\"texts\":[\"a\",\"b\"]},{\"type\":\"chunk\",\"time\":1797397946082,\"chunk\":{\"type\":\"finish\"}}]}}\n",
            "{\"type\":\"turn/end\",\"seq\":3,\"time\":1797397946084,\"data\":{\"turn\":2}}\n",
            "{\"type\":\"session/end-seed\",\"seq\":4,\"time\":1797923325639,\"data\":{}}\n"
        );
        let mut compressed = Vec::new();
        for frame in [frame1, frame2] {
            let mut enc = zstd::stream::write::Encoder::new(&mut compressed, 1).unwrap();
            enc.write_all(frame.as_bytes()).unwrap();
            enc.finish().unwrap();
        }
        let decoder = zstd::stream::read::Decoder::new(compressed.as_slice()).unwrap();
        let snap = super::parse_dsh_session_snapshot(decoder).unwrap();
        assert_eq!(snap.active, Some(false));
        let speed = snap.output_speed.unwrap();
        assert_eq!(
            (
                speed.output_tokens,
                speed.generation_ms,
                speed.ttft_ms,
                speed.kind
            ),
            (663, 5_529, Some(3_760), "dsh_decode")
        );

        // Active turn without turn/end and missing stream falls back to request_est.
        let active_legacy = concat!(
            "{\"type\":\"session\",\"version\":1,\"id\":\"dsh-s2\",\"isSeeded\":false}\n",
            "{\"type\":\"step/start\",\"seq\":1,\"time\":1000,\"data\":{\"turn\":1,\"step\":1}}\n",
            "{\"type\":\"assistant/message\",\"seq\":2,\"time\":6000,\"data\":{\"turn\":1,\"step\":1,\"usage\":{\"outputTokens\":250}}}\n"
        );
        let snap2 = super::parse_dsh_session_snapshot(active_legacy.as_bytes()).unwrap();
        assert_eq!(snap2.active, Some(true));
        let speed2 = snap2.output_speed.unwrap();
        assert_eq!(
            (
                speed2.output_tokens,
                speed2.generation_ms,
                speed2.ttft_ms,
                speed2.kind
            ),
            (250, 5_000, None, "request_est")
        );

        // Seeded fork ignores inherited parent messages before session/end-seed.
        let seeded = concat!(
            "{\"type\":\"session\",\"version\":4,\"id\":\"dsh-s3\",\"isSeeded\":true}\n",
            "{\"type\":\"step/start\",\"seq\":1,\"time\":1000,\"data\":{\"turn\":1,\"step\":1}}\n",
            "{\"type\":\"assistant/message\",\"seq\":2,\"time\":6000,\"data\":{\"turn\":1,\"step\":1,\"usage\":{\"outputTokens\":250}}}\n",
            "{\"type\":\"session/end-seed\",\"seq\":3,\"time\":7000,\"data\":{\"inherited\":true}}\n"
        );
        let snap3 = super::parse_dsh_session_snapshot(seeded.as_bytes()).unwrap();
        assert!(snap3.output_speed.is_none());
    }

    #[test]
    fn parses_claude_decode_speed_with_ttft_and_interleaved_tool_result() {
        let log = [
            r#"{"type":"user","timestamp":"2026-12-30T01:53:19.841Z"}"#,
            r#"{"type":"assistant","timestamp":"2026-12-30T01:53:26.947Z","thinkingDurationMs":5295,"message":{"id":"msg_1","stop_reason":"tool_use","usage":{"output_tokens":933},"content":[{"type":"thinking"}]}}"#,
            r#"{"type":"user","timestamp":"2026-12-30T01:53:27.100Z"}"#,
            r#"{"type":"assistant","timestamp":"2026-12-30T01:53:27.920Z","toolInputStreamMs":973,"message":{"id":"msg_1","stop_reason":"tool_use","usage":{"output_tokens":933},"content":[{"type":"tool_use"}]}}"#,
            // Incomplete newer streaming response must be skipped.
            r#"{"type":"assistant","timestamp":"2026-12-30T01:53:30.000Z","thinkingDurationMs":500,"message":{"id":"msg_2","stop_reason":null,"usage":{"output_tokens":0},"content":[{"type":"thinking"}]}}"#,
        ]
        .join("\n");
        let speed = super::parse_claude_speed_from_tail(log.as_bytes(), false).unwrap();
        assert_eq!(
            (
                speed.output_tokens,
                speed.generation_ms,
                speed.ttft_ms,
                speed.kind
            ),
            (933, 6_268, Some(1_811), "claude_decode")
        );
    }

    #[test]
    fn falls_back_to_request_est_for_older_claude_logs() {
        let log = [
            r#"{"type":"user","timestamp":"2026-08-10T09:39:01.807Z"}"#,
            r#"{"type":"assistant","timestamp":"2026-08-10T09:39:16.694Z","message":{"id":"m1","stop_reason":null,"usage":{"output_tokens":0},"content":[{"type":"thinking"}]}}"#,
            r#"{"type":"assistant","timestamp":"2026-08-10T09:39:17.900Z","message":{"id":"m1","stop_reason":"end_turn","usage":{"output_tokens":520},"content":[{"type":"text"}]}}"#,
        ]
        .join("\n");
        let speed = super::parse_claude_speed_from_tail(log.as_bytes(), false).unwrap();
        assert_eq!(
            (
                speed.output_tokens,
                speed.generation_ms,
                speed.ttft_ms,
                speed.kind
            ),
            (520, 16_093, None, "request_est")
        );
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
        let pi_tool_use =
            br#"{"type":"message","message":{"role":"assistant","stopReason":"toolUse"}}"#;
        let pi_done = br#"{"type":"message","message":{"role":"assistant","stopReason":"stop"}}"#;
        assert_eq!(
            super::parse_jsonl_active_from_tail("pi", pi_tool, false),
            Some(true)
        );
        assert_eq!(
            super::parse_jsonl_active_from_tail("pi", pi_tool_use, false),
            Some(true)
        );
        assert_eq!(
            super::parse_jsonl_active_from_tail("pi", pi_done, false),
            Some(false)
        );

        let cl_user = br#"{"type":"user"}"#;
        let cl_tool = br#"{"type":"assistant","message":{"stop_reason":"tool_use"}}"#;
        let cl_done = br#"{"type":"assistant","message":{"stop_reason":"end_turn"}}"#;
        let cl_hook = br#"{"type":"system","subtype":"stop_hook_summary"}"#;
        assert_eq!(
            super::parse_jsonl_active_from_tail("claude", cl_user, false),
            Some(true)
        );
        assert_eq!(
            super::parse_jsonl_active_from_tail("claude", cl_tool, false),
            Some(true)
        );
        assert_eq!(
            super::parse_jsonl_active_from_tail("claude", cl_done, false),
            Some(false)
        );
        assert_eq!(
            super::parse_jsonl_active_from_tail("claude", cl_hook, false),
            Some(false)
        );
    }

    fn encode_varint(mut v: u64, out: &mut Vec<u8>) {
        loop {
            let mut b = (v & 0x7f) as u8;
            v >>= 7;
            if v != 0 {
                b |= 0x80;
            }
            out.push(b);
            if v == 0 {
                break;
            }
        }
    }

    fn encode_field_varint(field: u64, v: u64, out: &mut Vec<u8>) {
        encode_varint(field << 3, out);
        encode_varint(v, out);
    }

    fn encode_field_bytes(field: u64, bytes: &[u8], out: &mut Vec<u8>) {
        encode_varint((field << 3) | 2, out);
        encode_varint(bytes.len() as u64, out);
        out.extend_from_slice(bytes);
    }

    fn encode_ts(secs: u64, nanos: u64) -> Vec<u8> {
        let mut buf = Vec::new();
        encode_field_varint(1, secs, &mut buf);
        encode_field_varint(2, nanos, &mut buf);
        buf
    }

    #[test]
    fn parses_antigravity_step_decode_speed_and_skips_incomplete() {
        let mut usage = Vec::new();
        encode_field_varint(3, 1_576, &mut usage);
        encode_field_varint(9, 428, &mut usage);
        encode_field_varint(10, 1_148, &mut usage);

        let mut complete = Vec::new();
        encode_field_bytes(1, &encode_ts(1_797_994_000, 0), &mut complete);
        encode_field_bytes(6, &encode_ts(1_797_994_011, 627_000_000), &mut complete);
        encode_field_bytes(7, &encode_ts(1_797_994_016, 116_000_000), &mut complete);
        encode_field_bytes(9, &usage, &mut complete);

        let speed = super::parse_antigravity_step_speed(&complete).unwrap();
        assert_eq!(
            (
                speed.output_tokens,
                speed.generation_ms,
                speed.ttft_ms,
                speed.kind
            ),
            (1_576, 4_489, Some(11_627), "ag_decode")
        );

        let mut in_progress = Vec::new();
        encode_field_bytes(1, &encode_ts(1_797_994_000, 0), &mut in_progress);
        encode_field_bytes(6, &encode_ts(1_797_994_005, 883_000_000), &mut in_progress);
        assert!(super::parse_antigravity_step_speed(&in_progress).is_none());

        let mut bad_usage = Vec::new();
        encode_field_varint(3, 1_000, &mut bad_usage);
        encode_field_varint(9, 400, &mut bad_usage);
        encode_field_varint(10, 500, &mut bad_usage);
        let mut mismatched = Vec::new();
        encode_field_bytes(1, &encode_ts(1_797_994_000, 0), &mut mismatched);
        encode_field_bytes(6, &encode_ts(1_797_994_005, 0), &mut mismatched);
        encode_field_bytes(7, &encode_ts(1_797_994_010, 0), &mut mismatched);
        encode_field_bytes(9, &bad_usage, &mut mismatched);
        assert!(super::parse_antigravity_step_speed(&mismatched).is_none());

        // Short SSE-buffered burst steps (< 1s decode window) inflate TPS wildly.
        let mut burst_usage = Vec::new();
        encode_field_varint(3, 536, &mut burst_usage);
        encode_field_varint(9, 95, &mut burst_usage);
        encode_field_varint(10, 441, &mut burst_usage);
        let mut short_burst = Vec::new();
        encode_field_bytes(1, &encode_ts(1_797_994_000, 0), &mut short_burst);
        encode_field_bytes(6, &encode_ts(1_797_994_007, 638_000_000), &mut short_burst);
        encode_field_bytes(7, &encode_ts(1_797_994_008, 131_000_000), &mut short_burst);
        encode_field_bytes(9, &burst_usage, &mut short_burst);
        assert!(super::parse_antigravity_step_speed(&short_burst).is_none());
    }

    #[test]
    fn aggregates_antigravity_median_and_filters_buffered_outliers_and_other_models() {
        let mk = |completed_at_ms: i64, output_tokens: u64, generation_ms: u64, ttft_ms: u64| {
            super::OutputSpeed {
                output_tokens,
                generation_ms,
                completed_at_ms,
                kind: "ag_decode",
                request_count: Some(1),
                ttft_ms: Some(ttft_ms),
            }
        };
        let samples = vec![
            // Latest step: tool-call buffered outlier (562 tok/s, inflated TTFT 11.3s).
            (Some(1556), mk(5_000, 1_967, 3_501, 11_261)),
            (Some(1556), mk(4_000, 15_948, 47_033, 6_838)),
            (Some(1556), mk(3_000, 917, 2_604, 7_136)),
            (Some(1556), mk(2_000, 1_042, 3_480, 5_264)),
            // Different model enum should be excluded.
            (Some(1532), mk(1_000, 4_000, 20_000, 7_000)),
        ];
        let agg = super::aggregate_antigravity_speeds(&samples).unwrap();
        let tps = (agg.output_tokens as f64 * 1_000.0) / agg.generation_ms as f64;
        assert!((tps - 339.1).abs() < 1.0, "unexpected median tps={tps}");
        assert_eq!(agg.request_count, Some(3));
        assert_eq!(agg.completed_at_ms, 5_000);

        // Two-sample fallback picks the slower conservative rate.
        let pair = vec![
            (Some(1530), mk(2_000, 1_696, 4_670, 5_850)),
            (Some(1530), mk(1_000, 2_419, 7_427, 5_850)),
        ];
        let pair_agg = super::aggregate_antigravity_speeds(&pair).unwrap();
        assert_eq!(pair_agg.output_tokens, 2_419);
        assert_eq!(pair_agg.completed_at_ms, 2_000);
        assert_eq!(pair_agg.request_count, Some(2));
    }
}
