use crate::{
    dashboard::query_agent_fresh,
    paths::{
        clear_webdav_config_file, database_path, persist_webdav_config_file, webdav_config_path,
    },
};
use serde::{Deserialize, Serialize};
use std::fs;
use tauri::AppHandle;
use tokenscope_local_store::WebDavLocalSyncStats;
use tokenscope_sync_client::{
    pairing::{DeviceListResponse, DeviceSummary},
    webdav::{
        migrate_webdav_server_data, sync_webdav_cycle, sync_webdav_cycle_drain, KeyringWebDavStore,
        WebDavClient, WebDavCredentialKey, WebDavCredentials, WebDavDeviceInfo, WebDavSecretStore,
        WebDavServerMigrationReport, WebDavSyncReport, WebDavUrl,
    },
};
use zeroize::Zeroizing;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct WebDavConfigFile {
    pub enabled: bool,
    pub url: String,
    pub username: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct WebDavPublicConfig {
    pub enabled: bool,
    pub url: String,
    pub username: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct WebDavMigrationResult {
    pub url: String,
    pub username: String,
    pub migration: WebDavServerMigrationReport,
    pub sync_report: WebDavSyncReport,
    pub requeued_records: usize,
    pub reset_cursors: usize,
}

fn read_saved_config_optional(app: &AppHandle) -> Result<Option<WebDavConfigFile>, String> {
    let path = webdav_config_path(app)?;
    if !path.is_file() {
        return Ok(None);
    }
    let content =
        fs::read_to_string(&path).map_err(|e| format!("读取 WebDAV 配置文件失败：{e}"))?;
    let config: WebDavConfigFile =
        serde_json::from_str(&content).map_err(|e| format!("解析 WebDAV 配置文件失败：{e}"))?;
    Ok(Some(config))
}

fn require_saved_client(app: &AppHandle) -> Result<(WebDavConfigFile, WebDavClient), String> {
    let config =
        read_saved_config_optional(app)?.ok_or_else(|| "尚未配置 WebDAV 同步".to_string())?;
    let parsed_url = WebDavUrl::parse(&config.url).map_err(|e| e.to_string())?;
    let key = WebDavCredentialKey::for_endpoint(&config.url, &config.username);
    let password = KeyringWebDavStore
        .load(&key)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "未找到已保存的 WebDAV 密码".to_string())?;
    let client = WebDavClient::new(
        parsed_url,
        WebDavCredentials {
            username: config.username.clone(),
            password,
        },
    )
    .map_err(|e| e.to_string())?;
    Ok((config, client))
}

fn persist_config_and_secret(
    app: &AppHandle,
    old_config: Option<&WebDavConfigFile>,
    parsed_url: &WebDavUrl,
    username: &str,
    password: &str,
) -> Result<(), String> {
    let store = KeyringWebDavStore;
    store
        .preflight()
        .map_err(|e| format!("系统凭据库预检失败：{e}"))?;
    let new_key = WebDavCredentialKey::for_endpoint(parsed_url.as_str(), username);
    store
        .save(&new_key, password)
        .map_err(|e| format!("保存 WebDAV 凭据到系统安全库失败：{e}"))?;

    let config = WebDavConfigFile {
        enabled: true,
        url: parsed_url.as_str().to_string(),
        username: username.to_string(),
    };
    let json_str = serde_json::to_string_pretty(&config)
        .map_err(|e| format!("序列化 WebDAV 配置失败：{e}"))?;
    persist_webdav_config_file(app, &json_str)?;

    if let Some(prev) = old_config {
        let old_key = WebDavCredentialKey::for_endpoint(&prev.url, &prev.username);
        if old_key != new_key {
            let _ = store.delete(&old_key);
        }
    }
    Ok(())
}

fn run_sync_cycle(
    app: &AppHandle,
    client: &WebDavClient,
    drain: bool,
) -> Result<WebDavSyncReport, String> {
    let db_file = database_path(app)?;
    let mut store = tokenscope_local_store::LocalStore::open(&db_file)
        .map_err(|e| format!("打开本地数据库失败：{e}"))?;

    let dashboard = query_agent_fresh(app, "today", 0, None, None)?;
    let identity = dashboard
        .snapshot
        .identity
        .ok_or_else(|| "本机设备身份尚未初始化，请先启动采集器".to_string())?;

    let now = chrono::Utc::now().timestamp_millis();
    let dev_info = WebDavDeviceInfo {
        device_id: identity.device_id,
        display_name: identity.display_name,
        os_name: platform_os_name().to_string(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        time_zone: dashboard.snapshot.time_zone,
        created_at_ms: now,
        last_seen_ms: now,
    };

    let (report, _) = if drain {
        sync_webdav_cycle_drain(client, &mut store, &dev_info)
    } else {
        sync_webdav_cycle(client, &mut store, &dev_info)
    }
    .map_err(|e| format!("WebDAV 同步失败：{e}"))?;

    Ok(report)
}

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

#[tauri::command]
pub(crate) async fn test_webdav_connection(
    url: String,
    username: String,
    password: String,
) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let parsed_url = WebDavUrl::parse(&url).map_err(|e| e.to_string())?;
        let credentials = WebDavCredentials {
            username: username.trim().to_string(),
            password: Zeroizing::new(password),
        };
        let client = WebDavClient::new(parsed_url, credentials).map_err(|e| e.to_string())?;
        client.test_connection().map_err(|e| e.to_string())?;
        Ok(true)
    })
    .await
    .map_err(|e| format!("测试连接任务失败：{e}"))?
}

