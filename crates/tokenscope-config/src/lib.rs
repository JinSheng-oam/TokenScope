//! Shared local configuration core for TokenScope desktop and `tokenscope-cli`.
//! Manages Agent skills, skill sources/updates, MCP configurations, presets,
//! and update proxy settings without Tauri or WebView dependencies.

pub mod agent_customizations;
pub mod skill_sources;
pub mod summary_cache;
pub mod update_network;

use std::{env, path::PathBuf};

pub const DESKTOP_APP_IDENTIFIER: &str = "dev.tokenscope.desktop";

fn mutation_lock(scope: &str) -> Result<std::fs::File, String> {
    let dir = tokenscope_home()?.join("locks");
    std::fs::create_dir_all(&dir).map_err(|err| format!("创建操作锁目录失败：{err}"))?;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join(format!("{scope}.lock")))
        .map_err(|err| format!("打开操作锁失败：{err}"))?;
    file.lock()
        .map_err(|err| format!("获取操作锁失败：{err}"))?;
    Ok(file)
}

pub fn tokenscope_home() -> Result<PathBuf, String> {
    let h = agent_customizations::home()?;
    Ok(agent_customizations::configured(
        "TOKENSCOPE_HOME",
        h.join(".tokenscope"),
    ))
}

pub fn cli_bin_dir() -> Result<PathBuf, String> {
    Ok(tokenscope_home()?.join("bin"))
}

pub fn default_desktop_local_data_dir() -> Option<PathBuf> {
    if let Some(override_dir) = env::var_os("TOKENSCOPE_LOCAL_DATA_DIR").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(override_dir));
    }
    #[cfg(windows)]
    {
        env::var_os("LOCALAPPDATA")
            .filter(|v| !v.is_empty())
            .map(|dir| PathBuf::from(dir).join(DESKTOP_APP_IDENTIFIER))
    }
    #[cfg(target_os = "macos")]
    {
        env::var_os("HOME").filter(|v| !v.is_empty()).map(|dir| {
            PathBuf::from(dir)
                .join("Library")
                .join("Application Support")
                .join(DESKTOP_APP_IDENTIFIER)
        })
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(xdg) = env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
            return Some(PathBuf::from(xdg).join(DESKTOP_APP_IDENTIFIER));
        }
        env::var_os("HOME").filter(|v| !v.is_empty()).map(|dir| {
            PathBuf::from(dir)
                .join(".local")
                .join("share")
                .join(DESKTOP_APP_IDENTIFIER)
        })
    }
}

pub fn default_summary_cache_dir() -> Option<PathBuf> {
    default_desktop_local_data_dir().map(|dir| dir.join(summary_cache::SUMMARY_CACHE_DIR))
}

pub fn default_presets_path() -> Option<PathBuf> {
    default_desktop_local_data_dir()
        .map(|dir| dir.join(agent_customizations::library::manifest::PRESETS_FILE))
}

pub fn load_default_update_network_config() -> update_network::UpdateNetworkConfig {
    default_desktop_local_data_dir()
        .map(|dir| update_network::load_config_from_dir(&dir))
        .unwrap_or_default()
}
