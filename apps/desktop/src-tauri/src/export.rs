use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Manager};

const MAX_EXPORT_BYTES: usize = 20 * 1024 * 1024;

fn validate_content(content: &[u8]) -> Result<(), String> {
    if content.len() > MAX_EXPORT_BYTES {
        return Err("导出内容超过 20 MiB 限制".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExportSaveResult {
    pub path: String,
    pub bytes: usize,
}

pub(crate) fn validate_filename(filename: &str) -> Result<(), String> {
    if filename.is_empty()
        || filename.contains("..")
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains(':')
        || filename.chars().any(char::is_control)
    {
        return Err("导出文件名无效".into());
    }
    let extension = Path::new(filename)
        .extension()
        .and_then(|value| value.to_str());
    if !matches!(extension, Some("csv" | "json" | "md")) {
        return Err("导出文件只支持 .csv、.json 和 .md".into());
    }
    Ok(())
}

fn unique_path(dir: &Path, filename: &str) -> Result<(PathBuf, fs::File), String> {
    let original = Path::new(filename);
    let stem = original
        .file_stem()
        .and_then(|v| v.to_str())
        .ok_or("导出文件名无效")?;
    let ext = original
        .extension()
        .and_then(|v| v.to_str())
        .ok_or("导出文件名无效")?;
    for index in 0..=100_000_u32 {
        let candidate = if index == 0 {
            dir.join(filename)
        } else {
            dir.join(format!("{stem} ({index}).{ext}"))
        };
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("创建导出文件失败：{error}")),
        }
    }
    Err("无法分配不冲突的导出文件名".into())
}

fn save_to(dir: &Path, filename: &str, content: &[u8]) -> Result<ExportSaveResult, String> {
    fs::create_dir_all(dir).map_err(|error| format!("创建导出目录失败：{error}"))?;
    let (path, mut file) = unique_path(dir, filename)?;
    if let Err(error) = file.write_all(content).and_then(|_| file.sync_all()) {
        let _ = fs::remove_file(&path);
        return Err(format!("写入导出文件失败：{error}"));
    }
    Ok(ExportSaveResult {
        path: path.to_string_lossy().into_owned(),
        bytes: content.len(),
    })
}

fn save_with_fallback(
    download_dir: Result<PathBuf, String>,
    fallback_dir: impl FnOnce() -> Result<PathBuf, String>,
    filename: &str,
    content: &[u8],
) -> Result<ExportSaveResult, String> {
    if let Ok(download_dir) = download_dir {
        if let Ok(result) = save_to(&download_dir, filename, content) {
            return Ok(result);
        }
    }
    save_to(&fallback_dir()?, filename, content)
}

#[tauri::command]
pub(crate) async fn save_export_file(
    app: AppHandle,
    filename: String,
    content: String,
) -> Result<ExportSaveResult, String> {
    validate_filename(&filename)?;
    validate_content(content.as_bytes())?;
    tauri::async_runtime::spawn_blocking(move || {
        save_with_fallback(
            app.path()
                .download_dir()
                .map_err(|error| format!("无法获取下载目录：{error}")),
            || {
                app.path()
                    .app_local_data_dir()
                    .map(|dir| dir.join("exports"))
                    .map_err(|error| format!("无法获取应用本地数据目录：{error}"))
            },
            &filename,
            content.as_bytes(),
        )
    })
    .await
    .map_err(|error| format!("导出任务失败：{error}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary_export_dir(label: &str) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        for _ in 0..100 {
            let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "tokenscope-export-{label}-{}-{sequence}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return path,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("failed to create test export directory: {error}"),
            }
        }
        panic!("failed to allocate unique test export directory")
    }

    #[test]
    fn export_filename_validation_enforces_plain_names_and_extensions() {
        for invalid in [
            "",
            "../report.csv",
            "report..csv",
            "folder/report.csv",
            "folder\\report.csv",
            "C:report.csv",
            "bad\nname.csv",
            "report.txt",
        ] {
            assert!(validate_filename(invalid).is_err(), "accepted {invalid:?}");
        }
        for valid in ["report.csv", "report.json", "report.md"] {
            assert!(validate_filename(valid).is_ok(), "rejected {valid:?}");
        }
    }

    #[test]
    fn concurrent_style_collisions_get_incremented_names_without_overwrite() {
        let dir = temporary_export_dir("collision");
        let first = save_to(&dir, "report.csv", b"one").unwrap();
        let second = save_to(&dir, "report.csv", b"two").unwrap();
        assert!(first.path.ends_with("report.csv"));
        assert!(second.path.ends_with("report (1).csv"));
        assert_eq!(fs::read(first.path).unwrap(), b"one");
        assert_eq!(fs::read(second.path).unwrap(), b"two");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn export_content_size_limit_is_inclusive_at_twenty_mib() {
        assert!(validate_content(&vec![0; MAX_EXPORT_BYTES]).is_ok());
        assert!(validate_content(&vec![0; MAX_EXPORT_BYTES + 1]).is_err());
    }

    #[test]
    fn export_result_round_trips_as_camel_case_json() {
        let result = ExportSaveResult {
            path: "C:/Users/example/Downloads/report.csv".into(),
            bytes: 42,
        };
        let json = serde_json::to_value(&result).unwrap();
        assert_eq!(json["path"], result.path);
        assert_eq!(json["bytes"], result.bytes);
        assert_eq!(
            serde_json::from_value::<ExportSaveResult>(json).unwrap(),
            result
        );
    }

    #[test]
    fn successful_download_export_does_not_resolve_fallback_directory() {
        let root = temporary_export_dir("primary");
        let download = root.join("downloads");
        let result = save_with_fallback(
            Ok(download.clone()),
            || Err("fallback path is unavailable".into()),
            "report.csv",
            b"download",
        )
        .unwrap();
        assert!(Path::new(&result.path).starts_with(&download));
        assert_eq!(fs::read(&result.path).unwrap(), b"download");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_download_export_resolves_and_uses_fallback_directory() {
        let root = temporary_export_dir("fallback");
        let blocked_download = root.join("download-is-a-file");
        fs::write(&blocked_download, b"block directory creation").unwrap();
        let fallback = root.join("local-data").join("exports");
        let mut fallback_resolved = false;
        let result = save_with_fallback(
            Ok(blocked_download),
            || {
                fallback_resolved = true;
                Ok(fallback.clone())
            },
            "report.json",
            b"fallback",
        )
        .unwrap();
        assert!(fallback_resolved);
        assert!(Path::new(&result.path).starts_with(&fallback));
        assert_eq!(fs::read(&result.path).unwrap(), b"fallback");
        let unavailable_download = save_with_fallback(
            Err("download directory is unavailable".into()),
            || Ok(fallback.clone()),
            "other.csv",
            b"resolved fallback",
        )
        .unwrap();
        assert!(Path::new(&unavailable_download.path).starts_with(&fallback));
        assert_eq!(
            fs::read(&unavailable_download.path).unwrap(),
            b"resolved fallback"
        );
        fs::remove_dir_all(root).unwrap();
    }
}
