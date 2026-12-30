use serde::{Deserialize, Serialize};
use std::{fs, path::Path, time::Duration};

pub const CONFIG_FILE: &str = "update-network.json";
const MAX_PROXY_URL_LEN: usize = 512;
pub const GIT_HTTP_TIMEOUT: Duration = Duration::from_secs(10);
const PROXY_ENV_KEYS: &[&str] = &[
    "HTTP_PROXY",
    "http_proxy",
    "HTTPS_PROXY",
    "https_proxy",
    "ALL_PROXY",
    "all_proxy",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateProxyMode {
    #[default]
    System,
    Custom,
    Direct,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateNetworkConfig {
    #[serde(default)]
    pub mode: UpdateProxyMode,
    #[serde(default)]
    pub url: String,
}

pub fn normalize_proxy_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("请输入代理地址".into());
    }
    if trimmed.len() > MAX_PROXY_URL_LEN {
        return Err("代理地址过长".into());
    }
    if trimmed
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err("代理地址不能包含空白或控制字符".into());
    }

    let candidate = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    let url = reqwest::Url::parse(&candidate).map_err(|_| "代理地址格式无效".to_string())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("仅支持 HTTP 或 HTTPS 代理".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("代理地址不能包含账号或密码，请改用系统代理或认证代理工具".into());
    }
    if url.host_str().is_none() {
        return Err("代理地址缺少主机名".into());
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err("代理地址不能包含查询参数或片段".into());
    }
    if !matches!(url.path(), "" | "/") {
        return Err("代理地址不能包含路径".into());
    }

    let mut normalized = url.to_string();
    if normalized.ends_with('/') {
        normalized.pop();
    }
    Ok(normalized)
}

pub fn normalize_config(config: UpdateNetworkConfig) -> Result<UpdateNetworkConfig, String> {
    match config.mode {
        UpdateProxyMode::System | UpdateProxyMode::Direct => Ok(UpdateNetworkConfig {
            mode: config.mode,
            url: String::new(),
        }),
        UpdateProxyMode::Custom => Ok(UpdateNetworkConfig {
            mode: UpdateProxyMode::Custom,
            url: normalize_proxy_url(&config.url)?,
        }),
    }
}

pub fn load_config_from_dir(dir: &Path) -> UpdateNetworkConfig {
    let path = dir.join(CONFIG_FILE);
    let Ok(raw) = fs::read_to_string(path) else {
        return UpdateNetworkConfig::default();
    };
    serde_json::from_str::<UpdateNetworkConfig>(&raw)
        .ok()
        .and_then(|config| normalize_config(config).ok())
        .unwrap_or_default()
}

pub fn save_config_to_dir(
    dir: &Path,
    config: UpdateNetworkConfig,
) -> Result<UpdateNetworkConfig, String> {
    let normalized = normalize_config(config)?;
    let payload =
        serde_json::to_vec_pretty(&normalized).map_err(|_| "无法序列化更新网络设置".to_string())?;
    fs::create_dir_all(dir).map_err(|e| format!("创建更新设置目录失败：{e}"))?;
    fs::write(dir.join(CONFIG_FILE), payload).map_err(|e| format!("保存更新网络设置失败：{e}"))?;
    Ok(normalized)
}

pub fn apply_proxy(
    builder: reqwest::ClientBuilder,
    config: &UpdateNetworkConfig,
) -> Result<reqwest::ClientBuilder, String> {
    match config.mode {
        UpdateProxyMode::System => Ok(builder),
        UpdateProxyMode::Direct => Ok(builder.no_proxy()),
        UpdateProxyMode::Custom => {
            let proxy =
                reqwest::Proxy::all(config.url.as_str()).map_err(|_| "自定义代理地址无效")?;
            Ok(builder.proxy(proxy))
        }
    }
}

