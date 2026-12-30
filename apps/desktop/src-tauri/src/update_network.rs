use std::{path::PathBuf, time::Duration};
use tauri::{AppHandle, Manager};

pub(crate) use tokenscope_config::update_network::{
    apply_proxy, load_config_from_dir, normalize_config, save_config_to_dir, UpdateNetworkConfig,
};

const CHECK_TIMEOUT: Duration = Duration::from_secs(8);

fn config_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map_err(|e| format!("无法获取应用本地数据目录：{e}"))
}

pub(crate) fn load_config(app: &AppHandle) -> UpdateNetworkConfig {
    let Ok(dir) = config_dir(app) else {
        return UpdateNetworkConfig::default();
    };
    load_config_from_dir(&dir)
}

pub(crate) fn build_update_check_client(
    config: &UpdateNetworkConfig,
) -> Result<reqwest::Client, String> {
    let builder = reqwest::Client::builder()
        .user_agent("TokenScope")
        .default_headers(reqwest::header::HeaderMap::from_iter([(
            reqwest::header::ACCEPT,
            reqwest::header::HeaderValue::from_static("application/vnd.github+json"),
        )]))
        .redirect(reqwest::redirect::Policy::none())
        .timeout(CHECK_TIMEOUT);
    apply_proxy(builder, config)?
        .build()
        .map_err(|_| "无法初始化更新检查".to_string())
}

pub(crate) fn apply_updater_proxy(
    builder: tauri_plugin_updater::UpdaterBuilder,
    config: &UpdateNetworkConfig,
) -> Result<tauri_plugin_updater::UpdaterBuilder, String> {
    match config.mode {
        tokenscope_config::update_network::UpdateProxyMode::System => Ok(builder),
        tokenscope_config::update_network::UpdateProxyMode::Direct => Ok(builder.no_proxy()),
        tokenscope_config::update_network::UpdateProxyMode::Custom => {
            let url = reqwest::Url::parse(&config.url).map_err(|_| "自定义代理地址无效")?;
            Ok(builder.proxy(url))
        }
    }
}

#[tauri::command]
pub(crate) fn get_update_network_config(app: AppHandle) -> UpdateNetworkConfig {
    load_config(&app)
}

#[tauri::command]
pub(crate) async fn save_update_network_config(
    app: AppHandle,
    config: UpdateNetworkConfig,
) -> Result<UpdateNetworkConfig, String> {
    let dir = config_dir(&app)?;
    let normalized = normalize_config(config)?;
    tauri::async_runtime::spawn_blocking(move || save_config_to_dir(&dir, normalized))
        .await
        .map_err(|e| format!("保存更新网络设置任务失败：{e}"))?
}

#[tauri::command]
pub(crate) async fn test_update_network_config(config: UpdateNetworkConfig) -> Result<(), String> {
    let normalized = normalize_config(config)?;
    let client = build_update_check_client(&normalized)?;
    let response = client
        .get(crate::project_updates::API_REPOSITORY)
        .send()
        .await
        .map_err(|_| "无法连接 GitHub，请检查更新代理设置和网络".to_string())?;
    let status = response.status();
    if status.is_success() {
        Ok(())
    } else {
        Err(format!("GitHub 返回 HTTP {}", status.as_u16()))
    }
}
