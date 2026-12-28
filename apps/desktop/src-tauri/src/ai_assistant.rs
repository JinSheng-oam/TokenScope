//! OpenAI-compatible AI assistant module for fetching models, URL auto-completion,
//! and generating structured Chinese summaries & usage guides for Agent skills.

use crate::agent_customizations::{resolve, CustomizationId};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        mpsc::{self, Receiver, Sender},
        OnceLock,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager};
use tokenscope_sync_client::credentials::{delete_ai_api_key, load_ai_api_key, save_ai_api_key};

pub(crate) const SUMMARY_FILE: &str = ".tokenscope-ai-summary.json";
const CODEX_RESPONSE_LIMIT: u64 = 1024 * 1024;
const CODEX_MODEL_TIMEOUT: Duration = Duration::from_secs(15);
const CODEX_EXEC_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct AiConfig {
    #[serde(default)]
    pub(crate) mode: String,
    #[serde(default)]
    pub(crate) api_url: String,
    #[serde(default, skip_serializing)]
    pub(crate) api_key: String,
    #[serde(default)]
    pub(crate) model: String,
    #[serde(default, skip_deserializing)]
    pub(crate) has_api_key: bool,
    #[serde(default, skip_serializing)]
    pub(crate) clear_api_key: bool,
}

fn validate_ai_api_url(raw: &str) -> Result<String, String> {
    let normalized = normalize_api_url(raw);
    if normalized.is_empty() {
        return Ok(String::new());
    }
    let parsed = Url::parse(&normalized).map_err(|e| format!("无效的 AI API 地址：{e}"))?;
    match parsed.scheme() {
        "https" => Ok(normalized),
        "http" => {
            let is_loopback = parsed
                .host_str()
                .map(|host| {
                    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1"
                })
                .unwrap_or(false);
            if is_loopback {
                Ok(normalized)
            } else {
                Err("为保护 API Key，非本机地址必须使用 HTTPS".into())
            }
        }
        _ => Err("仅支持 HTTPS 或本机 HTTP 地址".into()),
    }
}

fn is_codex_mode(mode: &str) -> bool {
    mode.trim().eq_ignore_ascii_case("codex")
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SkillSummary {
    pub(crate) skill_name: String,
    #[serde(default)]
    pub(crate) brief: String,
    pub(crate) overview: String,
    #[serde(default)]
    pub(crate) scenarios: String,
    pub(crate) usage_guide: String,
    pub(crate) raw_response: String,
    pub(crate) model: String,
    pub(crate) updated_at_ms: i64,
}

fn shared_http_client() -> Result<&'static reqwest::Client, String> {
    static CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .timeout(Duration::from_secs(60))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|e| format!("创建 HTTP 客户端失败：{e}"))
        })
        .as_ref()
        .map_err(Clone::clone)
}

