use crate::{
    paths::{
        agent_is_running, database_path, read_pipe_bounded, resolve_agent, rotate_agent_log,
        shutdown_path, sync_config_path, validate_time_zone, webdav_config_path,
    },
    state::{AgentProcess, AgentStatus, AppLifecycle},
};
use serde::de::DeserializeOwned;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    process::{Command, Stdio},
    sync::atomic::Ordering,
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};
use tokenscope_local_store::{AntigravityQuota, CodexQuota};

pub(crate) fn start_agent_inner(
    app: &AppHandle,
    time_zone: &str,
    process: &AgentProcess,
) -> Result<AgentStatus, String> {
    validate_time_zone(time_zone)?;
    let db = database_path(app)?;
    let data_dir = db.parent().ok_or("无效数据库路径")?;
    let agent = resolve_agent(app);
    let mut child_slot = process.child.lock().map_err(|_| "Agent 进程状态锁损坏")?;
    let lifecycle = app.state::<AppLifecycle>();
    if lifecycle.quit_requested.load(Ordering::SeqCst) {
        return Err("TokenScope 正在退出".into());
    }
    if lifecycle.installing_update.load(Ordering::SeqCst) {
        return Err("TokenScope 正在安装更新".into());
    }

    if let Some(child) = child_slot.as_mut() {
        match child
            .try_wait()
            .map_err(|e| format!("检查 Agent 子进程失败：{e}"))?
        {
            None => {
                return Ok(AgentStatus {
                    running: true,
                    binary_found: agent.is_some(),
                    database_ready: db.is_file(),
                    message: "TokenScope 后台采集器正在运行".into(),
                })
            }
            Some(_) => {
                child_slot.take();
            }
        }
    }

    let mut lock_held = agent_is_running(&db)?;
    if cfg!(debug_assertions) && lock_held {
        // The previous desktop may have just been killed by the watcher.
        // Give its Agent time to finish the current operation and release
        // the lock. A persistent external owner is still left alone.
        let deadline = Instant::now() + Duration::from_secs(2);
        while lock_held && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(50));
            lock_held = agent_is_running(&db)?;
        }
    }
    if lock_held {
        return Ok(AgentStatus {
            running: true,
            binary_found: agent.is_some(),
            database_ready: db.is_file(),
            message: "检测到由命令行或其他实例启动的 Agent，桌面端不会接管或终止它".into(),
        });
    }
    let Some(agent) = agent else {
        return Ok(AgentStatus {
            running: false,
            binary_found: false,
            database_ready: db.is_file(),
            message: "安装包中未找到 tokenscope-agent，请检查安装文件完整性".into(),
        });
    };

    let stop_file = shutdown_path(&db);
    if stop_file.exists() {
        fs::remove_file(&stop_file).map_err(|e| format!("清理旧 Agent 停止标记失败：{e}"))?;
    }

    let log_dir = data_dir.join("logs");
    fs::create_dir_all(&log_dir).map_err(|e| format!("创建 Agent 日志目录失败：{e}"))?;
    let log_path = log_dir.join("agent.log");
    rotate_agent_log(&log_path, 5 * 1024 * 1024, 3)
        .map_err(|e| format!("轮转 Agent 日志失败：{e}"))?;
    let mut log_options = OpenOptions::new();
    log_options.create(true).append(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        log_options.mode(0o600);
    }
    let log = log_options
        .open(&log_path)
        .map_err(|e| format!("打开 Agent 日志失败：{e}"))?;
    let stderr = log.try_clone().map_err(|e| e.to_string())?;
    let sync_config = sync_config_path(app)?;
    let webdav_config = webdav_config_path(app)?;
    let mut command = Command::new(&agent);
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
        .arg(&db)
        .arg("--sync-config")
        .arg(&sync_config)
        .arg("--sync-webdav-config")
        .arg(&webdav_config)
        .arg("--time-zone")
        .arg(time_zone)
        .arg("--shutdown-file")
        .arg(&stop_file)
        // Keep the write end in Child. If Tauri is killed during hot reload,
        // the OS closes it even though the desktop exit callback never runs.
        .arg("--shutdown-on-stdin-eof")
        .stdin(Stdio::piped())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(stderr));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let child = command
        .spawn()
        .map_err(|e| format!("启动 Agent 失败：{e}"))?;
    *child_slot = Some(child);

    for _ in 0..40 {
        if agent_is_running(&db)? && db.is_file() {
            return Ok(AgentStatus {
                running: true,
                binary_found: true,
                database_ready: true,
                message: "后台采集器已启动".into(),
            });
        }
        if let Some(child) = child_slot.as_mut() {
            if let Some(status) = child
                .try_wait()
                .map_err(|e| format!("检查 Agent 启动状态失败：{e}"))?
            {
                child_slot.take();
                return Err(format!(
                    "Agent 启动后立即退出，退出状态：{status}；请查看 logs/agent.log"
                ));
            }
        }
        thread::sleep(Duration::from_millis(50));
    }
    Ok(AgentStatus {
        running: false,
        binary_found: true,
        database_ready: db.is_file(),
        message: "Agent 已创建但尚未取得运行锁，请检查应用数据目录 logs/agent.log".into(),
    })
}