#[tauri::command]
pub(crate) async fn save_webdav_config(
    app: AppHandle,
    url: String,
    username: String,
    password: String,
) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let parsed_url = WebDavUrl::parse(&url).map_err(|e| e.to_string())?;
        let username_trimmed = username.trim().to_string();
        if username_trimmed.is_empty() {
            return Err("WebDAV 用户名不能为空".into());
        }

        // Test connection first
        let credentials = WebDavCredentials {
            username: username_trimmed.clone(),
            password: Zeroizing::new(password.clone()),
        };
        let client =
            WebDavClient::new(parsed_url.clone(), credentials).map_err(|e| e.to_string())?;
        client
            .test_connection()
            .map_err(|e| format!("WebDAV 连接测试未通过：{e}"))?;

        // Save password in system keyring and persist config file
        let old_config = read_saved_config_optional(&app)?;
        persist_config_and_secret(
            &app,
            old_config.as_ref(),
            &parsed_url,
            &username_trimmed,
            &password,
        )?;

        Ok(true)
    })
    .await
    .map_err(|e| format!("保存 WebDAV 设置任务失败：{e}"))?
}

#[tauri::command]
pub(crate) async fn get_webdav_local_sync_stats(
    app: AppHandle,
) -> Result<WebDavLocalSyncStats, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let db_file = database_path(&app)?;
        let store = tokenscope_local_store::LocalStore::open_readonly(&db_file)
            .map_err(|e| format!("打开本地数据库失败：{e}"))?;
        store
            .webdav_local_sync_stats()
            .map_err(|e| format!("读取本地同步统计失败：{e}"))
    })
    .await
    .map_err(|e| format!("读取本地同步统计任务失败：{e}"))?
}

#[tauri::command]
pub(crate) async fn migrate_webdav_server(
    app: AppHandle,
    url: String,
    username: String,
    password: String,
    mode: String,
    reset_cursors: Option<bool>,
) -> Result<WebDavMigrationResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let parsed_url = WebDavUrl::parse(&url).map_err(|e| e.to_string())?;
        let username_trimmed = username.trim().to_string();
        if username_trimmed.is_empty() {
            return Err("WebDAV 用户名不能为空".into());
        }

        let old_config = read_saved_config_optional(&app)?;
        let same_endpoint = old_config.as_ref().is_some_and(|prev| {
            prev.enabled
                && prev.url == parsed_url.as_str()
                && prev.username == username_trimmed
        });

        let target_password: Zeroizing<String> = if !password.is_empty() {
            Zeroizing::new(password)
        } else if same_endpoint {
            let key = WebDavCredentialKey::for_endpoint(parsed_url.as_str(), &username_trimmed);
            KeyringWebDavStore
                .load(&key)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "未找到已保存的 WebDAV 密码，请重新输入密码".to_string())?
        } else {
            return Err("请输入目标 WebDAV 服务器的密码".into());
        };

        let new_client = WebDavClient::new(
            parsed_url.clone(),
            WebDavCredentials {
                username: username_trimmed.clone(),
                password: target_password.clone(),
            },
        )
        .map_err(|e| e.to_string())?;
        new_client
            .test_connection()
            .map_err(|e| format!("目标 WebDAV 连接测试未通过：{e}"))?;

        let mut migration_report = WebDavServerMigrationReport::default();
        let mut requeued_records = 0usize;
        let mut reset_cursor_count = 0usize;
        let drain_push = mode == "republish_local";

        match mode.as_str() {
            "copy_from_old" => {
                let (prev_cfg, old_client) = require_saved_client(&app)
                    .map_err(|e| format!("无法读取原 WebDAV 配置进行迁移：{e}"))?;
                if prev_cfg.url == parsed_url.as_str() && prev_cfg.username == username_trimmed {
                    return Err("目标服务器与当前服务器相同，无需跨服务器搬迁".into());
                }
                old_client.test_connection().map_err(|e| {
                    format!(
                        "原 WebDAV 服务器不可达（{e}）；若原服务器已停用，请改用「重新上传本机历史数据到新服务器」"
                    )
                })?;
                migration_report = migrate_webdav_server_data(&old_client, &new_client)
                    .map_err(|e| format!("迁移原 WebDAV 云端数据失败：{e}"))?;
            }
            "republish_local" => {
                let db_file = database_path(&app)?;
                let mut store = tokenscope_local_store::LocalStore::open(&db_file)
                    .map_err(|e| format!("打开本地数据库失败：{e}"))?;
                let now_ms = chrono::Utc::now().timestamp_millis();
                (requeued_records, reset_cursor_count) = store
                    .prepare_webdav_resync(true, true, now_ms)
                    .map_err(|e| format!("准备本机历史数据重传失败：{e}"))?;
            }
            "switch_only" => {
                if reset_cursors.unwrap_or(false) {
                    let db_file = database_path(&app)?;
                    let mut store = tokenscope_local_store::LocalStore::open(&db_file)
                        .map_err(|e| format!("打开本地数据库失败：{e}"))?;
                    let now_ms = chrono::Utc::now().timestamp_millis();
                    (_, reset_cursor_count) = store
                        .prepare_webdav_resync(false, true, now_ms)
                        .map_err(|e| format!("重置远端拉取游标失败：{e}"))?;
                }
            }
            _ => return Err("不支持的 WebDAV 迁移方式".into()),
        }

        persist_config_and_secret(
            &app,
            old_config.as_ref(),
            &parsed_url,
            &username_trimmed,
            &target_password,
        )?;

        let sync_report = run_sync_cycle(&app, &new_client, drain_push)?;

        Ok(WebDavMigrationResult {
            url: parsed_url.as_str().to_string(),
            username: username_trimmed,
            migration: migration_report,
            sync_report,
            requeued_records,
            reset_cursors: reset_cursor_count,
        })
    })
    .await
    .map_err(|e| format!("迁移 WebDAV 服务器任务失败：{e}"))?
}

