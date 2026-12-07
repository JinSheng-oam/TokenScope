use serde::Serialize;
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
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

#[tauri::command]
pub(crate) async fn save_export_file(
    app: AppHandle,
    filename: String,
    content: String,
) -> Result<ExportSaveResult, String> {
    validate_filename(&filename)?;
    validate_content(content.as_bytes())?;
    tauri::async_runtime::spawn_blocking(move || {
        let download = app.path().download_dir().ok();
        let local = app
            .path()
            .app_local_data_dir()
            .map_err(|error| format!("无法获取应用本地数据目录：{error}"))?
            .join("exports");
        if let Some(download) = download {
            if let Ok(result) = save_to(&download, &filename, content.as_bytes()) {
                return Ok(result);
            }
        }
        save_to(&local, &filename, content.as_bytes())
    })
    .await
    .map_err(|error| format!("导出任务失败：{error}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let dir = std::env::temp_dir().join(format!("tokenscope-export-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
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
}