pub(crate) fn normalize_api_url(input: &str) -> String {
    let mut s = input.trim();
    if s.is_empty() {
        return String::new();
    }
    s = s
        .strip_suffix("/chat/completions")
        .unwrap_or(s)
        .trim_end_matches('/');
    s = s.strip_suffix("/models").unwrap_or(s).trim_end_matches('/');

    let lower = s.to_ascii_lowercase();

    if lower == "openai" || lower == "api.openai.com" || lower == "https://api.openai.com" {
        return "https://api.openai.com/v1".into();
    }
    if lower == "deepseek" || lower == "api.deepseek.com" || lower == "https://api.deepseek.com" {
        return "https://api.deepseek.com/v1".into();
    }
    if lower == "siliconflow"
        || lower == "api.siliconflow.cn"
        || lower == "https://api.siliconflow.cn"
    {
        return "https://api.siliconflow.cn/v1".into();
    }
    if lower == "dashscope"
        || lower == "dashscope.aliyuncs.com"
        || lower == "https://dashscope.aliyuncs.com"
    {
        return "https://dashscope.aliyuncs.com/compatible-mode/v1".into();
    }
    if lower == "openrouter"
        || lower == "openrouter.ai"
        || lower == "https://openrouter.ai"
        || lower == "https://openrouter.ai/api"
    {
        return "https://openrouter.ai/api/v1".into();
    }
    if lower == "groq" || lower == "api.groq.com" || lower == "https://api.groq.com" {
        return "https://api.groq.com/openai/v1".into();
    }
    if lower == "moonshot" || lower == "api.moonshot.cn" || lower == "https://api.moonshot.cn" {
        return "https://api.moonshot.cn/v1".into();
    }
    if lower == "zhipu" || lower == "open.bigmodel.cn" || lower == "https://open.bigmodel.cn" {
        return "https://open.bigmodel.cn/api/paas/v4".into();
    }
    if lower == "ollama" || lower == "localhost:11434" || lower == "http://localhost:11434" {
        return "http://localhost:11434/v1".into();
    }
    if lower == "lmstudio" || lower == "localhost:1234" || lower == "http://localhost:1234" {
        return "http://localhost:1234/v1".into();
    }

    let with_scheme = if !s.starts_with("http://") && !s.starts_with("https://") {
        if s.starts_with("localhost") || s.starts_with("127.0.0.1") {
            format!("http://{s}")
        } else {
            format!("https://{s}")
        }
    } else {
        s.to_string()
    };

    let trimmed = with_scheme.trim_end_matches('/');
    if let Ok(parsed) = Url::parse(trimmed) {
        let path = parsed.path().trim_end_matches('/');
        if path.is_empty() {
            return format!("{trimmed}/v1");
        }
    }
    trimmed.to_string()
}

fn ai_config_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("无法获取应用数据目录：{e}"))?;
    fs::create_dir_all(&dir).map_err(|e| format!("无法创建应用数据目录：{e}"))?;
    Ok(dir.join("ai-config.json"))
}

pub(crate) fn read_ai_config(app: &AppHandle) -> Result<AiConfig, String> {
    let path = ai_config_path(app)?;
    let mut cfg = if path.is_file() {
        let data = fs::read(&path).map_err(|e| format!("读取 AI 配置失败：{e}"))?;
        serde_json::from_slice::<AiConfig>(&data).map_err(|e| format!("解析 AI 配置失败：{e}"))?
    } else {
        AiConfig::default()
    };

    // Migrate legacy plaintext api_key from ai-config.json into OS keyring once.
    let legacy_key = cfg.api_key.trim().to_string();
    if !legacy_key.is_empty() {
        save_ai_api_key(&legacy_key)?;
        cfg.api_key.clear();
        if let Ok(cleaned) = serde_json::to_vec_pretty(&cfg) {
            let _ = fs::write(&path, cleaned);
        }
        cfg.has_api_key = true;
    } else {
        cfg.api_key.clear();
        cfg.has_api_key = load_ai_api_key()?.is_some();
    }
    Ok(cfg)
}

pub(crate) fn write_ai_config(app: &AppHandle, mut config: AiConfig) -> Result<(), String> {
    if is_codex_mode(&config.mode) {
        config.mode = "codex".into();
    } else {
        config.mode = "openai".into();
        config.api_url = validate_ai_api_url(&config.api_url)?;
    }
    config.model = config.model.trim().to_string();

    if config.clear_api_key {
        delete_ai_api_key()?;
    } else if !config.api_key.trim().is_empty() {
        save_ai_api_key(config.api_key.trim())?;
    }
    config.api_key.clear();
    config.clear_api_key = false;

    let path = ai_config_path(app)?;
    let data = serde_json::to_vec_pretty(&config).map_err(|e| format!("序列化配置失败：{e}"))?;
    fs::write(&path, data).map_err(|e| format!("保存 AI 配置失败：{e}"))
}

