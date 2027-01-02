use std::fs;
use std::path::Path;

use tokenscope_config::update_network::{self, UpdateNetworkConfig, UpdateProxyMode};
use tokenscope_local_store::LocalStore;
use tokenscope_sync_client::pairing::{DeviceSummary, PairRequest};
use tokenscope_sync_client::webdav::{
    sync_webdav_cycle, KeyringWebDavStore, WebDavClient, WebDavCredentialKey, WebDavCredentials,
    WebDavDeviceInfo, WebDavSecretStore, WebDavUrl,
};
use tokenscope_sync_client::{
    CredentialKey, HubClient, HubUrl, KeyringCredentialStore, SecretStore,
};
use zeroize::Zeroizing;

use crate::paths::{
    self, clear_sync_hub_url, clear_webdav_config_file, persist_sync_hub_url,
    persist_webdav_config_file, read_sync_hub_url, webdav_config_path, WebDavConfigFile,
};

fn platform_os_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "other"
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct SyncOverview {
    pub webdav_enabled: bool,
    pub webdav_has_password: bool,
    pub webdav_url: String,
    pub webdav_username: String,
    pub hub_url: String,
    pub hub_paired: bool,
    pub local_device_name: String,
    pub local_device_id: String,
    pub stats_text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReleaseCheck {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_url: String,
    pub summary_text: String,
}

fn read_webdav_optional(app: &Path) -> Result<Option<WebDavConfigFile>, String> {
    let path = webdav_config_path(app)?;
    if !path.is_file() {
        return Ok(None);
    }
    let content =
        fs::read_to_string(&path).map_err(|e| format!("读取 WebDAV 配置文件失败：{e}"))?;
    let cfg: WebDavConfigFile =
        serde_json::from_str(&content).map_err(|e| format!("解析 WebDAV 配置失败：{e}"))?;
    Ok(Some(cfg))
}

fn read_local_identity(db: &Path) -> Result<(String, String, String), String> {
    let store = LocalStore::open_readonly(db).map_err(|e| format!("打开本机数据库失败：{e}"))?;
    let identity = store
        .identity()
        .map_err(|e| format!("读取本机身份失败：{e}"))?
        .ok_or_else(|| "本机设备身份尚未初始化，请先启动采集器".to_owned())?;
    let tz = if identity.time_zone.is_empty() {
        iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".to_owned())
    } else {
        identity.time_zone
    };
    Ok((identity.device_id, identity.display_name, tz))
}

fn require_saved_webdav_client(app: &Path) -> Result<(WebDavConfigFile, WebDavClient), String> {
    let cfg = read_webdav_optional(app)?.ok_or_else(|| "尚未配置 WebDAV 同步".to_owned())?;
    let parsed_url = WebDavUrl::parse(&cfg.url).map_err(|e| e.to_string())?;
    let key = WebDavCredentialKey::for_endpoint(&cfg.url, &cfg.username);
    let password = KeyringWebDavStore
        .load(&key)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "未在系统凭据库找到已保存的 WebDAV 密码".to_owned())?;
    let client = WebDavClient::new(
        parsed_url,
        WebDavCredentials {
            username: cfg.username.clone(),
            password,
        },
    )
    .map_err(|e| e.to_string())?;
    Ok((cfg, client))
}

pub(crate) fn load_overview(db: &Path) -> Result<SyncOverview, String> {
    let app = paths::config_dir()?;
    let webdav = read_webdav_optional(&app).ok().flatten();
    let hub_url = read_sync_hub_url(&app).ok().flatten().unwrap_or_default();
    let (local_device_id, local_device_name) = read_local_identity(db)
        .map(|(id, name, _)| (id, name))
        .unwrap_or_default();
    let stats_text = LocalStore::open_readonly(db)
        .ok()
        .and_then(|s| s.webdav_local_sync_stats().ok())
        .map(|st| {
            format!(
                "本机记录 {} 条 · 待上传 {} 条 · 远端游标 {} 个",
                st.local_records, st.outbox_pending, st.remote_cursors
            )
        })
        .unwrap_or_default();
    let webdav_has_password = webdav.as_ref().is_some_and(|w| {
        let key = WebDavCredentialKey::for_endpoint(&w.url, &w.username);
        KeyringWebDavStore.load(&key).ok().flatten().is_some()
    });
    let hub_paired = if !hub_url.is_empty() && !local_device_id.is_empty() {
        HubUrl::parse(&hub_url)
            .ok()
            .and_then(|hub| CredentialKey::for_device(&hub, &local_device_id).ok())
            .and_then(|key| KeyringCredentialStore.load(&key).ok().flatten())
            .is_some()
    } else {
        false
    };
    Ok(SyncOverview {
        webdav_enabled: webdav.as_ref().is_some_and(|w| w.enabled),
        webdav_has_password,
        webdav_url: webdav.as_ref().map(|w| w.url.clone()).unwrap_or_default(),
        webdav_username: webdav.map(|w| w.username).unwrap_or_default(),
        hub_url,
        hub_paired,
        local_device_name,
        local_device_id,
        stats_text,
    })
}

