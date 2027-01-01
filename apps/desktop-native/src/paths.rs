use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io;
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

pub(crate) fn database() -> Result<PathBuf, String> {
    dirs::data_local_dir()
        .map(|root| root.join(IDENTIFIER).join("tokenscope.db"))
        .ok_or("无法确定本机用量目录".into())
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