#[cfg(windows)]
fn resolve_codex_executable() -> Option<PathBuf> {
    if let Some(custom) = env::var_os("TOKENSCOPE_CODEX_CLI_PATH") {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(local_app_data) = env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        let bin_dir = local_app_data.join("OpenAI").join("Codex").join("bin");
        if let Ok(entries) = fs::read_dir(bin_dir) {
            if let Some(exe) = entries
                .flatten()
                .map(|e| e.path().join("codex.exe"))
                .filter(|p| p.is_file())
                .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
            {
                return Some(exe);
            }
        }
    }
    if let Some(path_var) = env::var_os("PATH") {
        for dir in env::split_paths(&path_var) {
            for candidate in ["codex.exe", "codex.cmd", "codex.bat"] {
                let full = dir.join(candidate);
                if full.is_file() {
                    return Some(full);
                }
            }
        }
    }
    None
}

#[cfg(windows)]
fn build_codex_command(args: &[&str]) -> Result<Command, String> {
    use std::os::windows::process::CommandExt;
    let exe = resolve_codex_executable()
        .ok_or_else(|| "未找到本地 Codex CLI，请先安装并登录 Codex".to_string())?;
    let ext = exe
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let mut command = if ext == "cmd" || ext == "bat" {
        let mut cmd = Command::new("cmd.exe");
        cmd.arg("/D").arg("/C").arg(&exe).args(args);
        cmd
    } else {
        let mut cmd = Command::new(&exe);
        cmd.args(args);
        cmd
    };
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    Ok(command)
}

#[cfg(not(windows))]
fn build_codex_command(args: &[&str]) -> Result<Command, String> {
    let executable = env::var_os("TOKENSCOPE_CODEX_CLI_PATH").unwrap_or_else(|| "codex".into());
    let mut command = Command::new(executable);
    command.args(args);
    Ok(command)
}

fn stream_codex_lines<R: Read>(mut reader: R, sender: Sender<io::Result<Vec<u8>>>) {
    let mut pending = Vec::new();
    let mut total = 0_u64;
    let mut chunk = [0_u8; 4096];
    loop {
        let read = match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(err) => {
                let _ = sender.send(Err(err));
                return;
            }
        };
        total = total.saturating_add(read as u64);
        if total > CODEX_RESPONSE_LIMIT {
            let _ = sender.send(Err(io::Error::other("Codex app-server 响应过大")));
            return;
        }
        pending.extend_from_slice(&chunk[..read]);
        while let Some(end) = pending.iter().position(|byte| *byte == b'\n') {
            let mut line = pending.drain(..=end).collect::<Vec<_>>();
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            if sender.send(Ok(line)).is_err() {
                return;
            }
        }
    }
    if !pending.is_empty() {
        let _ = sender.send(Ok(pending));
    }
}

fn wait_codex_rpc_response(
    receiver: &Receiver<io::Result<Vec<u8>>>,
    id: u64,
    deadline: Instant,
) -> Result<Value, String> {
    loop {
        let timeout = deadline.saturating_duration_since(Instant::now());
        if timeout.is_zero() {
            return Err("连接本地 Codex 超时，请检查 Codex 登录状态".into());
        }
        let line = receiver
            .recv_timeout(timeout)
            .map_err(|_| "本地 Codex 未返回响应".to_string())?
            .map_err(|e| format!("读取本地 Codex 响应失败：{e}"))?;
        let Ok(message) = serde_json::from_slice::<Value>(&line) else {
            continue;
        };
        if message.get("id").and_then(Value::as_u64) == Some(id) {
            if let Some(err) = message.get("error") {
                let msg = err
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("本地 Codex 返回错误，请确认已登录");
                return Err(msg.to_string());
            }
            return message
                .get("result")
                .cloned()
                .ok_or_else(|| "本地 Codex 返回格式无效".to_string());
        }
    }
}