#[derive(serde::Serialize)]
pub(crate) struct CodexQuotaRefreshResult {
    pub(crate) snapshots: Vec<CodexQuota>,
    pub(crate) persisted: bool,
    pub(crate) warning: Option<String>,
}

#[derive(serde::Serialize)]
pub(crate) struct AntigravityQuotaRefreshResult {
    pub(crate) snapshots: Vec<AntigravityQuota>,
}

const QUOTA_QUERY_TIMEOUT: Duration = Duration::from_secs(20);

fn query_agent_quota<T: DeserializeOwned>(
    app: &AppHandle,
    argument: &str,
    provider: &str,
    empty_message: &str,
) -> Result<Vec<T>, String> {
    let agent =
        resolve_agent(app).ok_or_else(|| "未找到 tokenscope-agent 可执行文件".to_string())?;
    let mut command = Command::new(agent);
    command
        .arg(argument)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("启动 {provider} 额度查询失败：{e}"))?;
    let stdout = child.stdout.take().ok_or("Agent stdout 管道不可用")?;
    let stderr = child.stderr.take().ok_or("Agent stderr 管道不可用")?;
    let stdout_reader = thread::spawn(move || read_pipe_bounded(stdout, 4 * 1024 * 1024));
    let stderr_reader = thread::spawn(move || read_pipe_bounded(stderr, 256 * 1024));
    let deadline = Instant::now() + QUOTA_QUERY_TIMEOUT;
    let status = loop {
        if let Some(status) = child
            .try_wait()
            .map_err(|e| format!("等待 {provider} 额度查询失败：{e}"))?
        {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_reader.join();
            let _ = stderr_reader.join();
            return Err(format!(
                "{provider} 额度查询超过 {} 秒未完成，请确认对应客户端正在运行后重试",
                QUOTA_QUERY_TIMEOUT.as_secs()
            ));
        }
        thread::sleep(Duration::from_millis(50));
    };
    let stdout = stdout_reader
        .join()
        .map_err(|_| format!("读取 {provider} 额度输出线程异常"))?
        .map_err(|e| format!("读取 {provider} 额度输出失败：{e}"))?;
    let stderr = stderr_reader
        .join()
        .map_err(|_| format!("读取 {provider} 额度错误输出线程异常"))?
        .map_err(|e| format!("读取 {provider} 额度错误输出失败：{e}"))?;
    if !status.success() {
        let detail = String::from_utf8_lossy(&stderr);
        let detail = detail.trim();
        let detail = detail.strip_prefix("TokenScope: ").unwrap_or(detail);
        return Err(format!(
            "{provider} 额度查询失败：{}",
            if detail.is_empty() {
                "未返回错误信息"
            } else {
                detail
            }
        ));
    }
    let snapshots: Vec<T> = serde_json::from_slice(&stdout)
        .map_err(|e| format!("解析 {provider} 额度数据失败：{e}"))?;
    if snapshots.is_empty() {
        return Err(empty_message.into());
    }
    Ok(snapshots)
}

pub(crate) fn refresh_codex_quota_inner(
    app: &AppHandle,
) -> Result<CodexQuotaRefreshResult, String> {
    let snapshots = query_agent_quota(
        app,
        "--query-codex-quota-json",
        "Codex",
        "Codex 未返回额度窗口",
    )?;
    Ok(CodexQuotaRefreshResult {
        snapshots,
        persisted: false,
        warning: None,
    })
}

#[tauri::command]
pub(crate) async fn refresh_codex_quota_now(
    app: AppHandle,
) -> Result<CodexQuotaRefreshResult, String> {
    tauri::async_runtime::spawn_blocking(move || refresh_codex_quota_inner(&app))
        .await
        .map_err(|error| format!("Codex 额度刷新任务失败：{error}"))?
}