pub(crate) fn rename_local_device(db: &Path, display_name: &str) -> Result<String, String> {
    let trimmed = display_name.trim().to_owned();
    if trimmed.is_empty() || trimmed.chars().count() > 128 || trimmed.chars().any(char::is_control)
    {
        return Err("设备名称须为 1–128 个有效字符".into());
    }
    let mut store = LocalStore::open(db).map_err(|e| format!("打开本机数据库失败：{e}"))?;
    let mut identity = store
        .identity()
        .map_err(|e| format!("读取本机身份失败：{e}"))?
        .ok_or_else(|| "本机设备身份尚未初始化，请先启动采集器".to_owned())?;
    identity.display_name = trimmed.clone();
    store
        .init_identity(&identity)
        .map_err(|e| format!("更新本机名称失败：{e}"))?;
    Ok(trimmed)
}

pub(crate) fn test_webdav(url: &str, username: &str, password: String) -> Result<String, String> {
    let parsed_url = WebDavUrl::parse(url).map_err(|e| e.to_string())?;
    let client = WebDavClient::new(
        parsed_url,
        WebDavCredentials {
            username: username.trim().to_owned(),
            password: Zeroizing::new(password),
        },
    )
    .map_err(|e| e.to_string())?;
    client.test_connection().map_err(|e| e.to_string())?;
    Ok("WebDAV 连接测试通过".into())
}

pub(crate) fn save_webdav(url: &str, username: &str, password: String) -> Result<String, String> {
    let app = paths::config_dir()?;
    let parsed_url = WebDavUrl::parse(url).map_err(|e| e.to_string())?;
    let username = username.trim().to_owned();
    if username.is_empty() {
        return Err("WebDAV 用户名不能为空".into());
    }
    let store = KeyringWebDavStore;
    let new_key = WebDavCredentialKey::for_endpoint(parsed_url.as_str(), &username);
    let effective_password = if password.is_empty() {
        store
            .load(&new_key)
            .map_err(|e| format!("读取已保存密码失败：{e}"))?
            .ok_or_else(|| "请输入 WebDAV 密码".to_owned())?
    } else {
        Zeroizing::new(password)
    };
    let client = WebDavClient::new(
        parsed_url.clone(),
        WebDavCredentials {
            username: username.clone(),
            password: effective_password.clone(),
        },
    )
    .map_err(|e| e.to_string())?;
    client
        .test_connection()
        .map_err(|e| format!("WebDAV 连接测试未通过：{e}"))?;

    let old_config = read_webdav_optional(&app).ok().flatten();
    store
        .preflight()
        .map_err(|e| format!("系统凭据库预检失败：{e}"))?;
    store
        .save(&new_key, &effective_password)
        .map_err(|e| format!("保存 WebDAV 密码到系统凭据库失败：{e}"))?;
    let json = serde_json::to_string_pretty(&WebDavConfigFile {
        enabled: true,
        url: parsed_url.as_str().to_owned(),
        username: username.clone(),
    })
    .map_err(|e| e.to_string())?;
    if let Err(error) = persist_webdav_config_file(&app, &json) {
        let _ = store.delete(&new_key);
        return Err(error);
    }
    if let Some(old) = old_config {
        let old_key = WebDavCredentialKey::for_endpoint(&old.url, &old.username);
        if old_key.account() != new_key.account() {
            let _ = store.delete(&old_key);
        }
    }
    Ok("WebDAV 已配置（密码已安全存入系统凭据库）".into())
}

pub(crate) fn disconnect_webdav() -> Result<String, String> {
    let app = paths::config_dir()?;
    if let Some(old) = read_webdav_optional(&app).ok().flatten() {
        let key = WebDavCredentialKey::for_endpoint(&old.url, &old.username);
        let _ = KeyringWebDavStore.delete(&key);
    }
    clear_webdav_config_file(&app)?;
    Ok("已断开 WebDAV 并移除本机凭据".into())
}