pub(crate) fn parse_codex_model_list(result: &Value) -> Result<Vec<String>, String> {
    let entries = result
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| "本地 Codex 未返回模型列表".to_string())?;
    let mut visible_default = Vec::new();
    let mut visible_other = Vec::new();
    let mut all_fallback = Vec::new();
    for item in entries {
        let Some(model_id) = item
            .get("model")
            .and_then(Value::as_str)
            .or_else(|| item.get("id").and_then(Value::as_str))
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let hidden = item.get("hidden").and_then(Value::as_bool).unwrap_or(false);
        let is_default = item
            .get("isDefault")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        all_fallback.push(model_id.to_string());
        if !hidden {
            if is_default {
                visible_default.push(model_id.to_string());
            } else {
                visible_other.push(model_id.to_string());
            }
        }
    }
    let mut models = Vec::new();
    let source = if !visible_default.is_empty() || !visible_other.is_empty() {
        visible_default.into_iter().chain(visible_other).collect()
    } else {
        all_fallback
    };
    for m in source {
        if !models.contains(&m) {
            models.push(m);
        }
    }
    if models.is_empty() {
        return Err("本地 Codex 未返回可用模型".into());
    }
    Ok(models)
}

pub(crate) fn fetch_codex_models_sync() -> Result<Vec<String>, String> {
    let mut child = build_codex_command(&["app-server", "--listen", "stdio://"])?
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("启动本地 Codex 失败：{e}"))?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "无法读取本地 Codex 输出".to_string())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "无法读取本地 Codex 错误输出".to_string())?;
    let (stdout_tx, stdout_rx) = mpsc::channel();
    let stdout_reader = thread::spawn(move || stream_codex_lines(stdout, stdout_tx));
    let stderr_reader =
        thread::spawn(move || io::copy(&mut stderr.take(CODEX_RESPONSE_LIMIT), &mut io::sink()));

    let mut input = child
        .stdin
        .take()
        .ok_or_else(|| "无法写入本地 Codex 输入".to_string())?;
    let initialize = json!({
        "method": "initialize",
        "id": 1,
        "params": {
            "clientInfo": {
                "name": "tokenscope-desktop",
                "title": "TokenScope",
                "version": env!("CARGO_PKG_VERSION")
            },
            "capabilities": {}
        }
    });
    let initialized = json!({"method": "initialized", "params": {}});
    let model_list = json!({"method": "model/list", "id": 2, "params": {}});
    let deadline = Instant::now() + CODEX_MODEL_TIMEOUT;

    let response = (|| {
        serde_json::to_writer(&mut input, &initialize)
            .map_err(|_| "写入本地 Codex 失败".to_string())?;
        input
            .write_all(b"\n")
            .map_err(|_| "写入本地 Codex 失败".to_string())?;
        wait_codex_rpc_response(&stdout_rx, 1, deadline)?;
        serde_json::to_writer(&mut input, &initialized)
            .map_err(|_| "写入本地 Codex 失败".to_string())?;
        input
            .write_all(b"\n")
            .map_err(|_| "写入本地 Codex 失败".to_string())?;
        serde_json::to_writer(&mut input, &model_list)
            .map_err(|_| "写入本地 Codex 失败".to_string())?;
        input
            .write_all(b"\n")
            .map_err(|_| "写入本地 Codex 失败".to_string())?;
        wait_codex_rpc_response(&stdout_rx, 2, deadline)
    })();

    drop(input);
    let _ = child.kill();
    let _ = child.wait();
    let _ = stdout_reader.join();
    let _ = stderr_reader.join();

    parse_codex_model_list(&response?)
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn analyze_with_codex_sync(model: &str, prompt: &str) -> Result<String, String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let tmp_dir = env::temp_dir().join(format!(
        "tokenscope-codex-ai-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&tmp_dir).map_err(|e| format!("创建临时目录失败：{e}"))?;
    let _guard = TempDirGuard(tmp_dir.clone());
    let out_file = tmp_dir.join("last-message.md");

    let tmp_dir_str = tmp_dir.to_string_lossy().to_string();
    let out_file_str = out_file.to_string_lossy().to_string();
    let mut args = vec![
        "exec",
        "--ephemeral",
        "--skip-git-repo-check",
        "--sandbox",
        "read-only",
        "--color",
        "never",
        "-C",
        &tmp_dir_str,
        "-o",
        &out_file_str,
    ];
    let trimmed_model = model.trim();
    if !trimmed_model.is_empty() {
        args.push("-m");
        args.push(trimmed_model);
    }
    args.push("-");

    let mut child = build_codex_command(&args)?
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("启动本地 Codex 执行失败：{e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(prompt.as_bytes())
            .map_err(|e| format!("写入本地 Codex 提示词失败：{e}"))?;
    }

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdout_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(s) = stdout {
            let _ = s.take(CODEX_RESPONSE_LIMIT).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).to_string()
    });
    let stderr_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(s) = stderr {
            let _ = s.take(CODEX_RESPONSE_LIMIT).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).to_string()
    });

    let deadline = Instant::now() + CODEX_EXEC_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_handle.join();
                    let _ = stderr_handle.join();
                    return Err("本地 Codex 分析超时（超过 120 秒）".into());
                }
                thread::sleep(Duration::from_millis(120));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("等待本地 Codex 执行失败：{e}"));
            }
        }
    };

    let stdout_text = stdout_handle.join().unwrap_or_default();
    let stderr_text = stderr_handle.join().unwrap_or_default();

    let file_text = fs::read_to_string(&out_file).unwrap_or_default();
    let content = if !file_text.trim().is_empty() {
        file_text.trim().to_string()
    } else {
        stdout_text.trim().to_string()
    };

    if !status.success() && content.is_empty() {
        let detail = stderr_text
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("请确认本地 Codex 已登录且所选模型可用");
        return Err(format!("本地 Codex 执行失败：{detail}"));
    }
    if content.is_empty() {
        return Err("本地 Codex 未返回有效文本内容".into());
    }
    Ok(content)
}