pub(crate) fn refresh_antigravity_quota_inner(
    app: &AppHandle,
) -> Result<AntigravityQuotaRefreshResult, String> {
    let snapshots = query_agent_quota(
        app,
        "--query-antigravity-quota-json",
        "Antigravity",
        "Antigravity 未返回额度窗口",
    )?;
    Ok(AntigravityQuotaRefreshResult { snapshots })
}

#[tauri::command]
pub(crate) async fn refresh_antigravity_quota_now(
    app: AppHandle,
) -> Result<AntigravityQuotaRefreshResult, String> {
    tauri::async_runtime::spawn_blocking(move || refresh_antigravity_quota_inner(&app))
        .await
        .map_err(|error| format!("Antigravity 额度刷新任务失败：{error}"))?
}

pub(crate) fn stop_agent_inner(app: &AppHandle, process: &AgentProcess) -> Result<String, String> {
    stop_owned_agent(app, process, true)
}

pub(crate) fn stop_agent_for_update(app: &AppHandle, process: &AgentProcess) -> Result<(), String> {
    stop_owned_agent(app, process, false).map(|_| ())
}

fn stop_owned_agent(
    app: &AppHandle,
    process: &AgentProcess,
    force_after_timeout: bool,
) -> Result<String, String> {
    let db = database_path(app)?;
    let mut child_slot = process.child.lock().map_err(|_| "Agent 进程状态锁损坏")?;
    if child_slot.is_none() {
        return Ok(if agent_is_running(&db)? {
            "检测到外部 Agent，未对其发送停止信号".into()
        } else {
            "Agent 已停止".into()
        });
    }

    let stop_file = shutdown_path(&db);
    let mut marker_options = OpenOptions::new();
    marker_options.create(true).truncate(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        marker_options.mode(0o600);
    }
    let mut marker = marker_options
        .open(&stop_file)
        .map_err(|e| format!("创建 Agent 停止标记失败：{e}"))?;
    marker
        .write_all(b"shutdown\n")
        .map_err(|e| format!("写入 Agent 停止标记失败：{e}"))?;
    drop(marker);

    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        if let Some(child) = child_slot.as_mut() {
            if let Some(status) = child
                .try_wait()
                .map_err(|e| format!("等待 Agent 退出失败：{e}"))?
            {
                child_slot.take();
                let _ = fs::remove_file(&stop_file);
                return Ok(format!("Agent 已正常退出：{status}"));
            }
        }
        if Instant::now() >= deadline {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }

    if !force_after_timeout {
        let _ = fs::remove_file(&stop_file);
        return Err("采集进程正在完成本轮任务，请稍后重试更新".into());
    }
    if let Some(mut child) = child_slot.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let _ = fs::remove_file(&stop_file);
    Ok("Agent 未在 8 秒内响应停止请求，已执行强制终止".into())
}

#[tauri::command]
pub(crate) async fn start_agent(app: AppHandle, time_zone: String) -> Result<AgentStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let process = app.state::<AgentProcess>();
        start_agent_inner(&app, &time_zone, process.inner())
    })
    .await
    .map_err(|e| format!("Agent 启动任务失败：{e}"))?
}

#[tauri::command]
pub(crate) async fn stop_agent(app: AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let process = app.state::<AgentProcess>();
        stop_agent_inner(&app, process.inner())
    })
    .await
    .map_err(|e| format!("Agent 停止任务失败：{e}"))?
}

#[tauri::command]
pub(crate) fn get_agent_status(app: AppHandle) -> Result<AgentStatus, String> {
    let db = database_path(&app)?;
    let process = app.state::<AgentProcess>();
    {
        let mut child_slot = process.child.lock().map_err(|_| "Agent 进程状态锁损坏")?;
        if let Some(child) = child_slot.as_mut() {
            if child
                .try_wait()
                .map_err(|e| format!("检查 Agent 子进程失败：{e}"))?
                .is_some()
            {
                child_slot.take();
            }
        }
    }
    let running = agent_is_running(&db)?;
    let binary_found = resolve_agent(&app).is_some();
    Ok(AgentStatus {
        running,
        binary_found,
        database_ready: db.is_file(),
        message: if running {
            "后台采集器正在运行".into()
        } else if !binary_found {
            "未找到 Agent 可执行文件".into()
        } else {
            "后台采集器未运行".into()
        },
    })
}
