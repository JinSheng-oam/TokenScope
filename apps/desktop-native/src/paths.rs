use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const IDENTIFIER: &str = "dev.tokenscope.desktop";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct WebDavConfigFile {
    pub enabled: bool,
    pub url: String,
    pub username: String,
}

pub(crate) fn webdav_config_path(app: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(app).map_err(|_| "无法创建同步配置目录")?;
    Ok(app.join("sync-webdav.json"))
}

pub(crate) fn sync_config_path(app: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(app).map_err(|_| "无法创建同步配置目录")?;
    Ok(app.join("sync-hub-url.txt"))
}

fn write_atomic_secret_free(path: &Path, content: &str, label: &str) -> Result<(), String> {
    let mut temp = path.to_owned();
    temp.set_extension(format!("tmp-{}", std::process::id()));
    match fs::remove_file(&temp) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("清理旧{label}临时文件失败：{error}")),
    }
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&temp)
        .map_err(|error| format!("创建{label}失败：{error}"))?;
    file.write_all(content.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("写入{label}失败：{error}"))?;
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("清理旧{label}失败：{error}")),
    }
    fs::rename(&temp, path).map_err(|error| format!("原子替换{label}失败：{error}"))?;
    Ok(())
}

pub(crate) fn persist_webdav_config_file(app: &Path, json: &str) -> Result<(), String> {
    let path = webdav_config_path(app)?;
    write_atomic_secret_free(&path, json, "WebDAV 配置")
}

pub(crate) fn clear_webdav_config_file(app: &Path) -> Result<(), String> {
    let path = webdav_config_path(app)?;
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("删除 WebDAV 配置失败：{error}")),
    }
}

pub(crate) fn persist_sync_hub_url(app: &Path, hub_origin: &str) -> Result<(), String> {
    let hub = tokenscope_sync_client::HubUrl::parse(hub_origin).map_err(|e| e.to_string())?;
    let path = sync_config_path(app)?;
    write_atomic_secret_free(&path, hub.origin(), "Hub 地址配置")
}

pub(crate) fn read_sync_hub_url(app: &Path) -> Result<Option<String>, String> {
    let path = sync_config_path(app)?;
    match fs::read_to_string(path) {
        Ok(raw) => {
            let trimmed = raw.trim();
            Ok((!trimmed.is_empty()).then(|| trimmed.to_owned()))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("读取 Hub 配置失败：{error}")),
    }
}

pub(crate) fn clear_sync_hub_url(app: &Path) -> Result<(), String> {
    let path = sync_config_path(app)?;
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("删除 Hub 配置失败：{error}")),
    }
}

pub(crate) fn database() -> Result<PathBuf, String> {
    let target = dirs::data_local_dir()
        .map(|root| root.join(IDENTIFIER).join("tokenscope.db"))
        .ok_or("无法确定本机用量目录")?;
    if let Some(parent) = target.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = migrate_legacy_database(&target);
    Ok(target)
}

/// One-time safe migration from legacy Roaming directory to LocalAppData.
fn migrate_legacy_database(target: &Path) -> Result<(), String> {
    if target.exists() {
        return Ok(());
    }
    let Ok(legacy_dir) = config_dir() else {
        return Ok(());
    };
    let legacy = legacy_dir.join("tokenscope.db");
    if !legacy.is_file() {
        return Ok(());
    }
    stop_legacy_agent(&legacy)?;
    let target_dir = target.parent().ok_or("无效数据库路径")?;
    let suffixes = ["", "-wal", "-shm", ".device-id"];
    let mut staged = Vec::new();
    for suffix in suffixes {
        let source = legacy_dir.join(format!("tokenscope.db{suffix}"));
        if !source.exists() {
            continue;
        }
        let final_path = target_dir.join(format!("tokenscope.db{suffix}"));
        let mut temporary = final_path.as_os_str().to_os_string();
        temporary.push(".migrating");
        let temporary = PathBuf::from(temporary);
        let _ = fs::remove_file(&temporary);
        if let Err(error) = fs::copy(&source, &temporary) {
            for (tmp, _) in staged {
                let _ = fs::remove_file(tmp);
            }
            let _ = fs::remove_file(&temporary);
            return Err(format!("迁移数据库失败：{error}"));
        }
        staged.push((temporary, final_path));
    }
    let mut installed = Vec::new();
    for (temporary, final_path) in staged {
        if let Err(error) = fs::rename(&temporary, &final_path) {
            for path in &installed {
                let _ = fs::remove_file(path);
            }
            let _ = fs::remove_file(&temporary);
            return Err(format!("安装迁移后的数据库失败：{error}"));
        }
        installed.push(final_path);
    }
    for suffix in suffixes {
        let _ = fs::remove_file(legacy_dir.join(format!("tokenscope.db{suffix}")));
    }
    Ok(())
}

