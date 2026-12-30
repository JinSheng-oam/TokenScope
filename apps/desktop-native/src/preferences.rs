use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::trend::{
    normalize_heatmap_config, normalize_tooltip_fields, HeatmapConfig, TooltipField,
};

pub const PREFERENCES_VERSION: u32 = 1;
const DEFAULT_FILE_NAME: &str = "preferences.json";
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub version: u32,
    pub tooltip_fields: Vec<TooltipField>,
    pub heatmap: HeatmapConfig,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            version: PREFERENCES_VERSION,
            tooltip_fields: crate::trend::DEFAULT_TOOLTIP_FIELDS.to_vec(),
            heatmap: HeatmapConfig::default(),
        }
    }
}

impl Preferences {
    pub fn normalized(mut self) -> Self {
        self.version = PREFERENCES_VERSION;
        self.tooltip_fields = normalize_tooltip_fields(self.tooltip_fields);
        self.heatmap = normalize_heatmap_config(self.heatmap);
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadOutcome {
    pub preferences: Preferences,
    pub warning: Option<String>,
    pub preserved_copy: Option<PathBuf>,
}

pub fn default_path() -> Result<PathBuf, String> {
    #[cfg(target_os = "windows")]
    {
        if let Some(root) = std::env::var_os("LOCALAPPDATA") {
            return Ok(PathBuf::from(root)
                .join("TokenScopeNative")
                .join(DEFAULT_FILE_NAME));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(root) = std::env::var_os("HOME") {
            return Ok(PathBuf::from(root)
                .join("Library")
                .join("Application Support")
                .join("TokenScopeNative")
                .join(DEFAULT_FILE_NAME));
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Some(root) = std::env::var_os("XDG_CONFIG_HOME") {
            return Ok(PathBuf::from(root)
                .join("tokenscope-native")
                .join(DEFAULT_FILE_NAME));
        }
        if let Some(root) = std::env::var_os("HOME") {
            return Ok(PathBuf::from(root)
                .join(".config")
                .join("tokenscope-native")
                .join(DEFAULT_FILE_NAME));
        }
    }
    Err("无法确定原生偏好目录".to_owned())
}

pub fn load_from_path(path: &Path) -> LoadOutcome {
    match fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str::<Preferences>(&text) {
            Ok(preferences)
                if preferences.version == 0 || preferences.version == PREFERENCES_VERSION =>
            {
                LoadOutcome {
                    preferences: preferences.normalized(),
                    warning: None,
                    preserved_copy: None,
                }
            }
            Ok(preferences) => {
                let preserved = preserve_corrupt_copy(path);
                LoadOutcome {
                    preferences: Preferences::default(),
                    warning: Some(format!(
                        "偏好文件版本 {} 不受支持，已使用默认值",
                        preferences.version
                    )),
                    preserved_copy: preserved,
                }
            }
            Err(_) => {
                let preserved = preserve_corrupt_copy(path);
                LoadOutcome {
                    preferences: Preferences::default(),
                    warning: Some("偏好文件无法解析，已保留原件并回退默认值".to_owned()),
                    preserved_copy: preserved,
                }
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => LoadOutcome {
            preferences: Preferences::default(),
            warning: None,
            preserved_copy: None,
        },
        Err(error) => LoadOutcome {
            preferences: Preferences::default(),
            warning: Some(format!("无法读取偏好文件，已使用默认值：{error}")),
            preserved_copy: None,
        },
    }
}

pub fn save_to_path(path: &Path, preferences: &Preferences) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "偏好文件缺少父目录".to_owned())?;
    fs::create_dir_all(parent).map_err(|error| format!("无法创建偏好目录：{error}"))?;
    let normalized = preferences.clone().normalized();
    let json = serde_json::to_vec_pretty(&normalized)
        .map_err(|error| format!("无法序列化偏好：{error}"))?;
    let temp = unique_temp_path(parent, path);
    let write_result = (|| -> Result<(), String> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|error| format!("无法创建临时偏好文件：{error}"))?;
        file.write_all(&json)
            .map_err(|error| format!("无法写入临时偏好文件：{error}"))?;
        file.write_all(b"\n")
            .map_err(|error| format!("无法写入临时偏好文件：{error}"))?;
        file.sync_all()
            .map_err(|error| format!("无法同步临时偏好文件：{error}"))?;
        drop(file);
        fs::rename(&temp, path).map_err(|error| format!("无法替换偏好文件：{error}"))
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    write_result
}

fn unique_temp_path(parent: &Path, destination: &Path) -> PathBuf {
    let sequence = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
    let stem = destination
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(DEFAULT_FILE_NAME);
    parent.join(format!(".{stem}.tmp-{}-{sequence}", std::process::id()))
}

fn preserve_corrupt_copy(path: &Path) -> Option<PathBuf> {
    let parent = path.parent()?;
    let file_name = path.file_name()?.to_string_lossy();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_millis();
    for attempt in 0..1000_u32 {
        let candidate = parent.join(format!(
            "{file_name}.corrupt-{stamp}-{}-{attempt}",
            std::process::id()
        ));
        if fs::copy(path, &candidate).is_ok() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trend::{
        parse_tooltip_fields, HeatmapColorScheme, HeatmapRangeMode, HeatmapThresholdMode,
    };

    fn temp_path(label: &str) -> PathBuf {
        let sequence = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
        std::env::temp_dir().join(format!(
            "tokenscope-native-{label}-{}-{sequence}",
            std::process::id()
        ))
    }

    #[test]
    fn missing_file_loads_defaults_without_creating_anything() {
        let directory = temp_path("missing");
        let path = directory.join("preferences.json");
        let outcome = load_from_path(&path);
        assert_eq!(outcome.preferences, Preferences::default());
        assert!(outcome.warning.is_none());
        assert!(!path.exists());
    }

    #[test]
    fn save_and_load_are_versioned_normalized_and_leave_no_temp_file() {
        let directory = temp_path("roundtrip");
        let path = directory.join("preferences.json");
        let preferences = Preferences {
            version: 99,
            tooltip_fields: parse_tooltip_fields(&[
                "cost".into(),
                "total".into(),
                "cost".into(),
                "unknown".into(),
            ]),
            heatmap: HeatmapConfig {
                range: HeatmapRangeMode::Custom,
                custom_days: -10,
                threshold_mode: HeatmapThresholdMode::Custom,
                custom_thresholds_tokens: [60_000_000, 5_000_000, 20_000_000],
                color_scheme: HeatmapColorScheme::Cyan,
                custom_color: "#BADA55".into(),
            },
        };
        save_to_path(&path, &preferences).unwrap();
        let outcome = load_from_path(&path);
        assert!(outcome.warning.is_none());
        assert_eq!(outcome.preferences.version, PREFERENCES_VERSION);
        assert_eq!(
            outcome.preferences.tooltip_fields,
            vec![TooltipField::Total, TooltipField::Cost]
        );
        assert_eq!(outcome.preferences.heatmap.custom_days, 7);
        assert_eq!(
            outcome.preferences.heatmap.custom_thresholds_tokens,
            [5_000_000, 20_000_000, 60_000_000]
        );
        assert_eq!(outcome.preferences.heatmap.custom_color, "#bada55");
        let entries = fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
            .collect::<Vec<_>>();
        assert_eq!(entries, vec!["preferences.json"]);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn corrupt_file_is_preserved_and_falls_back_to_defaults() {
        let directory = temp_path("corrupt");
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("preferences.json");
        let original = b"{ not-json";
        fs::write(&path, original).unwrap();
        let outcome = load_from_path(&path);
        assert_eq!(outcome.preferences, Preferences::default());
        assert!(outcome.warning.is_some());
        let copy = outcome.preserved_copy.expect("corrupt copy");
        assert_eq!(fs::read(copy).unwrap(), original);
        assert_eq!(fs::read(&path).unwrap(), original);
        save_to_path(&path, &outcome.preferences).unwrap();
        assert!(path.exists());
        let entries = fs::read_dir(&directory).unwrap().count();
        assert_eq!(entries, 2);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn future_version_is_not_silently_rewritten() {
        let directory = temp_path("future");
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("preferences.json");
        let contents = serde_json::to_vec(&serde_json::json!({
            "version": 2,
            "tooltip_fields": ["total"],
            "heatmap": {}
        }))
        .unwrap();
        fs::write(&path, &contents).unwrap();
        let outcome = load_from_path(&path);
        assert_eq!(outcome.preferences, Preferences::default());
        assert!(outcome.warning.unwrap().contains("版本"));
        assert_eq!(fs::read(&path).unwrap(), contents);
        assert!(outcome.preserved_copy.is_some());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn default_path_uses_native_specific_directory_when_available() {
        let path = default_path().unwrap();
        let text = path.to_string_lossy();
        assert!(text.ends_with("preferences.json"));
        assert!(!text.to_ascii_lowercase().contains("webview"));
        assert!(!text.contains("Local Storage"));
    }
}