pub(crate) async fn fetch_models(api_url: &str, api_key: &str) -> Result<Vec<String>, String> {
    let base = validate_ai_api_url(api_url)?;
    if base.is_empty() {
        return Err("请输入 API 地址".into());
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| format!("创建 HTTP 客户端失败：{e}"))?;

    let endpoint = format!("{base}/models");
    let mut req = client.get(&endpoint);
    if !api_key.trim().is_empty() {
        req = req.bearer_auth(api_key.trim());
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("连接 API 失败（{}）：{e}", endpoint))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("拉取模型失败 (HTTP {status})：{body}"));
    }

    let val: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("解析模型列表 JSON 失败：{e}"))?;

    let mut models = Vec::new();
    if let Some(data) = val.get("data").and_then(|v| v.as_array()) {
        for item in data {
            if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                models.push(id.to_string());
            }
        }
    } else if let Some(arr) = val.as_array() {
        for item in arr {
            if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                models.push(id.to_string());
            } else if let Some(s) = item.as_str() {
                models.push(s.to_string());
            }
        }
    } else if let Some(arr) = val.get("models").and_then(|v| v.as_array()) {
        for item in arr {
            if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                models.push(id.to_string());
            } else if let Some(s) = item.as_str() {
                models.push(s.to_string());
            }
        }
    }

    if models.is_empty() {
        return Err("接口未返回任何可用模型标识".into());
    }

    models.sort();
    models.dedup();
    Ok(models)
}

pub(crate) fn read_cached_summary_in_dir(dir: &Path) -> Option<SkillSummary> {
    let summary_path = dir.join(SUMMARY_FILE);
    if !summary_path.is_file() {
        return None;
    }
    let data = fs::read(&summary_path).ok()?;
    serde_json::from_slice(&data).ok()
}

