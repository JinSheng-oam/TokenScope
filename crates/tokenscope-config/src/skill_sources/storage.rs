use super::source::{clone_source, discover, resolve_skill_dir_in_repo, valid_relative};
use super::{Metadata, Source, MAX_BYTES, MAX_FILES, META};
use crate::{
    agent_customizations::{
        is_link,
        library::{has_user_skill_name, set_provider_enabled},
        require_skill_provider_installed, roots, valid_skill_name, CustomizationId,
    },
    update_network::UpdateNetworkConfig,
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const LOCAL_IMPORT_META: &str = ".tokenscope-local-import.json";

pub(super) fn skill_root(id: &CustomizationId) -> Result<PathBuf, String> {
    if !valid_skill_name(&id.name) {
        return Err("无效的 skill 名称".into());
    }
    let root = roots(&id.provider)?
        .into_iter()
        .find(|r| r.id == id.root && r.kind == "skill")
        .ok_or("不支持的 skill 目录")?;
    root.require_writable()?;
    Ok(root.path)
}
pub(super) fn snapshot(root: &Path) -> Result<BTreeMap<String, String>, String> {
    fn walk(
        root: &Path,
        dir: &Path,
        out: &mut BTreeMap<String, String>,
        bytes: &mut u64,
    ) -> Result<(), String> {
        for item in fs::read_dir(dir).map_err(|e| format!("读取 skill 失败：{e}"))? {
            let item = item.map_err(|e| format!("读取 skill 失败：{e}"))?;
            if item.file_name() == ".git" {
                continue;
            }
            let ty = item
                .file_type()
                .map_err(|e| format!("读取 skill 失败：{e}"))?;
            let path = item.path();
            let rel = path
                .strip_prefix(root)
                .map_err(|_| "无效的 skill 路径")?
                .to_str()
                .ok_or("skill 路径不是 UTF-8")?
                .replace('\\', "/");
            if rel == META || rel == LOCAL_IMPORT_META || rel == crate::summary_cache::SUMMARY_FILE
            {
                continue;
            }
            if is_link(&path) {
                return Err("skill 包含符号链接，无法安全导入".into());
            }
            if ty.is_dir() {
                walk(root, &path, out, bytes)?;
            } else if ty.is_file() {
                *bytes += item
                    .metadata()
                    .map_err(|e| format!("读取文件失败：{e}"))?
                    .len();
                if *bytes > MAX_BYTES || out.len() >= MAX_FILES {
                    return Err("skill 超过 20 MiB 或 500 个文件".into());
                }
                let data = fs::read(&path).map_err(|e| format!("读取文件失败：{e}"))?;
                out.insert(rel, format!("{:x}", Sha256::digest(&data)));
            } else {
                return Err("skill 包含不支持的文件类型".into());
            }
        }
        Ok(())
    }
    let mut files = BTreeMap::new();
    let mut bytes = 0;
    walk(root, root, &mut files, &mut bytes)?;
    Ok(files)
}
pub(super) fn copy_skill(
    from: &Path,
    to: &Path,
    files: &BTreeMap<String, String>,
) -> Result<(), String> {
    fs::create_dir(to).map_err(|e| format!("创建安装目录失败：{e}"))?;
    for name in files.keys() {
        if !valid_relative(name) {
            return Err("来源包含无效路径".into());
        }
        let dest = to.join(name);
        fs::create_dir_all(dest.parent().ok_or("无效路径")?)
            .map_err(|e| format!("创建目录失败：{e}"))?;
        fs::copy(from.join(name), &dest).map_err(|e| format!("复制 skill 失败：{e}"))?;
    }
    Ok(())
}
pub(super) fn write_meta(dir: &Path, meta: &Metadata) -> Result<(), String> {
    let data = serde_json::to_vec(meta).map_err(|_| "来源信息编码失败")?;
    let target = dir.join(META);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "系统时间无效")?
        .as_nanos();
    let tmp = dir.join(format!("{META}.tmp-{}-{nanos}", std::process::id()));
    let result = (|| {
        let mut file = fs::File::create(&tmp).map_err(|e| format!("创建来源临时文件失败：{e}"))?;
        file.write_all(&data)
            .map_err(|e| format!("写入来源信息失败：{e}"))?;
        file.sync_all()
            .map_err(|e| format!("刷新来源信息失败：{e}"))?;
        drop(file);
        fs::rename(&tmp, &target).map_err(|e| format!("保存来源信息失败：{e}"))
    })();
    if result.is_err() && tmp.exists() {
        let _ = fs::remove_file(&tmp);
    }
    result
}
pub(super) fn stage(root: &Path) -> Result<PathBuf, String> {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "系统时间无效")?
        .as_nanos();
    Ok(root.join(format!(".tokenscope-stage-{}-{n}", std::process::id())))
}
pub(super) fn install(
    id: &CustomizationId,
    source: Source,
    revision: &str,
    skill_path: &str,
    proxy: Option<&UpdateNetworkConfig>,
) -> Result<(), String> {
    if !valid_relative(skill_path) {
        return Err("无效的 skill 路径".into());
    }
    let root = skill_root(id)?;
    require_skill_provider_installed(&id.provider)?;
    let target = root.join(&id.name);
    if fs::symlink_metadata(&target).is_ok() {
        return Err("目标 skill 已存在，请选择其他名称".into());
    }
    let (_tmp, repo, latest) = clone_source(&source, proxy)?;
    if latest != revision {
        return Err("仓库在预览后发生变化，请重新预览".into());
    }
    let matches = discover(&repo, &source)?;
    if !matches.iter().any(|c| c.path == skill_path) {
        return Err("skill 不在预览结果中".into());
    }
    let from = resolve_skill_dir_in_repo(&repo, skill_path)?;
    let files = snapshot(&from)?;
    if !files.contains_key("SKILL.md") {
        return Err("缺少 SKILL.md".into());
    }
    require_skill_provider_installed(&id.provider)?;
    fs::create_dir_all(&root).map_err(|e| format!("创建 skill 目录失败：{e}"))?;
    let staging = stage(&root)?;
    let result = (|| {
        copy_skill(&from, &staging, &files)?;
        write_meta(
            &staging,
            &Metadata {
                source,
                revision: latest,
                skill_path: skill_path.into(),
                files,
            },
        )?;
        if fs::symlink_metadata(&target).is_ok() {
            return Err("目标 skill 已存在".into());
        }
        fs::rename(&staging, &target).map_err(|e| format!("安装失败：{e}"))
    })();
    if staging.exists() {
        let _ = fs::remove_dir_all(staging);
    }
    result
}