pub fn apply_proxy_blocking(
    builder: reqwest::blocking::ClientBuilder,
    config: &UpdateNetworkConfig,
) -> Result<reqwest::blocking::ClientBuilder, String> {
    match config.mode {
        UpdateProxyMode::System => Ok(builder),
        UpdateProxyMode::Direct => Ok(builder.no_proxy()),
        UpdateProxyMode::Custom => {
            let proxy =
                reqwest::Proxy::all(config.url.as_str()).map_err(|_| "自定义代理地址无效")?;
            Ok(builder.proxy(proxy))
        }
    }
}

#[cfg(windows)]
fn parse_windows_proxy_server(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = if trimmed.contains('=') {
        let mut https_val = None;
        let mut http_val = None;
        for part in trimmed.split(';') {
            let Some((scheme, value)) = part.trim().split_once('=') else {
                continue;
            };
            let scheme = scheme.trim().to_ascii_lowercase();
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            match scheme.as_str() {
                "https" => https_val = Some(value),
                "http" => http_val = Some(value),
                _ => {}
            }
        }
        https_val.or(http_val)?
    } else {
        trimmed
    };
    normalize_proxy_url(candidate).ok()
}

#[cfg(windows)]
fn format_windows_proxy_override(raw: &str) -> Option<String> {
    let mut entries = Vec::new();
    for item in raw.split(';') {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.eq_ignore_ascii_case("<local>") {
            for local in ["localhost", "127.0.0.1", "::1"] {
                if !entries
                    .iter()
                    .any(|e: &String| e.eq_ignore_ascii_case(local))
                {
                    entries.push(local.to_string());
                }
            }
        } else if !entries.iter().any(|e| e.eq_ignore_ascii_case(trimmed)) {
            entries.push(trimmed.to_string());
        }
    }
    (!entries.is_empty()).then(|| entries.join(","))
}

#[cfg(windows)]
fn windows_system_proxy() -> Option<(String, Option<String>)> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let settings = hkcu
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
        .ok()?;
    let enabled: u32 = settings.get_value("ProxyEnable").ok()?;
    if enabled != 1 {
        return None;
    }
    let server: String = settings.get_value("ProxyServer").ok()?;
    let url = parse_windows_proxy_server(&server)?;
    let no_proxy = settings
        .get_value::<String, _>("ProxyOverride")
        .ok()
        .and_then(|raw| format_windows_proxy_override(&raw));
    Some((url, no_proxy))
}

fn append_git_config_env(command: &mut std::process::Command, entries: &[(&str, &str)]) {
    let base = std::env::var("GIT_CONFIG_COUNT")
        .ok()
        .and_then(|raw| raw.parse::<usize>().ok())
        .unwrap_or(0);
    command.env("GIT_CONFIG_COUNT", (base + entries.len()).to_string());
    for (offset, (key, value)) in entries.iter().enumerate() {
        let idx = base + offset;
        command.env(format!("GIT_CONFIG_KEY_{idx}"), key);
        command.env(format!("GIT_CONFIG_VALUE_{idx}"), value);
    }
}

pub fn apply_git_proxy(command: &mut std::process::Command, config: &UpdateNetworkConfig) {
    match config.mode {
        UpdateProxyMode::System => {
            #[cfg(windows)]
            {
                let has_env = PROXY_ENV_KEYS
                    .iter()
                    .any(|key| std::env::var_os(key).is_some_and(|v| !v.is_empty()));
                if !has_env {
                    if let Some((url, no_proxy)) = windows_system_proxy() {
                        command.env("HTTP_PROXY", &url);
                        command.env("http_proxy", &url);
                        command.env("HTTPS_PROXY", &url);
                        command.env("https_proxy", &url);
                        if let Some(bypass) = no_proxy {
                            let has_no_proxy = ["NO_PROXY", "no_proxy"]
                                .iter()
                                .any(|key| std::env::var_os(key).is_some_and(|v| !v.is_empty()));
                            if !has_no_proxy {
                                command.env("NO_PROXY", &bypass);
                                command.env("no_proxy", &bypass);
                            }
                        }
                    }
                }
            }
            #[cfg(not(windows))]
            let _ = command;
        }
        UpdateProxyMode::Direct => {
            for key in PROXY_ENV_KEYS {
                command.env_remove(key);
            }
            append_git_config_env(command, &[("http.proxy", ""), ("https.proxy", "")]);
        }
        UpdateProxyMode::Custom => {
            for key in PROXY_ENV_KEYS {
                command.env(key, config.url.as_str());
            }
            append_git_config_env(
                command,
                &[
                    ("http.proxy", config.url.as_str()),
                    ("https.proxy", config.url.as_str()),
                ],
            );
        }
    }
}

