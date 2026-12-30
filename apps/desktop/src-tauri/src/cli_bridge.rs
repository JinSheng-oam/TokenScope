//! Publishes the bundled `tokenscope-cli` binary into `~/.tokenscope/bin/`
//! with a `.version` stamp written only after SHA-256 verification.

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{fs, path::Path, time::{SystemTime, UNIX_EPOCH}};
use tauri::{AppHandle, Manager};
use tokenscope_config::{agent_customizations::replace_file, cli_bin_dir};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CliBuildMetadata {
    app_version: String,
    binary: String,
    sha256: String,
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn publish_from_resources(resources_dir: &Path, bin_dir: &Path) -> Result<(), String> {
    let meta_path = resources_dir.join("cli-build.json");
    if !meta_path.is_file() {
        return Ok(());
    }
    let meta_bytes = fs::read(&meta_path).map_err(|e| format!("读取 cli-build.json 失败：{e}"))?;
    let meta: CliBuildMetadata =
        serde_json::from_slice(&meta_bytes).map_err(|e| format!("解析 cli-build.json 失败：{e}"))?;
    let src_bin = resources_dir.join(&meta.binary);
    if !src_bin.is_file() {
        return Err(format!("安装包缺少随附 CLI：{}", meta.binary));
    }

    let expected_stamp = format!("{}\n{}\n", meta.app_version, meta.sha256.to_ascii_lowercase());
    let dest_bin = bin_dir.join(&meta.binary);
    let stamp_path = bin_dir.join(".version");

    if dest_bin.is_file()
        && fs::read_to_string(&stamp_path).is_ok_and(|s| s == expected_stamp)
    {
        return Ok(());
    }

    fs::create_dir_all(bin_dir).map_err(|e| format!("创建 CLI 目录失败：{e}"))?;
    let bytes = fs::read(&src_bin).map_err(|e| format!("读取随附 CLI 失败：{e}"))?;
    let actual_hash = sha256_hex(&bytes);
    if actual_hash != meta.sha256.to_ascii_lowercase() {
        return Err("随附 CLI 校验和不匹配，已中止发布".into());
    }

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let tmp_bin = bin_dir.join(format!(".{}.tmp-{}-{stamp}", meta.binary, std::process::id()));
    fs::write(&tmp_bin, &bytes).map_err(|e| format!("写入临时 CLI 失败：{e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp_bin, fs::Permissions::from_mode(0o755));
    }
    let exists = dest_bin.exists();
    if let Err(e) = replace_file(&tmp_bin, &dest_bin, exists) {
        let _ = fs::remove_file(&tmp_bin);
        return Err(format!("替换 CLI 二进制失败：{e}"));
    }

    let tmp_stamp = bin_dir.join(format!(".version.tmp-{}-{stamp}", std::process::id()));
    fs::write(&tmp_stamp, expected_stamp.as_bytes())
        .map_err(|e| format!("写入 CLI 版本戳失败：{e}"))?;
    let stamp_exists = stamp_path.exists();
    if let Err(e) = replace_file(&tmp_stamp, &stamp_path, stamp_exists) {
        let _ = fs::remove_file(&tmp_stamp);
        return Err(format!("更新 CLI 版本戳失败：{e}"));
    }
    Ok(())
}

pub(crate) fn publish_bundled_cli(app: &AppHandle) {
    let Ok(resource_dir) = app.path().resource_dir() else {
        return;
    };
    let Ok(bin_dir) = cli_bin_dir() else {
        return;
    };
    // Tauri places bundle resources under `<resource_dir>/resources/` on some layouts.
    let candidates = [resource_dir.join("resources"), resource_dir];
    for dir in candidates {
        if dir.join("cli-build.json").is_file() {
            if let Err(err) = publish_from_resources(&dir, &bin_dir) {
                eprintln!("TokenScope CLI bridge publish warning: {err}");
            }
            return;
        }
    }
}