pub(crate) fn list_webdav_devices() -> Result<Vec<DeviceSummary>, String> {
    let app = paths::config_dir()?;
    let (_, client) = require_saved_webdav_client(&app)?;
    let files = client.list_device_files().map_err(|e| e.to_string())?;
    let mut devices = Vec::new();
    for file in files {
        if let Ok(Some(info)) = client.get_json::<WebDavDeviceInfo>(&format!("devices/{file}")) {
            devices.push(DeviceSummary {
                device_id: info.device_id,
                display_name: info.display_name,
                os_name: info.os_name,
                app_version: info.app_version,
                time_zone: info.time_zone,
                created_at_ms: info.created_at_ms,
                last_seen_ms: Some(info.last_seen_ms),
                revoked_at_ms: None,
            });
        }
    }
    Ok(devices)
}

pub(crate) fn sync_webdav(db: &Path, reset_cursors: bool) -> Result<String, String> {
    let app = paths::config_dir()?;
    let (_, client) = require_saved_webdav_client(&app)?;
    let mut store = LocalStore::open(db).map_err(|e| format!("打开本机数据库失败：{e}"))?;
    if reset_cursors {
        let now_ms = chrono::Utc::now().timestamp_millis();
        store
            .prepare_webdav_resync(true, true, now_ms)
            .map_err(|e| format!("重置 WebDAV 游标失败：{e}"))?;
    }
    let (device_id, display_name, time_zone) = read_local_identity(db)?;
    let now = chrono::Utc::now().timestamp_millis();
    let dev_info = WebDavDeviceInfo {
        device_id,
        display_name,
        os_name: platform_os_name().to_owned(),
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        time_zone,
        created_at_ms: now,
        last_seen_ms: now,
    };
    let (report, _) = sync_webdav_cycle(&client, &mut store, &dev_info)
        .map_err(|e| format!("WebDAV 同步失败：{e}"))?;
    Ok(format!(
        "WebDAV 同步完成：上传 {} 条，拉取 {} 条",
        report.uploaded_records, report.pulled_records
    ))
}

pub(crate) fn migrate_webdav(
    db: &Path,
    new_url: &str,
    new_username: &str,
    new_password: String,
    mode: i32,
    reset_cursor: bool,
) -> Result<String, String> {
    let app = paths::config_dir()?;
    let parsed_new = WebDavUrl::parse(new_url).map_err(|e| e.to_string())?;
    let user = new_username.trim().to_owned();
    if user.is_empty() {
        return Err("新 WebDAV 用户名不能为空".into());
    }
    let new_client = WebDavClient::new(
        parsed_new.clone(),
        WebDavCredentials {
            username: user.clone(),
            password: Zeroizing::new(new_password.clone()),
        },
    )
    .map_err(|e| e.to_string())?;
    new_client
        .test_connection()
        .map_err(|e| format!("新 WebDAV 连接测试未通过：{e}"))?;
    let detail = match mode {
        1 => "已切换至新服务器并准备重传本机全部记录".to_owned(),
        2 => "已切换至新 WebDAV 服务器".to_owned(),
        _ => {
            let (_, old_client) = require_saved_webdav_client(&app)?;
            let report = tokenscope_sync_client::webdav::migrate_webdav_server_data(
                &old_client,
                &new_client,
            )
            .map_err(|e| format!("迁移数据失败：{e}"))?;
            format!(
                "已迁移 {} 台设备（{} 条记录）",
                report.copied_devices, report.copied_records
            )
        }
    };
    save_webdav(parsed_new.as_str(), &user, new_password)?;
    let sync_msg = sync_webdav(db, reset_cursor || mode == 1)?;
    Ok(format!("{detail}；{sync_msg}"))
}

pub(crate) fn pair_hub(
    db: &Path,
    hub_url: &str,
    pairing_code: String,
    display_name: &str,
) -> Result<String, String> {
    let app = paths::config_dir()?;
    let mut pairing_code = Zeroizing::new(pairing_code);
    let hub = HubUrl::parse(hub_url).map_err(|e| e.to_string())?;
    let (device_id, _, time_zone) = read_local_identity(db)?;
    let store = KeyringCredentialStore;
    store.preflight().map_err(|e| e.to_string())?;
    let key = CredentialKey::for_device(&hub, &device_id).map_err(|e| e.to_string())?;
    let request = PairRequest {
        pairing_code: std::mem::take(&mut *pairing_code),
        device_id,
        display_name: display_name.trim().to_owned(),
        os_name: platform_os_name().to_owned(),
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        time_zone,
    };
    request
        .validate()
        .map_err(|field| format!("配对信息无效：{field}"))?;
    let client = HubClient::new(hub.clone()).map_err(|e| e.to_string())?;
    // One-use pairing code: never automatically retry after transport failure.
    let response = client.pair(&request).map_err(|e| e.to_string())?;
    if let Err(error) = store.save(&key, &response.device_token) {
        return Err(format!(
            "Hub 已注册设备，但操作系统安全凭证库保存失败（{error}）。请在 Hub 管理端撤销该设备，再生成新配对码重新配对。"
        ));
    }
    if let Err(error) = persist_sync_hub_url(&app, hub.origin()) {
        let _ = store.delete(&key);
        return Err(format!(
            "设备已在 Hub 注册，但本机同步配置保存失败（{error}）。请在 Hub 管理端撤销该设备后重新配对。"
        ));
    }
    Ok(format!("已配对 Hub：{}", hub.origin()))
}

