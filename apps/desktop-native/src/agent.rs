use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::paths;
use tokenscope_local_ipc::{
    PriceCatalogRefreshRequest, PriceCatalogRefreshResponse, SessionDeleteRequest,
    SessionDeleteResponse,
};

mod control {
    include!("../../desktop/src-tauri/src/agent_control.rs");
}

struct Managed {
    database: PathBuf,
    child: Child,
}

static PROCESS: Mutex<Option<Managed>> = Mutex::new(None);

fn clear_exited(slot: &mut Option<Managed>) -> Result<(), String> {
    if let Some(managed) = slot {
        if managed
            .child
            .try_wait()
            .map_err(|_| "无法检查采集器状态")?
            .is_some()
        {
            *slot = None;
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum State {
    Missing,
    Stopped,
    External,
    Owned,
}

pub(super) fn status(database: &Path) -> Result<State, String> {
    let mut process = PROCESS.lock().map_err(|_| "无法读取采集器状态")?;
    clear_exited(&mut process)?;
    if process
        .as_ref()
        .is_some_and(|item| item.database == database)
    {
        return Ok(State::Owned);
    }
    if paths::agent_is_running(database)? {
        return Ok(State::External);
    }
    Ok(if paths::agent_binary().is_some() {
        State::Stopped
    } else {
        State::Missing
    })
}

pub(super) fn start(database: &Path) -> Result<String, String> {
    let mut slot = PROCESS.lock().map_err(|_| "无法读取采集器状态")?;
    clear_exited(&mut slot)?;
    if slot.is_some() {
        return Ok("后台采集器已启动".into());
    }
    if paths::agent_is_running(database)? {
        return Ok("本机采集器已在运行".into());
    }
    if paths::database()?.canonicalize().ok().as_deref()
        != Some(
            database
                .canonicalize()
                .map_err(|_| "数据目录不存在")?
                .as_path(),
        )
    {
        return Err("仅允许在本机应用数据库启动采集".into());
    }
    crate::data::ReadOnlySource::new(database).open()?;
    let folder = database.parent().ok_or("数据库路径无效")?;
    let binary = paths::agent_binary().ok_or("未找到本平台 tokenscope-agent")?;
    let shutdown = paths::sibling(database, ".shutdown");
    if shutdown.exists() {
        return Err("采集器正在退出或留有停止标记，请检查后重试".into());
    }
    let config = paths::config_dir()?;
    let log_dir = folder.join("logs");
    std::fs::create_dir_all(&log_dir).map_err(|_| "无法创建日志目录")?;
    let log_path = log_dir.join("agent.log");
    paths::rotate_log(&log_path).map_err(|_| "日志轮转失败")?;
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let log = options.open(&log_path).map_err(|_| "无法打开采集日志")?;
    let errors = log.try_clone().map_err(|_| "无法打开采集错误日志")?;
    let zone = iana_time_zone::get_timezone().map_err(|_| "请配置有效的系统时区")?;
    zone.parse::<chrono_tz::Tz>().map_err(|_| "系统时区无效")?;
    let mut command = Command::new(binary);
    command
        .args([
            "--scan-all",
            "--refresh-antigravity-quota",
            "--refresh-codex-quota",
            "--daemon",
            "--sync",
            "--interval-seconds",
            "120",
            "--db",
        ])
        .arg(database)
        .arg("--sync-config")
        .arg(config.join("sync-hub-url.txt"))
        .arg("--sync-webdav-config")
        .arg(config.join("sync-webdav.json"))
        .arg("--time-zone")
        .arg(zone)
        .arg("--shutdown-file")
        .arg(shutdown)
        .arg("--shutdown-on-stdin-eof")
        .stdin(Stdio::piped())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(errors));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let child = command.spawn().map_err(|_| "无法启动本机采集器")?;
    *slot = Some(Managed {
        database: database.to_owned(),
        child,
    });
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        clear_exited(&mut slot)?;
        if slot.is_none() {
            return Err("采集器已退出，请检查本机采集日志".into());
        }
        if paths::agent_is_running(database)? {
            return Ok("已启动后台采集器".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok("采集器正在启动，请稍后刷新状态".into())
}

pub(super) fn stop() -> Result<String, String> {
    let mut process = PROCESS.lock().map_err(|_| "无法读取采集器状态")?;
    let Some(managed) = process.as_mut() else {
        return Ok("当前原生实例没有启动采集器".into());
    };
    drop(managed.child.stdin.take());
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        clear_exited(&mut process)?;
        if process.is_none() {
            return Ok("已停止本实例的采集器".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok("采集器将在本轮事务结束后退出".into())
}

pub(super) fn refresh_prices(database: &Path) -> Result<PriceCatalogRefreshResponse, String> {
    let id = control::next_request_id();
    let response: PriceCatalogRefreshResponse = control::send_control_request(
        database,
        "price-refresh-request-",
        "price-refresh-response-",
        &id,
        &PriceCatalogRefreshRequest {
            request_id: id.clone(),
        },
        Duration::from_secs(28),
        "价格目录刷新",
    )?;
    if response.request_id != id || response.error.is_some() {
        return Err("本机采集器未能刷新目录".into());
    }
    Ok(response)
}

pub(super) fn delete_usage(database: &Path, tool: &str, session: &str) -> Result<usize, String> {
    if !crate::finance::TOOLS[1..].contains(&tool)
        || session.is_empty()
        || session.len() > 1024
        || session.chars().any(char::is_control)
    {
        return Err("会话标识无效".into());
    }
    let id = control::next_request_id();
    let request = SessionDeleteRequest {
        request_id: id.clone(),
        tool_id: tool.to_owned(),
        session_id: session.to_owned(),
    };
    let reply: SessionDeleteResponse = control::send_control_request(
        database,
        "request-",
        "response-",
        &id,
        &request,
        Duration::from_secs(30),
        "会话删除",
    )?;
    if reply.request_id != id || reply.error.is_some() {
        return Err("本机采集器未能删除会话用量".into());
    }
    Ok(reply.deleted_records)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fs2::FileExt;
    use std::fs;
    use tokenscope_local_ipc::AGENT_CONTROL_DIRECTORY;

    #[test]
    fn price_refresh_is_addressed_to_the_existing_locked_agent_and_checks_request_ids() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("usage.db");
        fs::write(&path, []).unwrap();
        assert!(refresh_prices(&path).is_err());
        let lock = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(paths::sibling(&path, ".lock"))
            .unwrap();
        FileExt::lock_exclusive(&lock).unwrap();
        assert_eq!(status(&path), Ok(State::External));
        let folder = dir.path().join(AGENT_CONTROL_DIRECTORY);
        fs::create_dir(&folder).unwrap();
        let responder = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                let request = fs::read_dir(&folder)
                    .unwrap()
                    .flatten()
                    .find(|item| item.file_name().to_string_lossy().ends_with(".json"));
                if let Some(request) = request {
                    let data: PriceCatalogRefreshRequest =
                        serde_json::from_slice(&fs::read(request.path()).unwrap()).unwrap();
                    let reply = PriceCatalogRefreshResponse {
                        request_id: data.request_id.clone(),
                        updated_at_ms: Some(1),
                        model_count: 22,
                        backfilled_records: 3,
                        error: None,
                    };
                    let temp = folder.join("result.tmp");
                    fs::write(&temp, serde_json::to_vec(&reply).unwrap()).unwrap();
                    fs::rename(
                        &temp,
                        folder.join(format!("price-refresh-response-{}.json", data.request_id)),
                    )
                    .unwrap();
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("未收到本机请求")
        });
        assert_eq!(refresh_prices(&path).unwrap().model_count, 22);
        responder.join().unwrap();
        assert!(!paths::sibling(&path, ".shutdown").exists());
    }
}