pub(crate) fn get_cached_summary(id: &CustomizationId) -> Result<Option<SkillSummary>, String> {
    let (_, path) = resolve(id)?;
    let dir = path.parent().ok_or("无效的 skill 路径")?;
    let summary_path = dir.join(SUMMARY_FILE);
    if !summary_path.is_file() {
        return Ok(None);
    }
    let data = fs::read(&summary_path).map_err(|e| format!("读取摘要缓存失败：{e}"))?;
    serde_json::from_slice(&data)
        .map(Some)
        .map_err(|e| format!("解析摘要缓存失败：{e}"))
}

fn clean_brief_line(raw: &str) -> String {
    let first_line = raw
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    first_line
        .trim_start_matches(['-', '*', '•', '>', ' '])
        .replace("**", "")
        .replace("__", "")
        .replace('`', "")
        .trim()
        .trim_matches(['"', '“', '”'])
        .to_string()
}

pub(crate) fn parse_summary_sections(raw: &str) -> (String, String, String, String) {
    let mut current: Option<&str> = None;
    let mut brief_lines = Vec::new();
    let mut overview_lines = Vec::new();
    let mut scenario_lines = Vec::new();
    let mut usage_lines = Vec::new();

    let normalized = raw.replace("\r\n", "\n");
    for line in normalized.lines() {
        let trimmed = line.trim();
        let heading_text = trimmed.trim_start_matches('#').trim();
        let is_heading = trimmed.starts_with('#') && !heading_text.is_empty();
        if is_heading {
            if heading_text.contains("一句话简介") || heading_text.contains("核心简介") {
                current = Some("brief");
                continue;
            }
            if heading_text.contains("功能定位") {
                current = Some("overview");
                continue;
            }
            if heading_text.contains("适用场景") || heading_text.contains("触发时机") {
                current = Some("scenarios");
                continue;
            }
            if heading_text.contains("使用方式") || heading_text.contains("调用指南") {
                current = Some("usage");
                continue;
            }
        }
        match current {
            Some("brief") => brief_lines.push(line),
            Some("overview") => overview_lines.push(line),
            Some("scenarios") => scenario_lines.push(line),
            Some("usage") => usage_lines.push(line),
            None => overview_lines.push(line),
            _ => {}
        }
    }

    let brief = clean_brief_line(&brief_lines.join("\n"));
    let overview = overview_lines.join("\n").trim().to_string();
    let scenarios = scenario_lines.join("\n").trim().to_string();
    let usage_guide = usage_lines.join("\n").trim().to_string();

    if overview.is_empty() && usage_guide.is_empty() && scenarios.is_empty() && brief.is_empty() {
        (
            String::new(),
            raw.trim().to_string(),
            String::new(),
            String::new(),
        )
    } else {
        (brief, overview, scenarios, usage_guide)
    }
}