pub(super) fn install_multi(
    name: &str,
    source: Source,
    revision: &str,
    skill_path: &str,
    target_providers: &[String],
    sync_modes: &HashMap<String, String>,
    proxy: Option<&UpdateNetworkConfig>,
) -> Result<(), String> {
    if target_providers.is_empty() {
        return Err("请至少选择一个目标工具".into());
    }
    if !valid_skill_name(name) {
        return Err("无效的 skill 名称".into());
    }
    for provider in target_providers {
        require_skill_provider_installed(provider)?;
    }
    let central_id = CustomizationId {
        provider: "library".into(),
        root: "tokenscope-skills".into(),
        name: name.into(),
    };
    let central_dir = skill_root(&central_id)?.join(name);
    install(&central_id, source, revision, skill_path, proxy)?;
    let mut enabled: Vec<(String, String)> = Vec::new();
    for provider in target_providers {
        let mode = sync_modes
            .get(provider)
            .map(String::as_str)
            .unwrap_or("link");
        if let Err(err) = set_provider_enabled(&central_id, provider, true, mode) {
            for (prev_provider, prev_mode) in enabled.into_iter().rev() {
                if let Ok(p_roots) = roots(&prev_provider) {
                    for root in p_roots
                        .into_iter()
                        .filter(|r| r.kind == "skill" && !r.is_builtin())
                    {
                        let entry = root.path.join(name);
                        if is_link(&entry) {
                            #[cfg(windows)]
                            let _ = fs::remove_dir(&entry).or_else(|_| fs::remove_file(&entry));
                            #[cfg(unix)]
                            let _ = fs::remove_file(&entry);
                        } else if prev_mode == "copy" && entry.is_dir() {
                            let _ = fs::remove_dir_all(&entry);
                        }
                    }
                }
            }
            let _ = fs::remove_dir_all(&central_dir);
            return Err(format!("部署到 {provider} 失败，已回滚安装：{err}"));
        }
        enabled.push((provider.clone(), mode.to_string()));
    }
    Ok(())
}