#[tauri::command]
pub(crate) async fn reset_webdav_cursors_and_sync(
    app: AppHandle,
) -> Result<WebDavSyncReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (_, client) = require_saved_client(&app)?;
        let db_file = database_path(&app)?;
        let mut store = tokenscope_local_store::LocalStore::open(&db_file)
            .map_err(|e| format!("打开本地数据库失败：{e}"))?;
        let now_ms = chrono::Utc::now().timestamp_millis();
        store
            .prepare_webdav_resync(false, true, now_ms)
            .map_err(|e| format!("重置同步游标失败：{e}"))?;
        drop(store);
        run_sync_cycle(&app, &client, false)
    })
    .await
    .map_err(|e| format!("重置同步进度任务失败：{e}"))?
}

#[tauri::command]
pub(crate) fn get_webdav_config(app: AppHandle) -> Result<Option<WebDavPublicConfig>, String> {
    let path = webdav_config_path(&app)?;
    if !path.is_file() {
        return Ok(None);
    }
    let content =
        fs::read_to_string(&path).map_err(|e| format!("读取 WebDAV 配置文件失败：{e}"))?;
    let config: WebDavConfigFile =
        serde_json::from_str(&content).map_err(|e| format!("解析 WebDAV 配置文件失败：{e}"))?;
    Ok(Some(WebDavPublicConfig {
        enabled: config.enabled,
        url: config.url,
        username: config.username,
    }))
}

#[tauri::command]
pub(crate) async fn disconnect_webdav(app: AppHandle) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = webdav_config_path(&app)?;
        if path.is_file() {
            if let Ok(content) = fs::read_to_string(&path) {
                if let Ok(config) = serde_json::from_str::<WebDavConfigFile>(&content) {
                    let key = WebDavCredentialKey::for_endpoint(&config.url, &config.username);
                    let _ = KeyringWebDavStore.delete(&key);
                }
            }
        }
        clear_webdav_config_file(&app)?;
        Ok(true)
    })
    .await
    .map_err(|e| format!("断开 WebDAV 任务失败：{e}"))?
}

#[tauri::command]
pub(crate) async fn list_webdav_devices(app: AppHandle) -> Result<DeviceListResponse, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (_, client) = require_saved_client(&app)?;
        let filenames = client.list_device_files().map_err(|e| e.to_string())?;

        let mut devices = Vec::new();
        for file in filenames {
            let path = format!("devices/{file}");
            if let Ok(Some(info)) = client.get_json::<WebDavDeviceInfo>(&path) {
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

        Ok(DeviceListResponse {
            protocol_version: 1,
            devices,
        })
    })
    .await
    .map_err(|e| format!("读取 WebDAV 设备列表失败：{e}"))?
}

#[tauri::command]
pub(crate) async fn sync_webdav_now(app: AppHandle) -> Result<WebDavSyncReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (_, client) = require_saved_client(&app)?;
        run_sync_cycle(&app, &client, false)
    })
    .await
    .map_err(|e| format!("立即同步任务失败：{e}"))?
}