fn stop_legacy_agent(legacy_db: &Path) -> Result<(), String> {
    if !agent_is_running(legacy_db).unwrap_or(false) {
        return Ok(());
    }
    let marker = sibling(legacy_db, ".shutdown");
    fs::write(&marker, b"").map_err(|e| format!("无法通知旧版采集器停止：{e}"))?;
    for _ in 0..100 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if !agent_is_running(legacy_db).unwrap_or(true) {
            let _ = fs::remove_file(&marker);
            return Ok(());
        }
    }
    let _ = fs::remove_file(&marker);
    Err("旧版 TokenScope 采集器仍在运行，数据库迁移已中止".into())
}

pub(crate) fn read_pipe_bounded(
    mut reader: impl io::Read,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let read = reader
            .read(&mut chunk)
            .map_err(|error| format!("读取子进程输出失败：{error}"))?;
        if read == 0 {
            break;
        }
        if buf.len().saturating_add(read) > max_bytes {
            return Err("子进程输出超出大小上限".into());
        }
        buf.extend_from_slice(&chunk[..read]);
    }
    Ok(buf)
}

pub(crate) fn config_dir() -> Result<PathBuf, String> {
    dirs::data_dir()
        .map(|root| root.join(IDENTIFIER))
        .ok_or("无法确定同步配置目录".into())
}

pub(crate) fn sibling(db: &Path, suffix: &str) -> PathBuf {
    let mut name = db.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

pub(crate) fn agent_is_running(db: &Path) -> Result<bool, String> {
    let db = db.canonicalize().map_err(|_| "无法确定数据库路径")?;
    let file = match OpenOptions::new()
        .read(true)
        .write(true)
        .open(sibling(&db, ".lock"))
    {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err("无法读取采集器锁".into()),
    };
    match FileExt::try_lock_exclusive(&file) {
        Ok(()) => {
            let _ = FileExt::unlock(&file);
            Ok(false)
        }
        Err(error)
            if error.kind() == io::ErrorKind::WouldBlock
                || (cfg!(windows) && error.raw_os_error() == Some(33)) =>
        {
            Ok(true)
        }
        Err(_) => Err("无法检查采集器锁".into()),
    }
}

pub(crate) fn agent_binary() -> Option<PathBuf> {
    if let Some(override_path) = std::env::var_os("TOKENSCOPE_AGENT_PATH") {
        let path = PathBuf::from(override_path);
        if path.is_file() {
            return path.canonicalize().ok().or(Some(path));
        }
    }
    let filename = if cfg!(windows) {
        "tokenscope-agent.exe"
    } else {
        "tokenscope-agent"
    };
    let mut candidates = Vec::new();
    if let Some(folder) = std::env::current_exe()
        .ok()
        .and_then(|file| file.parent().map(Path::to_path_buf))
    {
        candidates.extend([
            folder.join(filename),
            folder.join("resources").join(filename),
            folder.join("binaries").join(filename),
        ]);
    }
    if cfg!(debug_assertions) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent()?.parent()?;
        candidates.push(root.join("target/debug").join(filename));
    }
    candidates
        .into_iter()
        .find(|file| file.is_file())
        .and_then(|file| file.canonicalize().ok())
}

pub(crate) fn rotate_log(path: &Path) -> io::Result<()> {
    if !fs::metadata(path).is_ok_and(|data| data.len() > 5 * 1024 * 1024) {
        return Ok(());
    }
    for generation in (1..=3).rev() {
        let from = if generation == 1 {
            path.to_owned()
        } else {
            sibling(path, &format!(".{}", generation - 1))
        };
        let to = sibling(path, &format!(".{generation}"));
        if from.is_file() {
            fs::rename(from, to)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lock_probe_does_not_create_a_lock_or_compete_with_the_agent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("usage.db");
        fs::write(&path, []).unwrap();
        assert!(!agent_is_running(&path).unwrap());
        let lock = sibling(&path, ".lock");
        assert!(!lock.exists());
        let writer = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock)
            .unwrap();
        FileExt::lock_exclusive(&writer).unwrap();
        assert!(agent_is_running(&path).unwrap());
        drop(writer);
        assert!(!agent_is_running(&path).unwrap());
    }
    #[test]
    fn logs_rotate_at_five_mebibytes_and_retain_three_generations() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("agent.log");
        for index in 1..=5 {
            fs::write(&log, [index]).unwrap();
            OpenOptions::new()
                .write(true)
                .open(&log)
                .unwrap()
                .set_len(5 * 1024 * 1024 + 1)
                .unwrap();
            rotate_log(&log).unwrap();
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
        assert_eq!(fs::read(sibling(&log, ".3")).unwrap()[0], 3);
    }
}
