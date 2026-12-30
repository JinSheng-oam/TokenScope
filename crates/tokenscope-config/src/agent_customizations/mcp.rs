use super::{display_path, is_link, read_path, save_path, Root};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use toml_edit::{Array, DocumentMut, Item, Table, Value as TomlValue};

pub const PROVIDERS: &[&str] = &[
    "codex",
    "claude",
    "claude-desktop",
    "antigravity",
    "pi",
    "deepseek",
];

pub const REDACTED_VALUE: &str = "<redacted>";

const MAX_DESKTOP_MODE_PROBE_BYTES: u64 = 64 * 1024;

fn read_deployment_mode_is_3p(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_DESKTOP_MODE_PROBE_BYTES
    {
        return false;
    }
    let Ok(raw) = std::fs::read_to_string(path) else {
        return false;
    };
    parse_json(&raw)
        .ok()
        .and_then(|v| {
            v.get("deploymentMode")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .is_some_and(|mode| mode.eq_ignore_ascii_case("3p"))
}

#[cfg(any(windows, test))]
fn resolve_claude_desktop_windows(
    home: &Path,
    local_app_data: Option<&Path>,
    app_data: Option<&Path>,
) -> (PathBuf, bool) {
    if let Some(lad) = local_app_data {
        let packages_dir = lad.join("Packages");
        if let Ok(entries) = std::fs::read_dir(&packages_dir) {
            let mut pkgs: Vec<PathBuf> = entries
                .flatten()
                .filter_map(|entry| {
                    let ft = entry.file_type().ok()?;
                    if ft.is_symlink() || !ft.is_dir() {
                        return None;
                    }
                    let name = entry.file_name();
                    let name = name.to_str()?;
                    name.to_ascii_lowercase()
                        .starts_with("claude_")
                        .then(|| entry.path())
                })
                .collect();
            pkgs.sort();
            for pkg in pkgs {
                let local_claude_cfg = pkg
                    .join("LocalCache")
                    .join("Local")
                    .join("Claude")
                    .join("claude_desktop_config.json");
                let local_3p_dir = pkg.join("LocalCache").join("Local").join("Claude-3p");
                let local_3p_cfg = local_3p_dir.join("claude_desktop_config.json");
                let roaming_dir = pkg.join("LocalCache").join("Roaming").join("Claude");
                let roaming_cfg = roaming_dir.join("claude_desktop_config.json");

                if read_deployment_mode_is_3p(&local_claude_cfg)
                    || read_deployment_mode_is_3p(&local_3p_cfg)
                {
                    return (local_3p_cfg, true);
                }
                if roaming_cfg.is_file() || roaming_dir.is_dir() {
                    return (roaming_cfg, true);
                }
                if local_3p_cfg.is_file() || local_3p_dir.is_dir() {
                    return (local_3p_cfg, true);
                }
            }
        }
    }
    let classic_dir = app_data
        .map(|p| p.join("Claude"))
        .unwrap_or_else(|| home.join("AppData").join("Roaming").join("Claude"));
    let classic_cfg = classic_dir.join("claude_desktop_config.json");
    let installed = classic_cfg.is_file()
        || classic_dir.is_dir()
        || local_app_data.is_some_and(|p| p.join("AnthropicClaude").is_dir());
    (classic_cfg, installed)
}

fn resolve_claude_desktop_config(home: &Path) -> (PathBuf, bool) {
    #[cfg(windows)]
    {
        let local_app_data = std::env::var_os("LOCALAPPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let app_data = std::env::var_os("APPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        resolve_claude_desktop_windows(home, local_app_data.as_deref(), app_data.as_deref())
    }
    #[cfg(target_os = "macos")]
    {
        let cfg = home
            .join("Library")
            .join("Application Support")
            .join("Claude")
            .join("claude_desktop_config.json");
        let installed = cfg.is_file()
            || cfg.parent().is_some_and(Path::is_dir)
            || Path::new("/Applications/Claude.app").is_dir();
        (cfg, installed)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let cfg = super::paths::configured("XDG_CONFIG_HOME", home.join(".config"))
            .join("Claude")
            .join("claude_desktop_config.json");
        let installed = cfg.is_file() || cfg.parent().is_some_and(Path::is_dir);
        (cfg, installed)
    }
}

#[derive(Clone, Debug)]
struct McpHomes {
    codex: PathBuf,
    claude: PathBuf,
    claude_desktop: PathBuf,
    claude_desktop_installed: bool,
    gemini: PathBuf,
    pi: PathBuf,
    dsh: PathBuf,
    tokenscope: PathBuf,
}

impl McpHomes {
    fn from_env() -> Result<Self, String> {
        use super::paths::{configured, home};
        let home = home()?;
        let (claude_desktop, claude_desktop_installed) = resolve_claude_desktop_config(&home);
        Ok(Self {
            codex: configured("CODEX_HOME", home.join(".codex")),
            claude: configured("CLAUDE_CONFIG_DIR", home.clone()),
            claude_desktop,
            claude_desktop_installed,
            gemini: configured("TOKENSCOPE_GEMINI_HOME", home.join(".gemini")),
            pi: configured("PI_CODING_AGENT_DIR", home.join(".pi/agent")),
            dsh: configured("DSH_HOME", home.join(".dsh")),
            tokenscope: configured("TOKENSCOPE_HOME", home.join(".tokenscope")),
        })
    }

    #[cfg(test)]
    fn from_root(root: &Path) -> Self {
        Self {
            codex: root.join(".codex"),
            claude: root.join(".claude_home"),
            claude_desktop: root.join("Claude/claude_desktop_config.json"),
            claude_desktop_installed: false,
            gemini: root.join(".gemini"),
            pi: root.join(".pi/agent"),
            dsh: root.join(".dsh"),
            tokenscope: root.join(".tokenscope"),
        }
    }

    fn provider_installed(&self, provider: &str, check_system: bool) -> bool {
        if provider == "claude-desktop" {
            return (check_system && self.claude_desktop_installed)
                || self.claude_desktop.is_file();
        }
        if check_system && super::paths::skill_provider_installed(provider) {
            return true;
        }
        let Ok(target) = Target::for_provider_with_homes(self, provider, Some("desktop")) else {
            return provider == "deepseek" && self.dsh.join("settings.yaml").exists();
        };
        target.path.is_file()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Toml,
    Json,
    Deepseek,
}

struct Target {
    provider: String,
    path: PathBuf,
    format: Format,
    overlay: Option<PathBuf>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpServerEntry {
    pub name: String,
    pub transport: String,
    pub command: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    pub url: Option<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    pub cwd: Option<String>,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub has_extra_fields: bool,
}

fn default_enabled() -> bool {
    true
}

#[derive(Serialize)]
pub struct McpView {
    pub path: String,
    pub format: &'static str,
    pub draft: String,
    pub revision: String,
    pub servers: Vec<McpServerEntry>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpProviderStatus {
    pub provider: String,
    pub installed: bool,
    pub ready: bool,
    pub path: String,
    pub format: String,
    pub revision: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpDeployment {
    pub provider: String,
    pub name: String,
    pub enabled: bool,
    pub transport: String,
    pub entry: McpServerEntry,
    pub differs_from_canonical: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpLibraryItem {
    pub key: String,
    pub name: String,
    pub canonical: McpServerEntry,
    pub in_central: bool,
    pub enabled: bool,
    pub has_divergence: bool,
    pub deployments: Vec<McpDeployment>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpLibrary {
    pub central_path: String,
    pub items: Vec<McpLibraryItem>,
    pub providers: Vec<McpProviderStatus>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpBatchImportResult {
    pub library: McpLibrary,
    pub imported_names: Vec<String>,
    pub skipped_names: Vec<String>,
}

impl Target {
    fn for_provider(provider: &str, profile: Option<&str>) -> Result<Self, String> {
        let homes = McpHomes::from_env()?;
        Self::for_provider_with_homes(&homes, provider, profile)
    }

    fn central_with_homes(homes: &McpHomes) -> Result<Self, String> {
        let path = homes.tokenscope.join("mcp.json");
        if !path.is_absolute() || path.ancestors().any(is_link) {
            return Err("统一 MCP 库路径必须是本机绝对路径，且不能包含符号链接".into());
        }
        Ok(Self {
            provider: "library".into(),
            path,
            format: Format::Json,
            overlay: None,
        })
    }

    fn expected_path_for_display(
        homes: &McpHomes,
        provider: &str,
        profile: Option<&str>,
    ) -> (String, &'static str) {
        match provider {
            "codex" => (display_path(&homes.codex.join("config.toml")), "TOML"),
            "claude" => (display_path(&homes.claude.join(".claude.json")), "JSON"),
            "claude-desktop" => (display_path(&homes.claude_desktop), "JSON"),
            "antigravity" => (
                display_path(&homes.gemini.join("config/mcp_config.json")),
                "JSON",
            ),
            "pi" => (display_path(&homes.pi.join("mcp.json")), "JSON"),
            "deepseek" => {
                let p = profile
                    .filter(|value| matches!(*value, "desktop" | "web"))
                    .unwrap_or("desktop");
                (
                    display_path(&homes.dsh.join("profiles").join(p).join("cordis.patch.yml")),
                    "JSON",
                )
            }
            _ => (String::new(), "JSON"),
        }
    }

    fn for_provider_with_homes(
        homes: &McpHomes,
        provider: &str,
        profile: Option<&str>,
    ) -> Result<Self, String> {
        let mut overlay = None;
        let (path, format) = match provider {
            "codex" => (homes.codex.join("config.toml"), Format::Toml),
            "claude" => (homes.claude.join(".claude.json"), Format::Json),
            "claude-desktop" => (homes.claude_desktop.clone(), Format::Json),
            "antigravity" => (homes.gemini.join("config/mcp_config.json"), Format::Json),
            "pi" => (homes.pi.join("mcp.json"), Format::Json),
            "deepseek" => {
                let profile = match profile {
                    Some(value @ ("desktop" | "web")) => value,
                    _ => return Err("请选择 DeepSeek Desktop 或 Web 配置档案".into()),
                };
                let directory = homes.dsh.join("profiles").join(profile);
                if !directory.join("package.json").is_file() {
                    return Err("尚未初始化该 DeepSeek 配置档案，请先在原应用中打开一次".into());
                }
                overlay = Some(homes.dsh.join("cordis.patch.yml"));
                (directory.join("cordis.patch.yml"), Format::Deepseek)
            }
            _ => return Err("不支持此 Agent 的 MCP 配置".into()),
        };
        if !path.is_absolute()
            || path.ancestors().any(is_link)
            || overlay.as_ref().is_some_and(|p| p.ancestors().any(is_link))
        {
            return Err("MCP 配置路径必须是本机绝对路径，且不能包含符号链接".into());
        }
        Ok(Self {
            provider: provider.to_owned(),
            path,
            format,
            overlay,
        })
    }

    fn root(&self) -> Result<Root, String> {
        Ok(Root {
            id: "mcp-config",
            path: self.path.parent().ok_or("MCP 配置目录无效")?.to_path_buf(),
            kind: "config",
            names: &[],
        })
    }

    fn view(&self, raw: Option<&str>) -> Result<McpView, String> {
        let (format, draft) = match self.format {
            Format::Deepseek => ("JSON", super::dsh_mcp::draft(raw.unwrap_or_default())?),
            Format::Toml => {
                let mut isolated = DocumentMut::new();
                if let Some(section) = parse_toml(raw.unwrap_or_default())?.remove("mcp_servers") {
                    if section.as_table_like().is_none() {
                        return Err("原配置的 mcp_servers 必须是表".into());
                    }
                    isolated.insert("mcp_servers", section);
                }
                let draft = if isolated.is_empty() {
                    "[mcp_servers]\n".into()
                } else {
                    isolated.to_string()
                };
                ("TOML", draft)
            }
            Format::Json => {
                let mut existing = parse_json(raw.unwrap_or("{}"))?;
                let servers = existing
                    .as_object_mut()
                    .ok_or("原配置必须是 JSON 对象")?
                    .remove("mcpServers")
                    .unwrap_or_else(|| serde_json::json!({}));
                if !servers.is_object() {
                    return Err("原配置的 mcpServers 必须是对象".into());
                }
                (
                    "JSON",
                    serde_json::to_string_pretty(&serde_json::json!({"mcpServers": servers}))
                        .map_err(|_| "无法显示 MCP 配置")?,
                )
            }
        };
        let servers = extract_servers(self.format, &draft)?;
        Ok(McpView {
            path: display_path(&self.path),
            format,
            draft,
            revision: revision(&self.path, raw),
            servers,
        })
    }
}

fn clean_opt(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn normalize_transport(
    raw: Option<&str>,
    has_url: bool,
    has_command: bool,
    format: Format,
) -> String {
    match raw.map(str::trim).unwrap_or_default() {
        "stdio" => "stdio".into(),
        "sse" => "sse".into(),
        "streamable-http" | "streamableHttp" => "streamable-http".into(),
        "http" => {
            if format == Format::Deepseek {
                "streamable-http".into()
            } else {
                "http".into()
            }
        }
        _ if has_url && !has_command => {
            if format == Format::Deepseek {
                "streamable-http".into()
            } else {
                "http".into()
            }
        }
        _ => "stdio".into(),
    }
}

fn extract_servers(format: Format, draft: &str) -> Result<Vec<McpServerEntry>, String> {
    let mut result = Vec::new();
    match format {
        Format::Toml => {
            let doc = parse_toml(draft)?;
            let Some(table) = doc.get("mcp_servers").and_then(Item::as_table_like) else {
                return Ok(result);
            };
            const KNOWN: &[&str] = &[
                "command",
                "args",
                "url",
                "cwd",
                "env",
                "http_headers",
                "headers",
                "enabled",
                "disabled",
                "transport",
                "type",
            ];
            for (name, item) in table.iter() {
                let Some(server) = item.as_table_like() else {
                    continue;
                };
                let command = clean_opt(server.get("command").and_then(Item::as_str));
                let args = server
                    .get("args")
                    .and_then(Item::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(TomlValue::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                let url = clean_opt(server.get("url").and_then(Item::as_str));
                let cwd = clean_opt(server.get("cwd").and_then(Item::as_str));
                let env = server
                    .get("env")
                    .and_then(Item::as_table_like)
                    .map(|tbl| {
                        tbl.iter()
                            .filter_map(|(k, v)| v.as_str().map(|s| (k.to_owned(), s.to_owned())))
                            .collect()
                    })
                    .unwrap_or_default();
                let headers = server
                    .get("http_headers")
                    .or_else(|| server.get("headers"))
                    .and_then(Item::as_table_like)
                    .map(|tbl| {
                        tbl.iter()
                            .filter_map(|(k, v)| v.as_str().map(|s| (k.to_owned(), s.to_owned())))
                            .collect()
                    })
                    .unwrap_or_default();
                let enabled = if let Some(v) = server.get("enabled").and_then(Item::as_bool) {
                    v
                } else if let Some(disabled) = server.get("disabled").and_then(Item::as_bool) {
                    !disabled
                } else {
                    true
                };
                let transport = normalize_transport(
                    server
                        .get("transport")
                        .or_else(|| server.get("type"))
                        .and_then(Item::as_str),
                    url.is_some(),
                    command.is_some(),
                    format,
                );
                let has_extra_fields = server.iter().any(|(k, _)| !KNOWN.contains(&k));
                result.push(McpServerEntry {
                    name: name.to_owned(),
                    transport,
                    command,
                    args,
                    url,
                    env,
                    headers,
                    cwd,
                    enabled,
                    has_extra_fields,
                });
            }
        }
        Format::Json | Format::Deepseek => {
            let doc = parse_json(draft)?;
            let Some(servers) = doc.get("mcpServers").and_then(Value::as_object) else {
                return Ok(result);
            };
            const KNOWN: &[&str] = &[
                "command",
                "args",
                "url",
                "serverUrl",
                "cwd",
                "env",
                "headers",
                "enabled",
                "disabled",
                "transport",
                "type",
            ];
            for (name, val) in servers {
                let Some(obj) = val.as_object() else {
                    continue;
                };
                let command = clean_opt(obj.get("command").and_then(Value::as_str));
                let args = obj
                    .get("args")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                let url = clean_opt(
                    obj.get("url")
                        .or_else(|| obj.get("serverUrl"))
                        .and_then(Value::as_str),
                );
                let cwd = clean_opt(obj.get("cwd").and_then(Value::as_str));
                let env = obj
                    .get("env")
                    .and_then(Value::as_object)
                    .map(|map| {
                        map.iter()
                            .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
                            .collect()
                    })
                    .unwrap_or_default();
                let headers = obj
                    .get("headers")
                    .and_then(Value::as_object)
                    .map(|map| {
                        map.iter()
                            .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
                            .collect()
                    })
                    .unwrap_or_default();
                let enabled = if let Some(v) = obj.get("enabled").and_then(Value::as_bool) {
                    v
                } else if let Some(disabled) = obj.get("disabled").and_then(Value::as_bool) {
                    !disabled
                } else {
                    true
                };
                let transport = normalize_transport(
                    obj.get("transport")
                        .or_else(|| obj.get("type"))
                        .and_then(Value::as_str),
                    url.is_some(),
                    command.is_some(),
                    format,
                );
                let has_extra_fields = obj.keys().any(|k| !KNOWN.contains(&k.as_str()));
                result.push(McpServerEntry {
                    name: name.clone(),
                    transport,
                    command,
                    args,
                    url,
                    env,
                    headers,
                    cwd,
                    enabled,
                    has_extra_fields,
                });
            }
        }
    }
    Ok(result)
}

fn validate_entry(format: Format, entry: &mut McpServerEntry) -> Result<(), String> {
    entry.name = entry.name.trim().to_owned();
    if entry.name.is_empty()
        || entry.name.len() > 128
        || entry
            .name
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("服务器名称不能为空，且不能包含空白或控制字符".into());
    }
    if format == Format::Deepseek
        && (entry.name.len() > 32
            || !entry
                .name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
    {
        return Err("DeepSeek 服务器名称仅允许 1–32 个英文字母、数字、下划线或连字符".into());
    }

    let transport = entry.transport.trim();
    entry.transport = match transport {
        "stdio" => "stdio".into(),
        "http" => {
            if format == Format::Deepseek {
                "streamable-http".into()
            } else {
                "http".into()
            }
        }
        "streamable-http" => {
            if format == Format::Deepseek {
                "streamable-http".into()
            } else {
                "http".into()
            }
        }
        "sse" => {
            if format == Format::Deepseek {
                return Err("DeepSeek 仅支持 stdio 或 streamable-http 传输方式".into());
            }
            "sse".into()
        }
        _ => return Err("不支持的传输方式，请选择 stdio 或 HTTP".into()),
    };

    entry.command = clean_opt(entry.command.as_deref());
    entry.url = clean_opt(entry.url.as_deref());
    entry.cwd = clean_opt(entry.cwd.as_deref());
    entry.args = entry
        .args
        .iter()
        .map(|arg| arg.trim().to_owned())
        .filter(|arg| !arg.is_empty())
        .collect();

    if entry.transport == "stdio" {
        let Some(cmd) = entry.command.as_deref() else {
            return Err("本地进程模式必须填写启动命令".into());
        };
        if cmd.chars().any(char::is_control) {
            return Err("启动命令不能包含控制字符".into());
        }
        if entry
            .args
            .iter()
            .any(|arg| arg.chars().any(char::is_control))
        {
            return Err("命令参数不能包含控制字符".into());
        }
        if entry
            .cwd
            .as_deref()
            .is_some_and(|cwd| cwd.chars().any(char::is_control))
        {
            return Err("工作目录不能包含控制字符".into());
        }
    } else {
        let Some(url) = entry.url.as_deref() else {
            return Err("远端服务模式必须填写服务地址（URL）".into());
        };
        if (!url.starts_with("http://") && !url.starts_with("https://"))
            || url.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return Err("服务地址必须是以 http:// 或 https:// 开头的有效 URL".into());
        }
    }

    let mut clean_env = BTreeMap::new();
    for (k, v) in &entry.env {
        let key = k.trim();
        if key.is_empty() {
            continue;
        }
        if key.contains('=') || key.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(format!("环境变量名无效：{key}"));
        }
        if v.chars().any(char::is_control) {
            return Err(format!("环境变量 {key} 的值不能包含控制字符"));
        }
        clean_env.insert(key.to_owned(), v.clone());
    }
    entry.env = clean_env;

    let mut clean_headers = BTreeMap::new();
    for (k, v) in &entry.headers {
        let key = k.trim();
        if key.is_empty() {
            continue;
        }
        if key.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(format!("请求头名称无效：{key}"));
        }
        if v.chars().any(char::is_control) {
            return Err(format!("请求头 {key} 的值不能包含控制字符"));
        }
        clean_headers.insert(key.to_owned(), v.clone());
    }
    entry.headers = clean_headers;
    Ok(())
}

fn upsert_server_in_draft(
    format: Format,
    provider: &str,
    draft: &str,
    original_name: Option<&str>,
    mut entry: McpServerEntry,
) -> Result<String, String> {
    validate_entry(format, &mut entry)?;
    let original_name = original_name.map(str::trim).filter(|s| !s.is_empty());

    match format {
        Format::Toml => {
            let mut doc = parse_toml(draft)?;
            if doc.get("mcp_servers").is_none() {
                doc.insert("mcp_servers", Item::Table(Table::new()));
            }
            let servers = doc
                .get_mut("mcp_servers")
                .and_then(Item::as_table_mut)
                .ok_or("mcp_servers 必须是表")?;
            let is_rename = original_name.is_some_and(|old| old != entry.name);
            if (original_name.is_none() || is_rename) && servers.contains_key(&entry.name) {
                return Err(format!("已存在同名 MCP 服务器：{}", entry.name));
            }
            let mut table = original_name
                .and_then(|old| servers.remove(old))
                .and_then(|item| item.into_table().ok())
                .unwrap_or_default();

            if entry.transport == "stdio" {
                table.remove("url");
                table.remove("http_headers");
                table.remove("headers");
                table.remove("transport");
                table.remove("type");
                if let Some(cmd) = entry.command.as_deref() {
                    table.insert("command", toml_edit::value(cmd));
                }
                if entry.args.is_empty() {
                    table.remove("args");
                } else {
                    let mut arr = Array::new();
                    for arg in &entry.args {
                        arr.push(arg.as_str());
                    }
                    table.insert("args", Item::Value(TomlValue::Array(arr)));
                }
                if let Some(cwd) = entry.cwd.as_deref() {
                    table.insert("cwd", toml_edit::value(cwd));
                } else {
                    table.remove("cwd");
                }
                if entry.env.is_empty() {
                    table.remove("env");
                } else {
                    let mut env_tbl = Table::new();
                    for (k, v) in &entry.env {
                        env_tbl.insert(k, toml_edit::value(v.as_str()));
                    }
                    table.insert("env", Item::Table(env_tbl));
                }
            } else {
                table.remove("command");
                table.remove("args");
                table.remove("cwd");
                table.remove("env");
                if let Some(url) = entry.url.as_deref() {
                    table.insert("url", toml_edit::value(url));
                }
                if entry.transport == "sse" {
                    table.insert("type", toml_edit::value("sse"));
                } else {
                    table.remove("type");
                    table.remove("transport");
                }
                if entry.headers.is_empty() {
                    table.remove("http_headers");
                    table.remove("headers");
                } else {
                    table.remove("headers");
                    let mut hdr_tbl = Table::new();
                    for (k, v) in &entry.headers {
                        hdr_tbl.insert(k, toml_edit::value(v.as_str()));
                    }
                    table.insert("http_headers", Item::Table(hdr_tbl));
                }
            }

            table.remove("disabled");
            if !entry.enabled {
                table.insert("enabled", toml_edit::value(false));
            } else if table.contains_key("enabled") {
                table.insert("enabled", toml_edit::value(true));
            }

            servers.insert(&entry.name, Item::Table(table));
            Ok(doc.to_string())
        }
        Format::Json | Format::Deepseek => {
            let mut doc = parse_json(draft)?;
            let root = doc.as_object_mut().ok_or("配置必须是 JSON 对象")?;
            if !root.contains_key("mcpServers") {
                root.insert("mcpServers".into(), Value::Object(Map::new()));
            }
            let servers = root
                .get_mut("mcpServers")
                .and_then(Value::as_object_mut)
                .ok_or("mcpServers 必须是对象")?;
            let is_rename = original_name.is_some_and(|old| old != entry.name);
            if (original_name.is_none() || is_rename) && servers.contains_key(&entry.name) {
                return Err(format!("已存在同名 MCP 服务器：{}", entry.name));
            }
            let mut obj = original_name
                .and_then(|old| servers.remove(old))
                .and_then(|val| match val {
                    Value::Object(map) => Some(map),
                    _ => None,
                })
                .unwrap_or_default();

            let used_server_url = obj.contains_key("serverUrl") && !obj.contains_key("url");

            if entry.transport == "stdio" {
                obj.remove("url");
                obj.remove("serverUrl");
                obj.remove("headers");
                if format == Format::Deepseek {
                    obj.remove("type");
                    obj.insert("transport".into(), Value::String("stdio".into()));
                } else if provider == "claude" || obj.contains_key("type") {
                    obj.remove("transport");
                    obj.insert("type".into(), Value::String("stdio".into()));
                } else {
                    obj.remove("transport");
                    obj.remove("type");
                }
                if let Some(cmd) = entry.command.as_deref() {
                    obj.insert("command".into(), Value::String(cmd.to_owned()));
                }
                if entry.args.is_empty() {
                    obj.remove("args");
                } else {
                    obj.insert(
                        "args".into(),
                        Value::Array(entry.args.iter().cloned().map(Value::String).collect()),
                    );
                }
                if let Some(cwd) = entry.cwd.as_deref() {
                    obj.insert("cwd".into(), Value::String(cwd.to_owned()));
                } else {
                    obj.remove("cwd");
                }
                if entry.env.is_empty() {
                    obj.remove("env");
                } else {
                    obj.insert(
                        "env".into(),
                        Value::Object(
                            entry
                                .env
                                .iter()
                                .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                                .collect(),
                        ),
                    );
                }
            } else {
                obj.remove("command");
                obj.remove("args");
                obj.remove("cwd");
                obj.remove("env");
                if format == Format::Deepseek {
                    obj.remove("type");
                    obj.remove("serverUrl");
                    obj.insert("transport".into(), Value::String("streamable-http".into()));
                    if let Some(url) = entry.url.as_deref() {
                        obj.insert("url".into(), Value::String(url.to_owned()));
                    }
                } else {
                    obj.remove("transport");
                    if provider == "claude" || entry.transport == "sse" || obj.contains_key("type")
                    {
                        obj.insert("type".into(), Value::String(entry.transport.clone()));
                    }
                    if let Some(url) = entry.url.as_deref() {
                        if used_server_url && provider == "antigravity" {
                            obj.remove("url");
                            obj.insert("serverUrl".into(), Value::String(url.to_owned()));
                        } else {
                            obj.remove("serverUrl");
                            obj.insert("url".into(), Value::String(url.to_owned()));
                        }
                    }
                }
                if entry.headers.is_empty() {
                    obj.remove("headers");
                } else {
                    obj.insert(
                        "headers".into(),
                        Value::Object(
                            entry
                                .headers
                                .iter()
                                .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                                .collect(),
                        ),
                    );
                }
            }

            if format == Format::Deepseek {
                obj.remove("disabled");
                if !entry.enabled {
                    obj.insert("enabled".into(), Value::Bool(false));
                } else {
                    obj.remove("enabled");
                }
            } else if obj.contains_key("enabled") {
                obj.remove("disabled");
                obj.insert("enabled".into(), Value::Bool(entry.enabled));
            } else {
                obj.remove("enabled");
                if !entry.enabled {
                    obj.insert("disabled".into(), Value::Bool(true));
                } else {
                    obj.remove("disabled");
                }
            }

            servers.insert(entry.name, Value::Object(obj));
            serde_json::to_string_pretty(&doc).map_err(|_| "无法编码 MCP 配置".into())
        }
    }
}

fn delete_server_in_draft(format: Format, draft: &str, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("缺少要删除的服务器名称".into());
    }
    match format {
        Format::Toml => {
            let mut doc = parse_toml(draft)?;
            if let Some(servers) = doc.get_mut("mcp_servers").and_then(Item::as_table_mut) {
                servers.remove(name);
            }
            Ok(doc.to_string())
        }
        Format::Json | Format::Deepseek => {
            let mut doc = parse_json(draft)?;
            if let Some(servers) = doc.get_mut("mcpServers").and_then(Value::as_object_mut) {
                servers.remove(name);
            }
            serde_json::to_string_pretty(&doc).map_err(|_| "无法编码 MCP 配置".into())
        }
    }
}

fn revision(path: &Path, raw: Option<&str>) -> String {
    let mut hash = Sha256::new();
    hash.update(path.as_os_str().as_encoded_bytes());
    hash.update([0, u8::from(raw.is_some())]);
    hash.update(raw.unwrap_or_default());
    format!("{:x}", hash.finalize())
}

fn parse_toml(text: &str) -> Result<DocumentMut, String> {
    text.trim_start_matches('\u{feff}')
        .parse()
        .map_err(|_| "TOML 格式无效；请检查原文件或编辑内容".into())
}

pub fn parse_json(text: &str) -> Result<Value, String> {
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|error| {
        format!(
            "JSON 格式无效（第 {} 行，第 {} 列）；请检查原文件或编辑内容",
            error.line(),
            error.column()
        )
    })
}

fn merge(format: Format, raw: Option<&str>, draft: &str) -> Result<String, String> {
    if draft.len() > 1024 * 1024 {
        return Err("MCP 配置超过 1 MiB".into());
    }
    match format {
        Format::Deepseek => Err("缺少 DeepSeek 配置档案".into()),
        Format::Toml => {
            let mut edited = parse_toml(draft)?;
            let servers = edited
                .remove("mcp_servers")
                .ok_or("请保留 mcp_servers 表")?;
            if !edited.is_empty()
                || servers.as_table_like().is_none_or(|table| {
                    table
                        .iter()
                        .any(|(_, server)| server.as_table_like().is_none())
                })
            {
                return Err("只能编辑 mcp_servers 表，每个服务必须是独立的表".into());
            }
            let mut existing = parse_toml(raw.unwrap_or_default())?;
            existing.insert("mcp_servers", servers);
            Ok(existing.to_string())
        }
        Format::Json => {
            let mut edited = parse_json(draft)?;
            let edited = edited.as_object_mut().ok_or("配置必须是 JSON 对象")?;
            let servers = edited
                .remove("mcpServers")
                .ok_or("请保留 mcpServers 对象")?;
            if !edited.is_empty()
                || servers
                    .as_object()
                    .is_none_or(|map| map.values().any(|server| !server.is_object()))
            {
                return Err("只能编辑 mcpServers，每个服务必须是 JSON 对象".into());
            }
            let mut existing = parse_json(raw.unwrap_or("{}"))?;
            existing
                .as_object_mut()
                .ok_or("原配置必须是 JSON 对象")?
                .insert("mcpServers".into(), servers);
            serde_json::to_string_pretty(&existing)
                .map(|text| text + "\n")
                .map_err(|_| "无法编码 MCP 配置".into())
        }
    }
}

pub fn read_config(provider: &str, profile: Option<&str>) -> Result<McpView, String> {
    let target = Target::for_provider(provider, profile)?;
    let raw = read_path(&target.root()?, &target.path)?;
    target.view(raw.as_deref())
}

pub fn save_config(
    provider: &str,
    profile: Option<&str>,
    expected: &str,
    draft: &str,
) -> Result<McpView, String> {
    let _guard = crate::mutation_lock("mcp")?;
    let target = Target::for_provider(provider, profile)?;
    let root = target.root()?;
    let raw = read_path(&root, &target.path)?;
    if expected != revision(&target.path, raw.as_deref()) {
        return Err("配置已在外部修改，请重新读取后再保存".into());
    }
    let next = if let Some(overlay) = &target.overlay {
        if draft.len() > 1024 * 1024 {
            return Err("MCP 配置超过 1 MiB".into());
        }
        let home = read_path(&root, overlay)?;
        super::dsh_mcp::merge(
            raw.as_deref().unwrap_or_default(),
            home.as_deref().unwrap_or_default(),
            draft,
        )?
    } else {
        merge(target.format, raw.as_deref(), draft)?
    };
    let view = target.view(Some(&next))?;
    save_path(&root, &target.path, raw, next)?;
    Ok(view)
}

fn apply_draft(
    target: &Target,
    root: &Root,
    raw: Option<&str>,
    draft: &str,
) -> Result<String, String> {
    if let Some(overlay) = &target.overlay {
        if draft.len() > 1024 * 1024 {
            return Err("MCP 配置超过 1 MiB".into());
        }
        let home = read_path(root, overlay)?;
        super::dsh_mcp::merge(
            raw.unwrap_or_default(),
            home.as_deref().unwrap_or_default(),
            draft,
        )
    } else {
        merge(target.format, raw, draft)
    }
}

pub fn upsert_server(
    provider: &str,
    profile: Option<&str>,
    expected: &str,
    original_name: Option<&str>,
    entry: McpServerEntry,
) -> Result<McpView, String> {
    let _guard = crate::mutation_lock("mcp")?;
    let target = Target::for_provider(provider, profile)?;
    let root = target.root()?;
    let raw = read_path(&root, &target.path)?;
    if expected != revision(&target.path, raw.as_deref()) {
        return Err("配置已在外部修改，请重新读取后再保存".into());
    }
    let current = target.view(raw.as_deref())?;
    let updated_draft = upsert_server_in_draft(
        target.format,
        &target.provider,
        &current.draft,
        original_name,
        entry,
    )?;
    let next = apply_draft(&target, &root, raw.as_deref(), &updated_draft)?;
    let view = target.view(Some(&next))?;
    save_path(&root, &target.path, raw, next)?;
    Ok(view)
}

pub fn delete_server(
    provider: &str,
    profile: Option<&str>,
    expected: &str,
    name: &str,
) -> Result<McpView, String> {
    let _guard = crate::mutation_lock("mcp")?;
    let target = Target::for_provider(provider, profile)?;
    let root = target.root()?;
    let raw = read_path(&root, &target.path)?;
    if expected != revision(&target.path, raw.as_deref()) {
        return Err("配置已在外部修改，请重新读取后再保存".into());
    }
    let current = target.view(raw.as_deref())?;
    let updated_draft = delete_server_in_draft(target.format, &current.draft, name)?;
    let next = apply_draft(&target, &root, raw.as_deref(), &updated_draft)?;
    let view = target.view(Some(&next))?;
    save_path(&root, &target.path, raw, next)?;
    Ok(view)
}

fn canonical_transport_key(transport: &str) -> &str {
    match transport.trim() {
        "streamable-http" | "streamableHttp" | "http" => "http",
        other => other,
    }
}

fn entries_semantically_equal(a: &McpServerEntry, b: &McpServerEntry) -> bool {
    canonical_transport_key(&a.transport) == canonical_transport_key(&b.transport)
        && a.command == b.command
        && a.args == b.args
        && a.url == b.url
        && a.env == b.env
        && a.headers == b.headers
        && a.cwd == b.cwd
}

fn find_matching_server<'a>(
    servers: &'a [McpServerEntry],
    name: &str,
) -> Option<&'a McpServerEntry> {
    servers.iter().find(|entry| entry.name == name).or_else(|| {
        servers
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(name))
    })
}

fn upsert_target_server(
    target: &Target,
    original_name: Option<&str>,
    entry: McpServerEntry,
) -> Result<(), String> {
    let root = target.root()?;
    let raw = read_path(&root, &target.path)?;
    let current = target.view(raw.as_deref())?;
    let resolved_original = original_name
        .and_then(|orig| find_matching_server(&current.servers, orig).map(|s| s.name.as_str()))
        .or_else(|| find_matching_server(&current.servers, &entry.name).map(|s| s.name.as_str()));
    let updated_draft = upsert_server_in_draft(
        target.format,
        &target.provider,
        &current.draft,
        resolved_original,
        entry,
    )?;
    let next = apply_draft(target, &root, raw.as_deref(), &updated_draft)?;
    target.view(Some(&next))?;
    save_path(&root, &target.path, raw, next)?;
    Ok(())
}

fn delete_target_server(target: &Target, name: &str) -> Result<bool, String> {
    let root = target.root()?;
    let raw = read_path(&root, &target.path)?;
    let current = target.view(raw.as_deref())?;
    let Some(existing) = find_matching_server(&current.servers, name) else {
        return Ok(false);
    };
    let matched_name = existing.name.clone();
    let updated_draft = delete_server_in_draft(target.format, &current.draft, &matched_name)?;
    let next = apply_draft(target, &root, raw.as_deref(), &updated_draft)?;
    target.view(Some(&next))?;
    save_path(&root, &target.path, raw, next)?;
    Ok(true)
}

fn build_mcp_library_with_homes(
    homes: &McpHomes,
    profile: Option<&str>,
    check_system: bool,
) -> Result<McpLibrary, String> {
    let resolved_profile = match profile {
        Some(value @ ("desktop" | "web")) => Some(value),
        None => Some("desktop"),
        Some(other) => Some(other),
    };

    let central_target = Target::central_with_homes(homes)?;
    let central_root = central_target.root()?;
    let central_raw = read_path(&central_root, &central_target.path)?;
    let central_view = central_target.view(central_raw.as_deref())?;
    let central_path = central_view.path.clone();

    struct GroupAccum {
        name: String,
        central: Option<McpServerEntry>,
        deployments: Vec<(String, McpServerEntry)>,
    }

    let mut groups: BTreeMap<String, GroupAccum> = BTreeMap::new();
    for entry in central_view.servers {
        let key = format!("mcp:{}", entry.name.to_ascii_lowercase());
        groups.entry(key).or_insert_with(|| GroupAccum {
            name: entry.name.clone(),
            central: Some(entry),
            deployments: Vec::new(),
        });
    }

    let mut providers = Vec::with_capacity(PROVIDERS.len());
    for &provider in PROVIDERS {
        let base_installed = homes.provider_installed(provider, check_system);
        match Target::for_provider_with_homes(homes, provider, resolved_profile) {
            Err(err) => {
                let (path, format) =
                    Target::expected_path_for_display(homes, provider, resolved_profile);
                providers.push(McpProviderStatus {
                    provider: provider.to_owned(),
                    installed: base_installed,
                    ready: false,
                    path,
                    format: format.to_owned(),
                    revision: None,
                    error: Some(err),
                });
            }
            Ok(target) => {
                let file_exists = target.path.is_file();
                let read_result = target
                    .root()
                    .and_then(|root| read_path(&root, &target.path))
                    .and_then(|raw| target.view(raw.as_deref()));
                match read_result {
                    Err(err) => {
                        let (_, format) =
                            Target::expected_path_for_display(homes, provider, resolved_profile);
                        providers.push(McpProviderStatus {
                            provider: provider.to_owned(),
                            installed: base_installed || file_exists,
                            ready: false,
                            path: display_path(&target.path),
                            format: format.to_owned(),
                            revision: None,
                            error: Some(err),
                        });
                    }
                    Ok(view) => {
                        let installed = base_installed || file_exists || !view.servers.is_empty();
                        providers.push(McpProviderStatus {
                            provider: provider.to_owned(),
                            installed,
                            ready: true,
                            path: view.path,
                            format: view.format.to_owned(),
                            revision: Some(view.revision),
                            error: None,
                        });
                        for entry in view.servers {
                            let key = format!("mcp:{}", entry.name.to_ascii_lowercase());
                            let group = groups.entry(key).or_insert_with(|| GroupAccum {
                                name: entry.name.clone(),
                                central: None,
                                deployments: Vec::new(),
                            });
                            group.deployments.push((provider.to_owned(), entry));
                        }
                    }
                }
            }
        }
    }

    let mut items: Vec<McpLibraryItem> = groups
        .into_iter()
        .map(|(key, acc)| {
            let in_central = acc.central.is_some();
            let canonical = acc
                .central
                .or_else(|| {
                    acc.deployments
                        .iter()
                        .find(|(_, entry)| entry.enabled)
                        .map(|(_, entry)| entry.clone())
                })
                .or_else(|| acc.deployments.first().map(|(_, entry)| entry.clone()))
                .expect("group must have central or deployment");
            let mut has_divergence = false;
            let mut any_enabled = false;
            let deployments = acc
                .deployments
                .into_iter()
                .map(|(provider, entry)| {
                    let differs = !entries_semantically_equal(&canonical, &entry);
                    if differs {
                        has_divergence = true;
                    }
                    if entry.enabled {
                        any_enabled = true;
                    }
                    McpDeployment {
                        provider,
                        name: entry.name.clone(),
                        enabled: entry.enabled,
                        transport: entry.transport.clone(),
                        entry,
                        differs_from_canonical: differs,
                    }
                })
                .collect();
            McpLibraryItem {
                key,
                name: acc.name,
                canonical,
                in_central,
                enabled: any_enabled,
                has_divergence,
                deployments,
            }
        })
        .collect();

    items.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.name.cmp(&b.name))
    });

    Ok(McpLibrary {
        central_path,
        items,
        providers,
    })
}

fn set_mcp_provider_enabled_with_homes(
    homes: &McpHomes,
    name: &str,
    source_entry: McpServerEntry,
    target_provider: &str,
    profile: Option<&str>,
    enabled: bool,
    check_system: bool,
) -> Result<McpLibrary, String> {
    let target = Target::for_provider_with_homes(homes, target_provider, profile)?;
    let root = target.root()?;
    let raw = read_path(&root, &target.path)?;
    let current = target.view(raw.as_deref())?;

    if let Some(existing) = find_matching_server(&current.servers, name) {
        if existing.enabled != enabled {
            let mut next_entry = existing.clone();
            next_entry.enabled = enabled;
            upsert_target_server(&target, Some(&existing.name), next_entry)?;
        }
    } else if enabled {
        let mut next_entry = source_entry;
        if !name.trim().is_empty() {
            next_entry.name = name.trim().to_owned();
        }
        next_entry.enabled = true;
        upsert_target_server(&target, None, next_entry)?;
    }

    build_mcp_library_with_homes(homes, profile, check_system)
}

fn set_mcp_all_enabled_with_homes(
    homes: &McpHomes,
    name: &str,
    source_entry: McpServerEntry,
    target_providers: &[String],
    profile: Option<&str>,
    enabled: bool,
    check_system: bool,
) -> Result<McpLibrary, String> {
    let mut ready_targets = Vec::new();
    for provider in target_providers {
        if !homes.provider_installed(provider, check_system) {
            continue;
        }
        let Ok(target) = Target::for_provider_with_homes(homes, provider, profile) else {
            continue;
        };
        let Ok(root) = target.root() else {
            continue;
        };
        let Ok(raw) = read_path(&root, &target.path) else {
            continue;
        };
        let Ok(view) = target.view(raw.as_deref()) else {
            continue;
        };
        let existing = find_matching_server(&view.servers, name).cloned();
        ready_targets.push((target, existing));
    }

    if ready_targets.is_empty() {
        return Err("没有可操作的已安装 Agent MCP 配置".into());
    }

    if !enabled {
        for (target, existing) in ready_targets {
            if let Some(mut entry) = existing {
                if entry.enabled {
                    entry.enabled = false;
                    upsert_target_server(&target, Some(&entry.name.clone()), entry)?;
                }
            }
        }
    } else {
        let any_existing = ready_targets.iter().any(|(_, existing)| existing.is_some());
        if any_existing {
            for (target, existing) in ready_targets {
                if let Some(mut entry) = existing {
                    if !entry.enabled {
                        entry.enabled = true;
                        let matched_name = entry.name.clone();
                        upsert_target_server(&target, Some(&matched_name), entry)?;
                    }
                }
            }
        } else {
            for (target, _) in &ready_targets {
                let mut probe = source_entry.clone();
                if !name.trim().is_empty() {
                    probe.name = name.trim().to_owned();
                }
                probe.enabled = true;
                validate_entry(target.format, &mut probe)?;
            }
            for (target, _) in ready_targets {
                let mut next_entry = source_entry.clone();
                if !name.trim().is_empty() {
                    next_entry.name = name.trim().to_owned();
                }
                next_entry.enabled = true;
                upsert_target_server(&target, None, next_entry)?;
            }
        }
    }

    build_mcp_library_with_homes(homes, profile, check_system)
}

#[allow(clippy::too_many_arguments)]
fn save_mcp_library_server_with_homes(
    homes: &McpHomes,
    original_name: Option<&str>,
    entry: McpServerEntry,
    target_providers: &[String],
    remove_from_providers: &[String],
    provider_states: Option<&BTreeMap<String, bool>>,
    profile: Option<&str>,
    save_to_central: bool,
    check_system: bool,
) -> Result<McpLibrary, String> {
    if !save_to_central && target_providers.is_empty() {
        return Err("请选择至少一个 MCP 保存目标".into());
    }
    let mut central_probe = entry.clone();
    validate_entry(Format::Json, &mut central_probe)?;

    let mut targets_to_write = Vec::with_capacity(target_providers.len());
    for provider in target_providers {
        let target = Target::for_provider_with_homes(homes, provider, profile)?;
        let mut provider_entry = entry.clone();
        if let Some(states) = provider_states {
            if let Some(&enabled) = states.get(provider) {
                provider_entry.enabled = enabled;
            }
        }
        let mut probe = provider_entry.clone();
        validate_entry(target.format, &mut probe)?;
        targets_to_write.push((target, provider_entry));
    }

    if save_to_central {
        let central = Target::central_with_homes(homes)?;
        upsert_target_server(&central, original_name, central_probe)?;
    }

    for (target, provider_entry) in targets_to_write {
        upsert_target_server(&target, original_name, provider_entry)?;
    }

    let delete_lookup = original_name.unwrap_or(&entry.name);
    for provider in remove_from_providers {
        if target_providers.iter().any(|p| p == provider) {
            continue;
        }
        if let Ok(target) = Target::for_provider_with_homes(homes, provider, profile) {
            let _ = delete_target_server(&target, delete_lookup)?;
        }
    }

    build_mcp_library_with_homes(homes, profile, check_system)
}

fn save_mcp_provider_server_with_homes(
    homes: &McpHomes,
    target_provider: &str,
    original_name: Option<&str>,
    mut entry: McpServerEntry,
    profile: Option<&str>,
    check_system: bool,
) -> Result<McpLibrary, String> {
    let target = Target::for_provider_with_homes(homes, target_provider, profile)?;
    validate_entry(target.format, &mut entry)?;
    upsert_target_server(&target, original_name, entry)?;
    build_mcp_library_with_homes(homes, profile, check_system)
}

fn import_mcp_library_batch_with_homes(
    homes: &McpHomes,
    entries: Vec<McpServerEntry>,
    target_providers: &[String],
    profile: Option<&str>,
    save_to_central: bool,
    overwrite_existing: bool,
    check_system: bool,
) -> Result<McpBatchImportResult, String> {
    if entries.is_empty() {
        return Err("没有可导入的 MCP 服务器".into());
    }
    if !save_to_central && target_providers.is_empty() {
        return Err("请选择至少一个 MCP 导入目标".into());
    }
    let mut validated_entries = Vec::with_capacity(entries.len());
    for mut entry in entries {
        validate_entry(Format::Json, &mut entry)?;
        for provider in target_providers {
            let target = Target::for_provider_with_homes(homes, provider, profile)?;
            let mut probe = entry.clone();
            validate_entry(target.format, &mut probe)?;
        }
        validated_entries.push(entry);
    }

    let existing_library = build_mcp_library_with_homes(homes, profile, check_system)?;
    let existing_keys: std::collections::HashSet<String> = existing_library
        .items
        .into_iter()
        .map(|item| item.key)
        .collect();

    let mut imported_names = Vec::new();
    let mut skipped_names = Vec::new();
    for entry in validated_entries {
        let key = format!("mcp:{}", entry.name.to_ascii_lowercase());
        if !overwrite_existing && existing_keys.contains(&key) {
            skipped_names.push(entry.name);
            continue;
        }
        let existing_original = if existing_keys.contains(&key) {
            Some(entry.name.as_str())
        } else {
            None
        };
        if save_to_central {
            let central = Target::central_with_homes(homes)?;
            upsert_target_server(&central, existing_original, entry.clone())?;
        }
        for provider in target_providers {
            let target = Target::for_provider_with_homes(homes, provider, profile)?;
            upsert_target_server(&target, existing_original, entry.clone())?;
        }
        imported_names.push(entry.name);
    }

    let library = build_mcp_library_with_homes(homes, profile, check_system)?;
    Ok(McpBatchImportResult {
        library,
        imported_names,
        skipped_names,
    })
}

fn delete_mcp_library_server_with_homes(
    homes: &McpHomes,
    name: &str,
    target_providers: &[String],
    profile: Option<&str>,
    delete_central: bool,
    check_system: bool,
) -> Result<McpLibrary, String> {
    let providers_to_remove: Vec<&str> = if target_providers.is_empty() {
        PROVIDERS.to_vec()
    } else {
        target_providers.iter().map(String::as_str).collect()
    };
    for provider in providers_to_remove {
        if let Ok(target) = Target::for_provider_with_homes(homes, provider, profile) {
            let _ = delete_target_server(&target, name)?;
        }
    }
    if delete_central {
        let central = Target::central_with_homes(homes)?;
        let _ = delete_target_server(&central, name)?;
    }
    build_mcp_library_with_homes(homes, profile, check_system)
}

pub fn redact_server_entry(entry: &McpServerEntry) -> McpServerEntry {
    let mut redacted = entry.clone();
    for val in redacted.env.values_mut() {
        *val = REDACTED_VALUE.into();
    }
    for val in redacted.headers.values_mut() {
        *val = REDACTED_VALUE.into();
    }
    redacted
}

pub fn redact_library(lib: &McpLibrary) -> McpLibrary {
    let mut redacted = lib.clone();
    for item in &mut redacted.items {
        item.canonical = redact_server_entry(&item.canonical);
        for dep in &mut item.deployments {
            dep.entry = redact_server_entry(&dep.entry);
        }
    }
    redacted
}

pub fn redact_batch_import_result(res: &McpBatchImportResult) -> McpBatchImportResult {
    McpBatchImportResult {
        library: redact_library(&res.library),
        imported_names: res.imported_names.clone(),
        skipped_names: res.skipped_names.clone(),
    }
}

pub fn parse_json_entries(raw: &str) -> Result<Vec<McpServerEntry>, String> {
    let val = parse_json(raw)?;
    if let Some(obj) = val.as_object() {
        if obj.contains_key("mcpServers") {
            return extract_servers(Format::Json, raw);
        }
        let looks_like_single = ["command", "url", "serverUrl", "transport", "type"]
            .iter()
            .any(|k| obj.get(*k).is_some_and(Value::is_string));
        if looks_like_single {
            let name = obj
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("server");
            let wrapped = serde_json::json!({ "mcpServers": { name: val } }).to_string();
            return extract_servers(Format::Json, &wrapped);
        }
        let wrapped = serde_json::json!({ "mcpServers": val }).to_string();
        return extract_servers(Format::Json, &wrapped);
    }
    if val.is_array() {
        let entries: Vec<McpServerEntry> = serde_json::from_value(val)
            .map_err(|e| format!("MCP 服务器数组 JSON 格式无效：{e}"))?;
        return Ok(entries);
    }
    Err("无效的 MCP JSON：请提供 mcpServers 对象、服务器映射对象或服务器数组".into())
}

pub fn list_library(profile: Option<&str>) -> Result<McpLibrary, String> {
    let homes = McpHomes::from_env()?;
    build_mcp_library_with_homes(&homes, profile, true)
}

pub fn set_provider_enabled(
    name: &str,
    source_entry: McpServerEntry,
    target_provider: &str,
    profile: Option<&str>,
    enabled: bool,
) -> Result<McpLibrary, String> {
    let _guard = crate::mutation_lock("mcp")?;
    let homes = McpHomes::from_env()?;
    set_mcp_provider_enabled_with_homes(
        &homes,
        name,
        source_entry,
        target_provider,
        profile,
        enabled,
        true,
    )
}

pub fn set_all_enabled(
    name: &str,
    source_entry: McpServerEntry,
    target_providers: &[String],
    profile: Option<&str>,
    enabled: bool,
) -> Result<McpLibrary, String> {
    let _guard = crate::mutation_lock("mcp")?;
    let homes = McpHomes::from_env()?;
    set_mcp_all_enabled_with_homes(
        &homes,
        name,
        source_entry,
        target_providers,
        profile,
        enabled,
        true,
    )
}

pub fn save_library_server(
    original_name: Option<&str>,
    entry: McpServerEntry,
    target_providers: &[String],
    remove_from_providers: &[String],
    provider_states: Option<&BTreeMap<String, bool>>,
    profile: Option<&str>,
    save_to_central: bool,
) -> Result<McpLibrary, String> {
    let _guard = crate::mutation_lock("mcp")?;
    let homes = McpHomes::from_env()?;
    save_mcp_library_server_with_homes(
        &homes,
        original_name,
        entry,
        target_providers,
        remove_from_providers,
        provider_states,
        profile,
        save_to_central,
        true,
    )
}

pub fn save_provider_server(
    target_provider: &str,
    original_name: Option<&str>,
    entry: McpServerEntry,
    profile: Option<&str>,
) -> Result<McpLibrary, String> {
    let _guard = crate::mutation_lock("mcp")?;
    let homes = McpHomes::from_env()?;
    save_mcp_provider_server_with_homes(
        &homes,
        target_provider,
        original_name,
        entry,
        profile,
        true,
    )
}

pub fn import_library_batch(
    entries: Vec<McpServerEntry>,
    target_providers: &[String],
    profile: Option<&str>,
    save_to_central: bool,
    overwrite_existing: bool,
) -> Result<McpBatchImportResult, String> {
    let _guard = crate::mutation_lock("mcp")?;
    let homes = McpHomes::from_env()?;
    import_mcp_library_batch_with_homes(
        &homes,
        entries,
        target_providers,
        profile,
        save_to_central,
        overwrite_existing,
        true,
    )
}

pub fn delete_library_server(
    name: &str,
    target_providers: &[String],
    profile: Option<&str>,
    delete_central: bool,
) -> Result<McpLibrary, String> {
    let _guard = crate::mutation_lock("mcp")?;
    let homes = McpHomes::from_env()?;
    delete_mcp_library_server_with_homes(
        &homes,
        name,
        target_providers,
        profile,
        delete_central,
        true,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_json_entries_handles_single_server_without_name() {
        let raw = r#"{"transport":"http","url":"https://example.com/mcp","headers":{"Authorization":"Bearer x"},"env":{"API_KEY":"y"}}"#;
        let entries = parse_json_entries(raw).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].transport, "http");
        assert_eq!(entries[0].url.as_deref(), Some("https://example.com/mcp"));
        assert_eq!(
            entries[0].headers.get("Authorization").map(String::as_str),
            Some("Bearer x")
        );
        let redacted = redact_server_entry(&entries[0]);
        assert_eq!(
            redacted.headers.get("Authorization").map(String::as_str),
            Some(REDACTED_VALUE)
        );
        assert_eq!(
            redacted.env.get("API_KEY").map(String::as_str),
            Some(REDACTED_VALUE)
        );
    }

    #[test]
    fn edits_only_the_mcp_section() {
        let raw = "# preferences\nmodel = \"test\"\n\n[mcp_servers.old]\ncommand = \"old\"\n\n[other]\nkey = true\n";
        let next = merge(
            Format::Toml,
            Some(raw),
            "[mcp_servers.new]\ncommand = \"new\"\n",
        )
        .unwrap();
        assert!(next.contains("# preferences\nmodel = \"test\""));
        let doc = parse_toml(&next).unwrap();
        assert!(doc["other"]["key"].as_bool().unwrap());
        assert!(doc["mcp_servers"].get("old").is_none());
        assert_eq!(doc["mcp_servers"]["new"]["command"].as_str(), Some("new"));
        let next = merge(
            Format::Json,
            Some(r#"{"account":{"id":"test"},"mcpServers":{"old":{}}}"#),
            r#"{"mcpServers":{"new":{"url":"https://example.invalid/mcp"}}}"#,
        )
        .unwrap();
        assert_eq!(parse_json(&next).unwrap()["account"]["id"], "test");
        assert!(merge(Format::Json, None, r#"{"account":{},"mcpServers":{}}"#).is_err());
    }

    #[test]
    fn structured_upsert_extract_and_delete_preserves_extra_fields() {
        let toml_draft = "[mcp_servers.fs]\ncommand = \"npx\"\nargs = [\"-y\", \"server-fs\"]\nstartup_timeout_sec = 30\n";
        let servers = extract_servers(Format::Toml, toml_draft).unwrap();
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0].name, "fs");
        assert!(servers[0].has_extra_fields);

        let mut updated = servers[0].clone();
        updated.args.push("/tmp".into());
        updated.env.insert("API_KEY".into(), "secret".into());
        updated.enabled = false;
        let next_toml =
            upsert_server_in_draft(Format::Toml, "codex", toml_draft, Some("fs"), updated).unwrap();
        let doc = parse_toml(&next_toml).unwrap();
        assert_eq!(
            doc["mcp_servers"]["fs"]["startup_timeout_sec"].as_integer(),
            Some(30)
        );
        assert_eq!(doc["mcp_servers"]["fs"]["enabled"].as_bool(), Some(false));
        assert_eq!(
            doc["mcp_servers"]["fs"]["env"]["API_KEY"].as_str(),
            Some("secret")
        );

        // Duplicate name rejected when adding new
        let dup = McpServerEntry {
            name: "fs".into(),
            transport: "stdio".into(),
            command: Some("node".into()),
            args: vec![],
            url: None,
            env: BTreeMap::new(),
            headers: BTreeMap::new(),
            cwd: None,
            enabled: true,
            has_extra_fields: false,
        };
        assert!(upsert_server_in_draft(Format::Toml, "codex", &next_toml, None, dup).is_err());

        // Remote HTTP server in JSON + DeepSeek round-trip
        let remote = McpServerEntry {
            name: "docs".into(),
            transport: "http".into(),
            command: None,
            args: vec![],
            url: Some("https://example.invalid/mcp".into()),
            env: BTreeMap::new(),
            headers: BTreeMap::from([("Authorization".into(), "Bearer tok".into())]),
            cwd: None,
            enabled: true,
            has_extra_fields: false,
        };
        let dsh_draft = upsert_server_in_draft(
            Format::Deepseek,
            "deepseek",
            r#"{"mcpServers":{}}"#,
            None,
            remote.clone(),
        )
        .unwrap();
        let dsh_servers = extract_servers(Format::Deepseek, &dsh_draft).unwrap();
        assert_eq!(dsh_servers.len(), 1);
        assert_eq!(dsh_servers[0].transport, "streamable-http");
        assert_eq!(
            dsh_servers[0].url.as_deref(),
            Some("https://example.invalid/mcp")
        );

        let after_delete = delete_server_in_draft(Format::Deepseek, &dsh_draft, "docs").unwrap();
        assert!(extract_servers(Format::Deepseek, &after_delete)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn unified_mcp_library_aggregates_toggles_deploys_and_deletes_safely() {
        let root = std::env::temp_dir().join(format!(
            "tokenscope-mcp-unified-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        // macOS 的临时目录位于符号链接（/var → /private/var）之下，先规范成真实路径。
        std::fs::create_dir_all(&root).unwrap();
        let root = std::fs::canonicalize(&root).unwrap();
        let homes = McpHomes::from_root(&root);
        std::fs::create_dir_all(&homes.codex).unwrap();
        std::fs::create_dir_all(&homes.claude).unwrap();
        std::fs::create_dir_all(homes.gemini.join("config")).unwrap();
        std::fs::create_dir_all(&homes.pi).unwrap();
        std::fs::create_dir_all(homes.dsh.join("profiles/desktop")).unwrap();
        std::fs::write(homes.dsh.join("profiles/desktop/package.json"), "{}").unwrap();

        std::fs::write(
            homes.codex.join("config.toml"),
            "[mcp_servers.fs]\ncommand = \"npx\"\nargs = [\"-y\", \"server-fs\"]\nstartup_timeout_sec = 30\n",
        )
        .unwrap();
        std::fs::write(
            homes.claude.join(".claude.json"),
            r#"{"mcpServers":{"fs":{"type":"stdio","command":"npx","args":["-y","server-fs-alt"],"disabled":true}}}"#,
        )
        .unwrap();

        let lib = build_mcp_library_with_homes(&homes, Some("desktop"), false).unwrap();
        assert_eq!(lib.items.len(), 1);
        let item = &lib.items[0];
        assert_eq!(item.name, "fs");
        assert!(item.enabled);
        assert!(item.has_divergence);
        assert_eq!(item.deployments.len(), 2);

        // Toggle Codex off while preserving extra field `startup_timeout_sec`
        let lib = set_mcp_provider_enabled_with_homes(
            &homes,
            "fs",
            item.canonical.clone(),
            "codex",
            Some("desktop"),
            false,
            false,
        )
        .unwrap();
        assert!(!lib.items[0].enabled);
        let codex_doc =
            parse_toml(&std::fs::read_to_string(homes.codex.join("config.toml")).unwrap()).unwrap();
        assert_eq!(
            codex_doc["mcp_servers"]["fs"]["startup_timeout_sec"].as_integer(),
            Some(30)
        );
        assert_eq!(
            codex_doc["mcp_servers"]["fs"]["enabled"].as_bool(),
            Some(false)
        );

        // Deploy & enable fs to Antigravity by clicking its provider toggle
        let lib = set_mcp_provider_enabled_with_homes(
            &homes,
            "fs",
            item.canonical.clone(),
            "antigravity",
            Some("desktop"),
            true,
            false,
        )
        .unwrap();
        assert_eq!(lib.items[0].deployments.len(), 3);
        assert!(lib.items[0].enabled);

        // Global disable turns off all deployed enabled providers without removing configs
        let targets = vec![
            "codex".into(),
            "claude".into(),
            "antigravity".into(),
            "pi".into(),
            "deepseek".into(),
        ];
        let lib = set_mcp_all_enabled_with_homes(
            &homes,
            "fs",
            lib.items[0].canonical.clone(),
            &targets,
            Some("desktop"),
            false,
            false,
        )
        .unwrap();
        assert!(!lib.items[0].enabled);
        assert_eq!(lib.items[0].deployments.len(), 3);

        // Save new central+multi-agent server and verify DeepSeek streamable-http adaptation
        let context7 = McpServerEntry {
            name: "context7".into(),
            transport: "http".into(),
            command: None,
            args: vec![],
            url: Some("https://mcp.context7.com/mcp".into()),
            env: BTreeMap::new(),
            headers: BTreeMap::new(),
            cwd: None,
            enabled: true,
            has_extra_fields: false,
        };
        let lib = save_mcp_library_server_with_homes(
            &homes,
            None,
            context7,
            &["codex".into(), "deepseek".into()],
            &[],
            None,
            Some("desktop"),
            true,
            false,
        )
        .unwrap();
        let ctx_item = lib.items.iter().find(|i| i.name == "context7").unwrap();
        assert!(ctx_item.in_central);
        assert!(!ctx_item.has_divergence);
        assert_eq!(ctx_item.deployments.len(), 2);

        // Batch import preserves skip/overwrite behavior
        let batch = vec![
            McpServerEntry {
                name: "context7".into(),
                transport: "http".into(),
                command: None,
                args: vec![],
                url: Some("https://changed.invalid/mcp".into()),
                env: BTreeMap::new(),
                headers: BTreeMap::new(),
                cwd: None,
                enabled: true,
                has_extra_fields: false,
            },
            McpServerEntry {
                name: "memory".into(),
                transport: "stdio".into(),
                command: Some("npx".into()),
                args: vec!["-y".into(), "@modelcontextprotocol/server-memory".into()],
                url: None,
                env: BTreeMap::new(),
                headers: BTreeMap::new(),
                cwd: None,
                enabled: true,
                has_extra_fields: false,
            },
        ];
        let imported = import_mcp_library_batch_with_homes(
            &homes,
            batch,
            &["pi".into()],
            Some("desktop"),
            true,
            false,
            false,
        )
        .unwrap();
        assert_eq!(imported.imported_names, vec!["memory"]);
        assert_eq!(imported.skipped_names, vec!["context7"]);

        let after_del = delete_mcp_library_server_with_homes(
            &homes,
            "context7",
            &targets,
            Some("desktop"),
            true,
            false,
        )
        .unwrap();
        assert!(after_del.items.iter().all(|i| i.name != "context7"));

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn save_mcp_provider_server_updates_only_target_provider() {
        let root = std::env::temp_dir().join(format!(
            "tokenscope-mcp-provider-save-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        // macOS 的临时目录位于符号链接（/var → /private/var）之下，先规范成真实路径。
        std::fs::create_dir_all(&root).unwrap();
        let root = std::fs::canonicalize(&root).unwrap();
        let codex_home = root.join(".codex");
        let claude_home = root.join("claude-home");
        let antigravity_home = root.join(".gemini");
        let pi_home = root.join(".pi");
        let deepseek_home = root.join(".dsh");
        let central_home = root.join(".tokenscope");
        std::fs::create_dir_all(&codex_home).unwrap();
        std::fs::create_dir_all(&claude_home).unwrap();
        std::fs::create_dir_all(&central_home).unwrap();

        std::fs::write(
            codex_home.join("config.toml"),
            "[mcp_servers.magpie]\nurl = \"http://127.0.0.1:3425/mcp/run/magpie\"\n",
        )
        .unwrap();
        std::fs::write(
            claude_home.join(".claude.json"),
            r#"{"mcpServers":{"magpie":{"type":"stdio","command":"magpie.exe","args":["mcp","memory"]}}}"#,
        )
        .unwrap();
        std::fs::write(
            central_home.join("mcp.json"),
            r#"{"mcpServers":{"magpie":{"command":"npx","args":["magpie"]}}}"#,
        )
        .unwrap();

        let homes = McpHomes {
            codex: codex_home,
            claude: claude_home.clone(),
            claude_desktop: root.join("Claude/claude_desktop_config.json"),
            claude_desktop_installed: false,
            gemini: antigravity_home,
            pi: pi_home,
            dsh: deepseek_home,
            tokenscope: central_home.clone(),
        };

        let updated_claude = McpServerEntry {
            name: "magpie".into(),
            transport: "stdio".into(),
            command: Some("magpie.exe".into()),
            args: vec!["mcp".into(), "memory".into(), "--verbose".into()],
            url: None,
            env: BTreeMap::from([("LOG".into(), "debug".into())]),
            headers: BTreeMap::new(),
            cwd: None,
            enabled: false,
            has_extra_fields: false,
        };

        let lib = save_mcp_provider_server_with_homes(
            &homes,
            "claude",
            Some("magpie"),
            updated_claude,
            Some("desktop"),
            false,
        )
        .unwrap();

        let item = lib.items.iter().find(|i| i.name == "magpie").unwrap();
        // Central and Codex remain untouched while Claude receives the new config
        assert_eq!(item.canonical.command.as_deref(), Some("npx"));
        assert_eq!(item.canonical.args, vec!["magpie"]);
        let codex_dep = item
            .deployments
            .iter()
            .find(|d| d.provider == "codex")
            .unwrap();
        assert_eq!(
            codex_dep.entry.url.as_deref(),
            Some("http://127.0.0.1:3425/mcp/run/magpie")
        );
        let claude_dep = item
            .deployments
            .iter()
            .find(|d| d.provider == "claude")
            .unwrap();
        assert_eq!(claude_dep.entry.args, vec!["mcp", "memory", "--verbose"]);
        assert_eq!(
            claude_dep.entry.env.get("LOG").map(String::as_str),
            Some("debug")
        );
        assert!(!claude_dep.enabled);
        assert!(claude_dep.differs_from_canonical);

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn claude_desktop_resolves_msix_3p_roaming_and_classic_and_omits_stdio_type() {
        let root = std::env::temp_dir().join(format!(
            "tokenscope-claude-desktop-mcp-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let root = std::fs::canonicalize(&root).unwrap();

        let lad = root.join("LocalAppData");
        let appdata = root.join("RoamingAppData");
        let classic_dir = appdata.join("Claude");
        std::fs::create_dir_all(&classic_dir).unwrap();
        std::fs::write(
            classic_dir.join("claude_desktop_config.json"),
            r#"{"mcpServers":{}}"#,
        )
        .unwrap();

        // Classic fallback when no MSIX package exists.
        let (path, installed) = resolve_claude_desktop_windows(&root, Some(&lad), Some(&appdata));
        assert!(installed);
        assert_eq!(path, classic_dir.join("claude_desktop_config.json"));

        // MSIX standard Roaming path takes precedence when present without 3p mode.
        let pkg = lad.join("Packages/Claude_demo123/LocalCache");
        let msix_roaming = pkg.join("Roaming/Claude");
        std::fs::create_dir_all(&msix_roaming).unwrap();
        std::fs::write(
            msix_roaming.join("claude_desktop_config.json"),
            r#"{"preferences":{}}"#,
        )
        .unwrap();
        let (path, installed) = resolve_claude_desktop_windows(&root, Some(&lad), Some(&appdata));
        assert!(installed);
        assert_eq!(path, msix_roaming.join("claude_desktop_config.json"));

        // MSIX 3p mode redirects active config to Local/Claude-3p.
        let msix_local = pkg.join("Local/Claude");
        let msix_3p = pkg.join("Local/Claude-3p");
        std::fs::create_dir_all(&msix_local).unwrap();
        std::fs::create_dir_all(&msix_3p).unwrap();
        std::fs::write(
            msix_local.join("claude_desktop_config.json"),
            r#"{"deploymentMode":"3p"}"#,
        )
        .unwrap();
        let cfg_3p = msix_3p.join("claude_desktop_config.json");
        std::fs::write(&cfg_3p, r#"{"deploymentMode":"3p","mcpServers":{}}"#).unwrap();

        let (path, installed) = resolve_claude_desktop_windows(&root, Some(&lad), Some(&appdata));
        assert!(installed);
        assert_eq!(path, cfg_3p);

        // Saving a stdio server to claude-desktop keeps deploymentMode and omits `type`.
        let mut homes = McpHomes::from_root(&root);
        homes.claude_desktop = cfg_3p.clone();
        homes.claude_desktop_installed = true;
        let entry = McpServerEntry {
            name: "obsidian".into(),
            transport: "stdio".into(),
            command: Some("npx".into()),
            args: vec!["-y".into(), "obsidian-mcp".into()],
            url: None,
            env: BTreeMap::new(),
            headers: BTreeMap::new(),
            cwd: None,
            enabled: true,
            has_extra_fields: false,
        };
        save_mcp_provider_server_with_homes(
            &homes,
            "claude-desktop",
            None,
            entry,
            Some("desktop"),
            false,
        )
        .unwrap();
        let saved: Value = parse_json(&std::fs::read_to_string(&cfg_3p).unwrap()).unwrap();
        assert_eq!(saved["deploymentMode"], "3p");
        assert_eq!(saved["mcpServers"]["obsidian"]["command"], "npx");
        assert!(saved["mcpServers"]["obsidian"].get("type").is_none());

        let _ = std::fs::remove_dir_all(root);
    }
}
