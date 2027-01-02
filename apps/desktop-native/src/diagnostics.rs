//! Read-only orchestration for `tokenscope-agent --diagnose-json`.
use std::{
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use tokenscope_local_ipc::{
    DiagnosticCheck, DiagnosticFacts, DiagnosticReport, DiagnosticSeverity,
};

use crate::paths::{agent_binary, agent_is_running, read_pipe_bounded};

const QUERY_TIMEOUT: Duration = Duration::from_secs(12);
const MAX_OUTPUT_BYTES: usize = 512 * 1024;

pub(crate) fn collect_for_db(db: &Path) -> DiagnosticReport {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    let agent = agent_binary();
    let running = agent_is_running(db).unwrap_or(false);
    let mut report = match agent.as_deref() {
        Some(path) => match query_agent(path, db) {
            Ok(report) => report,
            Err(error) => {
                let facts = DiagnosticFacts {
                    database_path: db.display().to_string(),
                    ..DiagnosticFacts::default()
                };
                let mut report = DiagnosticReport::new(now, facts);
                report.push(DiagnosticCheck::new(
                    "agent_query",
                    "诊断进程",
                    DiagnosticSeverity::Error,
                    error,
                    Some("查看数据目录 logs/agent.log，并确认 Agent 可执行。".into()),
                ));
                report
            }
        },
        None => {
            let facts = DiagnosticFacts {
                database_path: db.display().to_string(),
                ..DiagnosticFacts::default()
            };
            let mut report = DiagnosticReport::new(now, facts);
            report.push(DiagnosticCheck::new(
                "agent_binary",
                "Agent 二进制",
                DiagnosticSeverity::Warning,
                "未找到 tokenscope-agent",
                Some("可运行 scripts/stage-agent.mjs 或设置 TOKENSCOPE_AGENT_PATH。".into()),
            ));
            report
        }
    };
    report.facts.agent_running = running;
    report.facts.agent_path = agent.as_ref().map(|p| p.display().to_string());
    if let Some(path) = agent.as_ref() {
        report.push(DiagnosticCheck::new(
            "agent_binary",
            "Agent 二进制",
            DiagnosticSeverity::Ok,
            path.display().to_string(),
            None,
        ));
    }
    report.push(DiagnosticCheck::new(
        "agent_lock",
        "采集器状态",
        DiagnosticSeverity::Ok,
        if running {
            "本机采集器运行中"
        } else {
            "当前未运行"
        },
        None,
    ));
    if let Ok(legacy_dir) = crate::paths::config_dir() {
        if legacy_dir.join("tokenscope.db").is_file() && !db.starts_with(&legacy_dir) {
            report.push(DiagnosticCheck::new(
                "legacy_db",
                "旧版 Roaming 数据库",
                DiagnosticSeverity::Warning,
                format!(
                    "检测到旧路径数据库：{}",
                    legacy_dir.join("tokenscope.db").display()
                ),
                Some("建议确认数据已迁移至 LocalAppData 后再清理旧文件。".into()),
            ));
        }
    }
    report
}

fn query_agent(agent: &Path, db: &Path) -> Result<DiagnosticReport, String> {
    let mut command = Command::new(agent);
    command
        .args(["--diagnose-json", "--db"])
        .arg(db)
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
        .map_err(|error| format!("无法启动 Agent 诊断：{error}"))?;
    let stdout = child.stdout.take().ok_or("无法读取诊断输出")?;
    let stderr = child.stderr.take().ok_or("无法读取诊断错误")?;
    let out_reader = thread::spawn(move || read_pipe_bounded(stdout, MAX_OUTPUT_BYTES));
    let err_reader = thread::spawn(move || read_pipe_bounded(stderr, 64 * 1024));
    let deadline = Instant::now() + QUERY_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(40)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Agent 诊断超时".into());
            }
            Err(error) => return Err(format!("等待诊断结果失败：{error}")),
        }
    };
    let out_bytes = out_reader.join().map_err(|_| "诊断输出线程异常")??;
    let err_bytes = err_reader
        .join()
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    if !status.success() {
        let msg = String::from_utf8_lossy(&err_bytes).trim().to_owned();
        return Err(if msg.is_empty() {
            format!("Agent 诊断退出码：{status}")
        } else {
            msg
        });
    }
    serde_json::from_slice(&out_bytes).map_err(|error| format!("解析诊断 JSON 失败：{error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collect_handles_missing_agent_without_panicking() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("missing.db");
        let report = collect_for_db(&db);
        assert!(!report.checks.is_empty());
    }
}