pub(crate) fn list_hub_devices(db: &Path, hub_url: &str) -> Result<Vec<DeviceSummary>, String> {
    let hub = HubUrl::parse(hub_url).map_err(|e| e.to_string())?;
    let (device_id, _, _) = read_local_identity(db)?;
    let key = CredentialKey::for_device(&hub, &device_id).map_err(|e| e.to_string())?;
    let token = KeyringCredentialStore
        .load(&key)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "本机尚未与该 Hub 配对".to_owned())?;
    let response = HubClient::new(hub)
        .and_then(|c| c.list_devices(&token))
        .map_err(|e| e.to_string())?;
    Ok(response.devices)
}

pub(crate) fn rename_hub_device(
    db: &Path,
    hub_url: &str,
    display_name: &str,
) -> Result<String, String> {
    let hub = HubUrl::parse(hub_url).map_err(|e| e.to_string())?;
    let (device_id, _, _) = read_local_identity(db)?;
    let key = CredentialKey::for_device(&hub, &device_id).map_err(|e| e.to_string())?;
    let token = KeyringCredentialStore
        .load(&key)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "本机尚未与该 Hub 配对".to_owned())?;
    let response = HubClient::new(hub)
        .and_then(|c| c.rename_self(&token, display_name))
        .map_err(|e| e.to_string())?;
    Ok(response.display_name)
}

pub(crate) fn rotate_hub_token(db: &Path, hub_url: &str) -> Result<String, String> {
    let hub = HubUrl::parse(hub_url).map_err(|e| e.to_string())?;
    let (device_id, _, _) = read_local_identity(db)?;
    let key = CredentialKey::for_device(&hub, &device_id).map_err(|e| e.to_string())?;
    let store = KeyringCredentialStore;
    let old_token = store
        .load(&key)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "本机尚未与该 Hub 配对".to_owned())?;
    let rotated = HubClient::new(hub)
        .and_then(|c| c.rotate_self_token(&old_token, &device_id))
        .map_err(|e| e.to_string())?;
    store.save(&key, &rotated.device_token).map_err(|error| {
        format!("Hub 已轮换凭证，但新凭证无法写入系统安全存储（{error}）。旧凭证已失效，请在 Hub 管理端撤销设备并重新配对。")
    })?;
    Ok("已轮换 Hub 设备凭证".into())
}

pub(crate) fn disconnect_hub(db: &Path, hub_url: &str) -> Result<String, String> {
    let app = paths::config_dir()?;
    if let (Ok(hub), Ok((device_id, _, _))) = (HubUrl::parse(hub_url), read_local_identity(db)) {
        if let Ok(key) = CredentialKey::for_device(&hub, &device_id) {
            let _ = KeyringCredentialStore.delete(&key);
        }
    }
    clear_sync_hub_url(&app)?;
    Ok("已移除本机 Hub 凭证（远端设备未撤销）".into())
}

pub(crate) fn load_proxy_config() -> UpdateNetworkConfig {
    tokenscope_config::load_default_update_network_config()
}

pub(crate) fn save_proxy_config(mode: i32, url: &str) -> Result<UpdateNetworkConfig, String> {
    let dir = tokenscope_config::default_desktop_local_data_dir()
        .ok_or_else(|| "无法确定本机配置目录".to_owned())?;
    let proxy_mode = match mode {
        1 => UpdateProxyMode::Direct,
        2 => UpdateProxyMode::Custom,
        _ => UpdateProxyMode::System,
    };
    update_network::save_config_to_dir(
        &dir,
        UpdateNetworkConfig {
            mode: proxy_mode,
            url: url.trim().to_owned(),
        },
    )
}