pub fn build_git_http_client(
    config: Option<&UpdateNetworkConfig>,
) -> Result<reqwest::blocking::Client, String> {
    let builder = reqwest::blocking::Client::builder()
        .user_agent("git/2.45")
        .redirect(reqwest::redirect::Policy::none())
        .timeout(GIT_HTTP_TIMEOUT);
    let builder = match config {
        Some(cfg) => apply_proxy_blocking(builder, cfg)?,
        None => builder,
    };
    builder
        .build()
        .map_err(|_| "无法初始化技能检查网络客户端".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_common_proxy_urls() {
        assert_eq!(
            normalize_proxy_url("127.0.0.1:7897").unwrap(),
            "http://127.0.0.1:7897"
        );
        assert_eq!(
            normalize_proxy_url(" http://127.0.0.1:7897/ ").unwrap(),
            "http://127.0.0.1:7897"
        );
        assert_eq!(
            normalize_proxy_url("https://proxy.example.com:8443").unwrap(),
            "https://proxy.example.com:8443"
        );
        assert_eq!(
            normalize_proxy_url("[::1]:7897").unwrap(),
            "http://[::1]:7897"
        );
    }

    #[test]
    fn rejects_invalid_or_credentialed_proxy_urls() {
        for invalid in [
            "",
            "   ",
            "socks5://127.0.0.1:1080",
            "http://user:pass@127.0.0.1:7897",
            "http://127.0.0.1:7897/path",
            "http://127.0.0.1:7897?x=1",
            "http://127.0.0.1:7897#frag",
            "http://",
            "not a url",
        ] {
            assert!(
                normalize_proxy_url(invalid).is_err(),
                "expected invalid proxy URL: {invalid}"
            );
        }
    }

    #[test]
    fn clears_url_for_system_and_direct_modes() {
        let system = normalize_config(UpdateNetworkConfig {
            mode: UpdateProxyMode::System,
            url: "http://127.0.0.1:7897".into(),
        })
        .unwrap();
        assert_eq!(system.url, "");
        let direct = normalize_config(UpdateNetworkConfig {
            mode: UpdateProxyMode::Direct,
            url: "http://127.0.0.1:7897".into(),
        })
        .unwrap();
        assert_eq!(direct.url, "");
    }

    #[test]
    fn deserializes_proxy_modes_from_settings_file() {
        let parsed: UpdateNetworkConfig =
            serde_json::from_str(r#"{"mode":"custom","url":"127.0.0.1:7897"}"#).unwrap();
        assert_eq!(parsed.mode, UpdateProxyMode::Custom);
        assert_eq!(parsed.url, "127.0.0.1:7897");
        let fallback: UpdateNetworkConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(fallback.mode, UpdateProxyMode::System);
    }

    #[cfg(windows)]
    #[test]
    fn parses_windows_system_proxy_formats() {
        assert_eq!(
            parse_windows_proxy_server("127.0.0.1:7897").as_deref(),
            Some("http://127.0.0.1:7897")
        );
        assert_eq!(
            parse_windows_proxy_server("http=127.0.0.1:7890;https=127.0.0.1:7897").as_deref(),
            Some("http://127.0.0.1:7897")
        );
        assert_eq!(parse_windows_proxy_server("socks=127.0.0.1:1080"), None);
        assert_eq!(
            format_windows_proxy_override("localhost;127.*;<local>").as_deref(),
            Some("localhost,127.*,127.0.0.1,::1")
        );
    }
}