pub(crate) async fn analyze_skill(
    app: AppHandle,
    id: CustomizationId,
) -> Result<SkillSummary, String> {
    let cfg = read_ai_config(&app)?;
    let use_codex = is_codex_mode(&cfg.mode);

    if !use_codex {
        let base = normalize_api_url(&cfg.api_url);
        if base.is_empty() {
            return Err("未配置 AI API 地址，请在右上角【AI 助手配置】中配置".into());
        }
        if cfg.model.trim().is_empty() {
            return Err("未配置 AI 模型，请在右上角【AI 助手配置】中选择模型".into());
        }
    }

    let (_, path) = resolve(&id)?;
    let dir = path.parent().ok_or("无效的 skill 路径")?.to_path_buf();
    let content = if path.is_file() {
        fs::read_to_string(&path).map_err(|e| format!("读取 SKILL.md 失败：{e}"))?
    } else {
        return Err("找不到 SKILL.md 文件".into());
    };

    let truncated_content: String = content.chars().take(8000).collect();

    let system_prompt = "你是一位精通各类 AI 编码助手（如 Claude Code, Codex, Antigravity, Pi Agent, DeepSeek Harness 等）的资深架构师与技能分析专家。用户会提供一份 Agent Skill 的定义文件（SKILL.md）。请仔细阅读并进行专业分析，输出结构化的中文摘要。\n\n请严格按照以下四部分输出：\n\n### ✨ 一句话简介\n用 18~42 字的一句精炼中文，直接概括这个 Skill 是干什么的（不要使用 Markdown 粗体、列表符号或多余前缀，适合展示在技能卡片上）。\n\n### 💡 功能定位\n用精炼的 2~3 句话明确总结这个 Skill 的核心能力、解决了什么痛点、以及能力边界。\n\n### 🎯 适用场景\n用 2~4 条简洁要点说明它在哪些开发任务或问题场景下应该被触发或主动调用。\n\n### 🚀 使用方式与调用指南\n说明如何向 AI Agent 下达调用指令，并附 1~2 条简短实用的调用 Prompt 示例。";

    let user_prompt = format!(
        "请分析以下 Skill (名称: {}):\n\n```markdown\n{}\n```",
        id.name, truncated_content
    );

    let (assistant_content, used_model) = if use_codex {
        let combined_prompt = format!(
            "{system_prompt}\n\n请直接输出上述四部分中文 Markdown 摘要，不要调用任何工具或读写文件。\n\n{user_prompt}"
        );
        let model_arg = cfg.model.trim().to_string();
        let display_model = if model_arg.is_empty() {
            "codex (default)".to_string()
        } else {
            model_arg.clone()
        };
        let text = tauri::async_runtime::spawn_blocking(move || {
            analyze_with_codex_sync(&model_arg, &combined_prompt)
        })
        .await
        .map_err(|_| "本地 Codex 分析任务失败".to_string())??;
        (text, display_model)
    } else {
        let base = validate_ai_api_url(&cfg.api_url)?;
        let client = shared_http_client()?;
        let stored_key = load_ai_api_key()?;

        let messages = serde_json::json!([
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": user_prompt }
        ]);

        let body = serde_json::json!({
            "model": cfg.model.trim(),
            "messages": messages,
            "temperature": 0.3
        });

        let endpoint = format!("{base}/chat/completions");
        let mut req = client.post(&endpoint).json(&body);
        if let Some(key) = stored_key.as_deref() {
            if !key.trim().is_empty() {
                req = req.bearer_auth(key.trim());
            }
        }

        let resp = req
            .send()
            .await
            .map_err(|e| format!("请求 AI 接口失败：{e}"))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let err_text = resp.text().await.unwrap_or_default();
            return Err(format!("AI 接口返回错误 (HTTP {status})：{err_text}"));
        }

        let result_json: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| format!("解析 AI 响应失败：{e}"))?;
        let text = result_json
            .get("choices")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .and_then(|c| c.get("message"))
            .and_then(|m| m.get("content"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| "AI 响应中未包含有效文本内容".to_string())?
            .trim()
            .to_string();
        (text, cfg.model.clone())
    };

    let (brief, overview, scenarios, usage_guide) = parse_summary_sections(&assistant_content);

    let summary = SkillSummary {
        skill_name: id.name.clone(),
        brief,
        overview,
        scenarios,
        usage_guide,
        raw_response: assistant_content,
        model: used_model,
        updated_at_ms: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64,
    };

    if let Ok(data) = serde_json::to_vec_pretty(&summary) {
        let _ = fs::write(dir.join(SUMMARY_FILE), data);
    }

    Ok(summary)
}

#[tauri::command]
pub(crate) async fn get_ai_config(app: AppHandle) -> Result<AiConfig, String> {
    tauri::async_runtime::spawn_blocking(move || read_ai_config(&app))
        .await
        .map_err(|_| "读取 AI 配置任务异常".to_string())?
}

#[tauri::command]
pub(crate) async fn save_ai_config(app: AppHandle, config: AiConfig) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || write_ai_config(&app, config))
        .await
        .map_err(|_| "保存 AI 配置任务异常".to_string())?
}