pub(super) fn import_local(path: &str, name: &str) -> Result<(), String> {
    let id = CustomizationId {
        provider: "library".into(),
        root: "tokenscope-skills".into(),
        name: name.into(),
    };
    let root = skill_root(&id)?;
    if has_user_skill_name(name)? {
        return Err("已有同名技能，请从本机列表选择，或为导入副本使用其他名称".into());
    }
    let path = path.trim();
    let path = path
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(path);
    copy_local_skill(Path::new(path), &root, name)
}

fn copy_local_skill(input: &Path, root: &Path, name: &str) -> Result<(), String> {
    if !input.is_absolute() {
        return Err("请输入技能目录的完整路径".into());
    }
    let source = fs::canonicalize(input).map_err(|e| format!("无法读取本机技能：{e}"))?;
    if !source.is_dir() || !source.join("SKILL.md").is_file() {
        return Err("请选择包含 SKILL.md 的技能目录".into());
    }
    let files = snapshot(&source)?;
    if !files.contains_key("SKILL.md") {
        return Err("目录缺少普通 SKILL.md 文件".into());
    }
    fs::create_dir_all(root).map_err(|e| format!("创建技能库失败：{e}"))?;
    let staging = stage(root)?;
    let target = root.join(name);
    let result = (|| {
        copy_skill(&source, &staging, &files)?;
        if snapshot(&staging)? != files {
            return Err("原技能文件刚刚发生变化，请重新导入".into());
        }
        let marker_tmp = staging.join(format!("{LOCAL_IMPORT_META}.tmp"));
        fs::write(&marker_tmp, br#"{"kind":"import"}"#)
            .and_then(|_| fs::rename(&marker_tmp, staging.join(LOCAL_IMPORT_META)))
            .map_err(|e| format!("保存导入标记失败：{e}"))?;
        if fs::symlink_metadata(&target).is_ok() {
            return Err("目标技能已存在".into());
        }
        fs::rename(&staging, &target).map_err(|e| format!("导入技能失败：{e}"))
    })();
    if staging.exists() {
        let _ = fs::remove_dir_all(staging);
    }
    result
}

pub(super) fn read_meta(path: &Path) -> Result<Option<Metadata>, String> {
    match fs::read(path.join(META)) {
        Ok(data) if data.len() <= 1024 * 1024 => serde_json::from_slice(&data)
            .map(Some)
            .map_err(|_| "来源记录损坏".into()),
        Ok(_) => Err("来源记录过大".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("读取来源失败：{e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skill_sources::source::Temp;

    #[test]
    fn imports_a_folder_as_a_copy_and_preserves_existing_files() {
        let temp = Temp::new().unwrap();
        let source = temp.0.join("external");
        let library = temp.0.join("library");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("SKILL.md"), "original").unwrap();
        fs::write(source.join("example.txt"), "asset").unwrap();
        copy_local_skill(&source, &library, "example").unwrap();
        let target = library.join("example");
        assert_eq!(
            fs::read_to_string(target.join("example.txt")).unwrap(),
            "asset"
        );
        fs::write(source.join("SKILL.md"), "changed").unwrap();
        assert!(copy_local_skill(&source, &library, "example").is_err());
        assert_eq!(
            fs::read_to_string(target.join("SKILL.md")).unwrap(),
            "original"
        );
        assert_eq!(
            fs::read_to_string(source.join("SKILL.md")).unwrap(),
            "changed"
        );
    }
}
