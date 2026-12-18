use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Manager};

const MAX_EXPORT_BYTES: usize = 20 * 1024 * 1024;
const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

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

fn validate_plain_filename(filename: &str) -> Result<Option<&str>, String> {
    if filename.is_empty()
        || filename.contains("..")
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains(':')
        || filename.chars().any(char::is_control)
    {
        return Err("导出文件名无效".into());
    }
    Ok(Path::new(filename)
        .extension()
        .and_then(|value| value.to_str()))
}

pub(crate) fn validate_filename(filename: &str) -> Result<(), String> {
    let extension = validate_plain_filename(filename)?;
    if !matches!(extension, Some("csv" | "json" | "md")) {
        return Err("导出文件只支持 .csv、.json 和 .md".into());
    }
    Ok(())
}

pub(crate) fn validate_image_filename(filename: &str) -> Result<(), String> {
    let extension = validate_plain_filename(filename)?;
    if !matches!(extension, Some("png")) {
        return Err("分享图片只支持 .png 格式".into());
    }
    Ok(())
}

fn decode_base64_byte(byte: u8) -> Result<u8, String> {
    match byte {
        b'A'..=b'Z' => Ok(byte - b'A'),
        b'a'..=b'z' => Ok(byte - b'a' + 26),
        b'0'..=b'9' => Ok(byte - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err("图片 Base64 数据包含无效字符".into()),
    }
}

pub(crate) fn decode_png_base64(raw: &str) -> Result<Vec<u8>, String> {
    let trimmed = raw
        .trim()
        .strip_prefix("data:image/png;base64,")
        .unwrap_or(raw.trim());
    let cleaned: Vec<u8> = trimmed
        .bytes()
        .filter(|b| !matches!(b, b'\r' | b'\n' | b' '))
        .collect();
    if cleaned.is_empty() || !cleaned.len().is_multiple_of(4) {
        return Err("图片 Base64 编码长度无效".into());
    }
    let padding = cleaned.iter().rev().take_while(|&&b| b == b'=').count();
    if padding > 2 {
        return Err("图片 Base64 填充格式无效".into());
    }
    let mut output = Vec::with_capacity((cleaned.len() / 4) * 3 - padding);
    let chunks = cleaned.chunks_exact(4);
    let last_index = chunks.len().saturating_sub(1);
    for (idx, chunk) in chunks.enumerate() {
        let is_last = idx == last_index;
        let pad_in_chunk = if chunk[3] == b'=' {
            if chunk[2] == b'=' {
                2
            } else {
                1
            }
        } else {
            0
        };
        if pad_in_chunk > 0 && !is_last {
            return Err("图片 Base64 填充位置无效".into());
        }
        let a = decode_base64_byte(chunk[0])?;
        let b = decode_base64_byte(chunk[1])?;
        let c = if pad_in_chunk >= 2 {
            0
        } else {
            decode_base64_byte(chunk[2])?
        };
        let d = if pad_in_chunk >= 1 {
            0
        } else {
            decode_base64_byte(chunk[3])?
        };
        output.push((a << 2) | (b >> 4));
        if pad_in_chunk < 2 {
            output.push((b << 4) | (c >> 2));
        }
        if pad_in_chunk < 1 {
            output.push((c << 6) | d);
        }
    }
    validate_content(&output)?;
    if output.len() < PNG_MAGIC.len() || &output[..PNG_MAGIC.len()] != PNG_MAGIC {
        return Err("仅支持保存有效 PNG 图片数据".into());
    }
    Ok(output)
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

#[tauri::command]
pub(crate) async fn save_share_image(
    app: AppHandle,
    filename: String,
    png_base64: String,
) -> Result<ExportSaveResult, String> {
    validate_image_filename(&filename)?;
    let bytes = decode_png_base64(&png_base64)?;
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
            &bytes,
        )
    })
    .await
    .map_err(|error| format!("保存分享图片失败：{error}"))?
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
        assert!(validate_image_filename("tokenscope-share.png").is_ok());
        assert!(validate_image_filename("tokenscope-share.jpg").is_err());
        assert!(validate_image_filename("../tokenscope-share.png").is_err());
    }

    #[test]
    fn decode_png_base64_validates_payload_and_magic_header() {
        // 8-byte PNG header + 1 dummy chunk byte -> "iVBORw0KGgoA"
        let valid_b64 = "data:image/png;base64,iVBORw0KGgoAAQ==";
        let decoded = decode_png_base64(valid_b64).unwrap();
        assert_eq!(&decoded[..8], PNG_MAGIC);
        assert_eq!(decoded.len(), 10);

        // Non-PNG bytes ("hello!") -> "aGVsbG8h"
        assert!(decode_png_base64("aGVsbG8h").is_err());
        assert!(decode_png_base64("not-base64!").is_err());
        assert!(decode_png_base64("").is_err());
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