#[tauri::command]
pub(crate) async fn fetch_ai_models(
    api_url: String,
    api_key: String,
    mode: Option<String>,
) -> Result<Vec<String>, String> {
    if mode.as_deref().is_some_and(is_codex_mode) {
        return tauri::async_runtime::spawn_blocking(fetch_codex_models_sync)
            .await
            .map_err(|_| "拉取本地 Codex 模型失败".to_string())?;
    }
    let effective_key = if !api_key.trim().is_empty() {
        Some(zeroize::Zeroizing::new(api_key.trim().to_string()))
    } else {
        tauri::async_runtime::spawn_blocking(load_ai_api_key)
            .await
            .map_err(|_| "读取系统凭据库失败".to_string())??
    };
    fetch_models(
        &api_url,
        effective_key.as_deref().map(String::as_str).unwrap_or(""),
    )
    .await
}

#[tauri::command]
pub(crate) async fn get_skill_summary(id: CustomizationId) -> Result<Option<SkillSummary>, String> {
    get_cached_summary(&id)
}

#[tauri::command]
pub(crate) async fn generate_skill_summary(
    app: AppHandle,
    id: CustomizationId,
) -> Result<SkillSummary, String> {
    analyze_skill(app, id).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_various_api_urls() {
        assert_eq!(
            normalize_api_url("api.openai.com"),
            "https://api.openai.com/v1"
        );
        assert_eq!(
            normalize_api_url("https://api.openai.com"),
            "https://api.openai.com/v1"
        );
        assert_eq!(
            normalize_api_url("api.deepseek.com"),
            "https://api.deepseek.com/v1"
        );
        assert_eq!(
            normalize_api_url("https://dashscope.aliyuncs.com"),
            "https://dashscope.aliyuncs.com/compatible-mode/v1"
        );
        assert_eq!(
            normalize_api_url("https://api.deepseek.com/v1/chat/completions"),
            "https://api.deepseek.com/v1"
        );
        assert_eq!(
            normalize_api_url("localhost:11434"),
            "http://localhost:11434/v1"
        );
        assert_eq!(
            normalize_api_url("https://my-proxy.com/api"),
            "https://my-proxy.com/api"
        );
    }

    #[test]
    fn parses_four_section_summary_and_legacy_json() {
        let raw = "### ✨ 一句话简介\n**用深模块视角**评审和重构代码接口边界。\n\n### 💡 功能定位\n建立统一架构术语。\n\n### 🎯 适用场景\n- 接口评审\n- 重构拆界\n\n### 🚀 使用方式与调用指南\n```text\n用深模块原则重构\n```";
        let (brief, overview, scenarios, usage) = parse_summary_sections(raw);
        assert_eq!(brief, "用深模块视角评审和重构代码接口边界。");
        assert_eq!(overview, "建立统一架构术语。");
        assert!(scenarios.contains("接口评审"));
        assert!(usage.contains("用深模块原则重构"));

        let legacy = r#"{"skill_name":"tdd","overview":"测试驱动开发","usage_guide":"先写测试","raw_response":"raw","model":"gpt-4o","updated_at_ms":123}"#;
        let parsed: SkillSummary = serde_json::from_str(legacy).expect("legacy json parses");
        assert_eq!(parsed.brief, "");
        assert_eq!(parsed.scenarios, "");
        assert_eq!(parsed.overview, "测试驱动开发");
    }

    #[test]
    fn parses_codex_model_list_prioritizing_default_and_hiding_hidden() {
        let payload = json!({
            "data": [
                { "id": "legacy-hidden", "model": "legacy-hidden", "hidden": true, "isDefault": false },
                { "id": "gpt-5.4", "model": "gpt-5.4", "hidden": false, "isDefault": false },
                { "id": "gpt-6.2-sol", "model": "gpt-6.2-sol", "hidden": false, "isDefault": true },
                { "id": "gpt-5.4", "model": "gpt-5.4", "hidden": false, "isDefault": false }
            ]
        });
        let models = parse_codex_model_list(&payload).unwrap();
        assert_eq!(models, vec!["gpt-6.2-sol", "gpt-5.4"]);
    }
}