pub(crate) fn test_proxy_connection(mode: i32, url: &str) -> Result<String, String> {
    let proxy_mode = match mode {
        1 => UpdateProxyMode::Direct,
        2 => UpdateProxyMode::Custom,
        _ => UpdateProxyMode::System,
    };
    let cfg = UpdateNetworkConfig {
        mode: proxy_mode,
        url: url.trim().to_owned(),
    };
    let started = std::time::Instant::now();
    let builder = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .user_agent("TokenScope-Native/0.1");
    let client = update_network::apply_proxy_blocking(builder, &cfg)?
        .build()
        .map_err(|e| format!("无法创建网络客户端：{e}"))?;
    let resp = client
        .get("https://api.github.com/zen")
        .send()
        .map_err(|e| format!("连接测试失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("连接测试返回 HTTP {}", resp.status()));
    }
    Ok(format!("连接正常（{} ms）", started.elapsed().as_millis()))
}

pub(crate) fn parse_semver(raw: &str) -> Option<(u64, u64, u64, bool)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let (core, pre) = match trimmed.split_once('-') {
        Some((c, p)) => (c, !p.is_empty()),
        None => (trimmed, false),
    };
    let core = core.split('+').next().unwrap_or(core);
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch, pre))
}

pub(crate) fn is_newer_version(latest: &str, current: &str) -> bool {
    let (Some(l), Some(c)) = (parse_semver(latest), parse_semver(current)) else {
        return false;
    };
    (l.0, l.1, l.2, !l.3) > (c.0, c.1, c.2, !c.3)
}

pub(crate) fn check_latest_release() -> Result<ReleaseCheck, String> {
    let current = env!("CARGO_PKG_VERSION").to_owned();
    let cfg = load_proxy_config();
    let builder = reqwest::blocking::Client::builder()
        .timeout(update_network::GIT_HTTP_TIMEOUT)
        .user_agent("TokenScope-Native/0.1");
    let client = update_network::apply_proxy_blocking(builder, &cfg)?
        .build()
        .map_err(|e| format!("无法创建网络客户端：{e}"))?;

    // Prefer direct latest.json manifest to avoid GitHub API 60/h rate limit.
    let manifest_url =
        "https://github.com/JinSheng-oam/TokenScope/releases/latest/download/latest.json";
    if let Ok(resp) = client.get(manifest_url).send() {
        if resp.status().is_success() {
            if let Ok(body) = resp.json::<serde_json::Value>() {
                if let Some(version) = body.get("version").and_then(serde_json::Value::as_str) {
                    let latest = version.trim_start_matches(['v', 'V']).to_owned();
                    let has_update = is_newer_version(&latest, &current);
                    let release_url = format!(
                        "https://github.com/JinSheng-oam/TokenScope/releases/tag/v{latest}"
                    );
                    let summary_text = if has_update {
                        format!("发现新版本 v{latest}（当前 v{current}）")
                    } else {
                        format!("已是最新版本 v{current}（远程 v{latest}）")
                    };
                    return Ok(ReleaseCheck {
                        current_version: current,
                        latest_version: latest,
                        has_update,
                        release_url,
                        summary_text,
                    });
                }
            }
        }
    }

    let resp = client
        .get("https://api.github.com/repos/JinSheng-oam/TokenScope/releases/latest")
        .send()
        .map_err(|e| format!("检查更新失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub API 返回状态 {}", resp.status()));
    }
    let body: serde_json::Value = resp.json().map_err(|_| "解析更新响应失败".to_owned())?;
    let tag = body
        .get("tag_name")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "更新响应缺少 tag_name".to_owned())?;
    let latest = tag.trim_start_matches(['v', 'V']).to_owned();
    let release_url = body
        .get("html_url")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("https://github.com/JinSheng-oam/TokenScope/releases/latest")
        .to_owned();
    let has_update = is_newer_version(&latest, &current);
    let summary_text = if has_update {
        format!("发现新版本 v{latest}（当前 v{current}）")
    } else {
        format!("已是最新版本 v{current}（远程 v{latest}）")
    };
    Ok(ReleaseCheck {
        current_version: current,
        latest_version: latest,
        has_update,
        release_url,
        summary_text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_v_prefix_and_prerelease() {
        assert!(is_newer_version("v0.9.0", "0.1.0"));
        assert!(is_newer_version("1.0.0", "1.0.0-beta.1"));
        assert!(!is_newer_version("0.9.0-rc.1", "0.9.0"));
        assert!(!is_newer_version("0.9.0", "v0.9.0"));
        assert!(!is_newer_version("invalid", "0.9.0"));
    }
}
