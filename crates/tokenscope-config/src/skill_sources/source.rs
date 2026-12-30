use super::{Candidate, Inspection, Source};
use crate::{
    agent_customizations::{is_link, valid_skill_name},
    update_network::{apply_git_proxy, UpdateNetworkConfig},
};
use std::{
    env, fs,
    io::Read,
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub(super) const GIT_QUERY_TIMEOUT: Duration = Duration::from_secs(20);
pub(super) const GIT_CLONE_TIMEOUT: Duration = Duration::from_secs(90);
const GIT_OUTPUT_LIMIT: u64 = 2 * 1024 * 1024;
const GIT_INFO_REFS_LIMIT: usize = 2 * 1024 * 1024;
const GIT_HOOKS_SINK: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

fn safe_part(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && !s.starts_with('-')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}
pub(super) fn source_from(input: &str) -> Result<Source, String> {
    let input = input.trim().trim_end_matches('/');
    let (remaining, marketplace) = if let Some(s) = input.strip_prefix("https://github.com/") {
        (s, false)
    } else if let Some(s) = input.strip_prefix("https://skills.sh/") {
        (s, true)
    } else if !input.contains("://") {
        (input, true)
    } else {
        return Err("请输入 GitHub 仓库或 skills.sh 页面地址".into());
    };
    let parts: Vec<&str> = remaining.split('/').collect();
    if parts.len() < 2 || !safe_part(parts[0]) {
        return Err("来源应包含 GitHub 用户和仓库".into());
    }
    let (raw_repo, named_skill) = if marketplace {
        parts[1]
            .split_once('@')
            .map_or((parts[1], None), |(repo, skill)| (repo, Some(skill)))
    } else {
        (parts[1], None)
    };
    let repo = raw_repo.strip_suffix(".git").unwrap_or(raw_repo);
    if !safe_part(repo) {
        return Err("无效的仓库名称".into());
    }
    let mut branch = None;
    let mut subpath = None;
    let mut skill = None;
    if marketplace {
        if parts.len() > 3
            || (named_skill.is_some() && parts.len() > 2)
            || named_skill.is_some_and(|s| !safe_part(s))
            || parts.get(2).is_some_and(|s| !safe_part(s))
        {
            return Err("skills.sh 地址格式应为 owner/repo/skill".into());
        }
        skill = named_skill
            .or_else(|| parts.get(2).copied())
            .map(str::to_owned);
    } else if parts.len() > 2 {
        if parts[2] == "blob" && parts.len() >= 5 && safe_part(parts[3]) {
            let tail = &parts[4..];
            if tail.iter().any(|s| !safe_part(s)) {
                return Err("GitHub 文件地址无效".into());
            }
            branch = Some(parts[3].to_owned());
            let dir_parts = if tail
                .last()
                .is_some_and(|p| p.eq_ignore_ascii_case("SKILL.md"))
            {
                &tail[..tail.len() - 1]
            } else {
                tail
            };
            if !dir_parts.is_empty() {
                subpath = Some(dir_parts.join("/"));
            }
        } else if parts.len() < 5
            || parts[2] != "tree"
            || !safe_part(parts[3])
            || parts[4..].iter().any(|s| !safe_part(s))
        {
            return Err(
                "GitHub 子目录地址应为 /tree/分支/目录（含 / 的分支请改用仓库根目录）".into(),
            );
        } else {
            branch = Some(parts[3].to_owned());
            subpath = Some(parts[4..].join("/"));
        }
    }
    Ok(Source {
        url: format!("https://github.com/{}/{repo}.git", parts[0]),
        branch,
        subpath,
        skill,
    })
}

pub(super) struct Temp(pub(super) PathBuf);
impl Temp {
    pub(super) fn new() -> Result<Self, String> {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "系统时间无效")?
            .as_nanos();
        let dir = env::temp_dir().join(format!("tokenscope-skill-{}-{n}", std::process::id()));
        fs::create_dir(&dir).map_err(|e| format!("创建临时目录失败：{e}"))?;
        Ok(Self(dir))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn redact_url_credentials(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(idx) = rest.find("://") {
        let split = idx + 3;
        out.push_str(&rest[..split]);
        rest = &rest[split..];
        let end = rest
            .find(|c: char| c.is_whitespace() || c == '/' || c == '?' || c == '#')
            .unwrap_or(rest.len());
        let authority = &rest[..end];
        if let Some((_, host)) = authority.rsplit_once('@') {
            out.push_str("***@");
            out.push_str(host);
        } else {
            out.push_str(authority);
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

pub(super) fn format_command_stderr(prefix: &str, stderr: &str) -> String {
    let line = stderr
        .lines()
        .map(str::trim)
        .rev()
        .find(|line| !line.is_empty())
        .unwrap_or("");
    let lower = line.to_ascii_lowercase();
    if lower.contains("repository not found")
        || lower.contains("not found") && lower.contains("404")
    {
        return format!("{prefix}：未找到远程仓库或无权访问");
    }
    if lower.contains("authentication failed")
        || lower.contains("could not read username")
        || lower.contains("returned error: 403")
        || lower.contains("returned error: 401")
    {
        return format!("{prefix}：认证失败或访问被拒绝（401/403）");
    }
    if lower.contains("returned error: 429") || lower.contains("rate limit") {
        return format!("{prefix}：触发远端限流（429），请稍后重试");
    }
    if lower.contains("could not resolve host")
        || lower.contains("failed to connect")
        || lower.contains("connection timed out")
        || lower.contains("proxy")
    {
        return format!("{prefix}：网络连接或代理失败，请检查网络与代理设置");
    }
    if line.is_empty() {
        return format!("{prefix}，请检查地址、网络和环境配置");
    }
    let clean: String = redact_url_credentials(line).chars().take(180).collect();
    format!("{prefix}：{clean}")
}

pub(super) fn run_command_with_timeout(
    mut command: Command,
    timeout: Duration,
    output_limit: u64,
    timeout_label: &str,
) -> Result<(std::process::ExitStatus, Vec<u8>, Vec<u8>), String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("无法启动外部命令：{e}"))?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdout_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(stream) = stdout {
            let _ = stream.take(output_limit).read_to_end(&mut buf);
        }
        buf
    });
    let stderr_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(stream) = stderr {
            let _ = stream.take(output_limit).read_to_end(&mut buf);
        }
        buf
    });
    let deadline = Instant::now() + timeout;
    let mut poll_ms = 5u64;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_handle.join();
                    let _ = stderr_handle.join();
                    return Err(format!(
                        "{timeout_label}超时（超过 {} 秒）",
                        timeout.as_secs()
                    ));
                }
                thread::sleep(Duration::from_millis(poll_ms));
                poll_ms = (poll_ms * 2).min(25);
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_handle.join();
                let _ = stderr_handle.join();
                return Err(format!("等待 {timeout_label} 失败：{e}"));
            }
        }
    };
    let out = stdout_handle.join().unwrap_or_default();
    let err = stderr_handle.join().unwrap_or_default();
    Ok((status, out, err))
}

pub(super) fn run_git(
    args: &[&str],
    cwd: Option<&Path>,
    proxy: Option<&UpdateNetworkConfig>,
    timeout: Duration,
) -> Result<String, String> {
    let mut command = Command::new("git");
    command
        .args([
            "-c",
            "protocol.file.allow=never",
            "-c",
            "core.symlinks=false",
            "-c",
            &format!("core.hooksPath={GIT_HOOKS_SINK}"),
            "-c",
            "core.fsmonitor=false",
            "-c",
            "filter.lfs.smudge=",
            "-c",
            "filter.lfs.clean=",
            "-c",
            "filter.lfs.process=",
            "-c",
            "filter.lfs.required=false",
        ])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0");
    if let Some(cfg) = proxy {
        apply_git_proxy(&mut command, cfg);
    }
    if let Some(path) = cwd {
        command.current_dir(path);
    }
    let (status, stdout, stderr) =
        run_command_with_timeout(command, timeout, GIT_OUTPUT_LIMIT, "Git 操作")?;
    if !status.success() {
        let stderr_text = String::from_utf8_lossy(&stderr);
        return Err(format_command_stderr("Git 获取仓库失败", &stderr_text));
    }
    String::from_utf8(stdout)
        .map(|s| s.trim().to_owned())
        .map_err(|_| "Git 输出格式无效".into())
}

pub(super) fn resolve_skill_dir_in_repo(repo: &Path, skill_path: &str) -> Result<PathBuf, String> {
    if !valid_relative(skill_path) {
        return Err("无效的 skill 路径".into());
    }
    let repo_canon = fs::canonicalize(repo).map_err(|_| "仓库目录不存在")?;
    let mut current = repo.to_path_buf();
    for component in Path::new(skill_path).components() {
        match component {
            Component::Normal(part) => {
                current.push(part);
                if is_link(&current) {
                    return Err("来源 skill 路径包含符号链接，已拒绝".into());
                }
            }
            _ => return Err("无效的 skill 路径".into()),
        }
    }
    let actual = fs::canonicalize(&current).map_err(|_| "仓库子目录不存在")?;
    if !actual.starts_with(&repo_canon) {
        return Err("仓库子目录越过来源边界".into());
    }
    Ok(actual)
}
pub(super) fn validate_source(source: &Source) -> Result<(), String> {
    let canonical = source_from(&source.url)?;
    if canonical.url != source.url
        || source.branch.as_deref().is_some_and(|s| !safe_part(s))
        || source
            .subpath
            .as_deref()
            .is_some_and(|s| !valid_relative(s) || s.split('/').any(|part| !safe_part(part)))
        || source.skill.as_deref().is_some_and(|s| !safe_part(s))
    {
        return Err("来源信息无效".into());
    }
    Ok(())
}

fn parse_git_info_refs(body: &[u8], names: &[String]) -> Option<String> {
    let mut pos = 0usize;
    let mut refs = std::collections::HashMap::<&str, &str>::new();
    while pos + 4 <= body.len() {
        let len_hex = std::str::from_utf8(&body[pos..pos + 4]).ok()?;
        let pkt_len = usize::from_str_radix(len_hex, 16).ok()?;
        pos += 4;
        if pkt_len == 0 {
            continue;
        }
        if pkt_len < 4 || pos + (pkt_len - 4) > body.len() {
            return None;
        }
        let payload = &body[pos..pos + (pkt_len - 4)];
        pos += pkt_len - 4;
        if payload.starts_with(b"#") {
            continue;
        }
        let line = payload.split(|&b| b == b'\0').next().unwrap_or(payload);
        let line = line.strip_suffix(b"\n").unwrap_or(line);
        let Ok(text) = std::str::from_utf8(line) else {
            continue;
        };
        let Some((sha, reference)) = text.split_once(' ') else {
            continue;
        };
        if sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()) {
            refs.entry(reference).or_insert(sha);
        }
    }
    names
        .iter()
        .find_map(|name| refs.get(name.as_str()).map(|sha| (*sha).to_owned()))
}

fn remote_revision_http(
    client: &reqwest::blocking::Client,
    source: &Source,
    names: &[String],
) -> Option<String> {
    if !source.url.starts_with("https://github.com/") {
        return None;
    }
    let endpoint = format!("{}/info/refs?service=git-upload-pack", source.url);
    let resp = client.get(&endpoint).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    if resp
        .content_length()
        .is_some_and(|len| len > GIT_INFO_REFS_LIMIT as u64)
    {
        return None;
    }
    let mut buf = Vec::new();
    let read = resp
        .take((GIT_INFO_REFS_LIMIT + 1) as u64)
        .read_to_end(&mut buf)
        .ok()?;
    if read > GIT_INFO_REFS_LIMIT {
        return None;
    }
    parse_git_info_refs(&buf, names)
}

pub(super) fn remote_revision_with_client(
    source: &Source,
    proxy: Option<&UpdateNetworkConfig>,
    client: Option<&reqwest::blocking::Client>,
) -> Result<String, String> {
    let names = match &source.branch {
        Some(branch) => vec![
            format!("refs/heads/{branch}"),
            format!("refs/tags/{branch}^{{}}"),
            format!("refs/tags/{branch}"),
        ],
        None => vec!["HEAD".into()],
    };
    if let Some(client) = client {
        if let Some(sha) = remote_revision_http(client, source, &names) {
            return Ok(sha);
        }
    }
    let mut args = vec!["ls-remote", "--exit-code", "--", &source.url];
    args.extend(names.iter().map(String::as_str));
    let response = run_git(&args, None, proxy, GIT_QUERY_TIMEOUT)?;
    names
        .iter()
        .find_map(|name| {
            response.lines().find_map(|line| {
                let (sha, reference) = line.split_once('\t')?;
                (reference == name).then_some(sha.to_owned())
            })
        })
        .ok_or_else(|| "找不到来源分支或标签的版本".into())
}

fn try_sparse_clone(
    source: &Source,
    repo: &Path,
    target: &str,
    subpath: &str,
    proxy: Option<&UpdateNetworkConfig>,
) -> bool {
    if subpath.is_empty()
        || !valid_relative(subpath)
        || subpath.split('/').any(|part| !safe_part(part))
    {
        return false;
    }
    let mut args = vec![
        "clone",
        "--quiet",
        "--depth",
        "1",
        "--single-branch",
        "--filter=blob:none",
        "--sparse",
    ];
    if let Some(branch) = source.branch.as_deref() {
        args.extend(["--branch", branch]);
    }
    args.extend(["--", &source.url, target]);
    if run_git(&args, None, proxy, GIT_CLONE_TIMEOUT).is_err() {
        let _ = fs::remove_dir_all(repo);
        return false;
    }
    if run_git(
        &["sparse-checkout", "set", "--cone", "--", subpath],
        Some(repo),
        proxy,
        GIT_CLONE_TIMEOUT,
    )
    .is_err()
    {
        let _ = fs::remove_dir_all(repo);
        return false;
    }
    true
}

pub(super) fn clone_source_sparse(
    source: &Source,
    subpath_hint: Option<&str>,
    proxy: Option<&UpdateNetworkConfig>,
) -> Result<(Temp, PathBuf, String), String> {
    validate_source(source)?;
    let tmp = Temp::new()?;
    let repo = tmp.0.join("repo");
    let target = repo.to_str().ok_or("临时路径无法表示")?;
    let sparse_used = subpath_hint
        .or(source.subpath.as_deref())
        .is_some_and(|subpath| try_sparse_clone(source, &repo, target, subpath, proxy));
    if !sparse_used {
        let mut args = vec!["clone", "--quiet", "--depth", "1", "--single-branch"];
        if let Some(branch) = source.branch.as_deref() {
            args.extend(["--branch", branch]);
        }
        args.extend(["--", &source.url, target]);
        run_git(&args, None, proxy, GIT_CLONE_TIMEOUT)?;
    }
    let revision = run_git(
        &["rev-parse", "HEAD"],
        Some(&repo),
        proxy,
        GIT_QUERY_TIMEOUT,
    )?;
    Ok((tmp, repo, revision))
}

pub(super) fn clone_source(
    source: &Source,
    proxy: Option<&UpdateNetworkConfig>,
) -> Result<(Temp, PathBuf, String), String> {
    clone_source_sparse(source, source.subpath.as_deref(), proxy)
}
pub(super) fn valid_relative(path: &str) -> bool {
    path.is_empty()
        || (path.len() <= 1024
            && Path::new(path)
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
            && !path.contains('\\'))
}
fn frontmatter_name(body: &str) -> Option<&str> {
    let text = body.strip_prefix('\u{feff}').unwrap_or(body);
    let mut lines = text.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    for line in lines {
        let trimmed = line.trim();
        if trimmed == "---" || trimmed == "..." {
            break;
        }
        if line.starts_with(' ')
            || line.starts_with('\t')
            || trimmed.is_empty()
            || trimmed.starts_with('#')
        {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if key.trim() != "name" {
            continue;
        }
        let cleaned = value.trim().trim_matches('"').trim_matches('\'').trim();
        return (!cleaned.is_empty()).then_some(cleaned);
    }
    None
}

pub(super) fn discover(repo: &Path, source: &Source) -> Result<Vec<Candidate>, String> {
    let start = source.subpath.as_deref().unwrap_or("");
    if !valid_relative(start) {
        return Err("无效的仓库子目录".into());
    }
    let actual_start = fs::canonicalize(repo.join(start)).map_err(|_| "仓库子目录不存在")?;
    let actual_repo = fs::canonicalize(repo).map_err(|_| "仓库目录不存在")?;
    if !actual_start.starts_with(&actual_repo) {
        return Err("仓库子目录越过来源边界".into());
    }
    let mut pending = vec![(repo.join(start), 0usize)];
    let mut found = Vec::new();
    let mut visited = 0usize;
    while let Some((dir, depth)) = pending.pop() {
        visited += 1;
        if visited > 5000 {
            return Err("仓库目录过多，请提供更具体的子目录".into());
        }
        if dir.join("SKILL.md").is_file() {
            let path = dir
                .strip_prefix(repo)
                .map_err(|_| "无效的仓库目录")?
                .to_string_lossy()
                .replace('\\', "/");
            let dir_name = if path.is_empty() {
                source
                    .url
                    .rsplit('/')
                    .next()
                    .and_then(|s| s.strip_suffix(".git"))
                    .ok_or("无效的仓库名称")?
                    .to_owned()
            } else {
                dir.file_name()
                    .and_then(|v| v.to_str())
                    .ok_or("skill 名称不是 UTF-8")?
                    .to_owned()
            };
            let manifest = dir.join("SKILL.md");
            let name_matches_dir = source
                .skill
                .as_deref()
                .is_none_or(|want| want == dir_name.as_str());
            if name_matches_dir && !valid_skill_name(&dir_name) {
                continue;
            }
            let metadata = match fs::symlink_metadata(&manifest) {
                Ok(meta) => meta,
                Err(_) if name_matches_dir => return Err("无法读取 SKILL.md".into()),
                Err(_) => continue,
            };
            if metadata.file_type().is_symlink() || metadata.len() > 1024 * 1024 {
                if name_matches_dir {
                    return Err("SKILL.md 是符号链接或超过 1 MiB".into());
                }
                continue;
            }
            let body = match fs::read_to_string(manifest) {
                Ok(text) => text,
                Err(_) if name_matches_dir => return Err("SKILL.md 不是可读的 UTF-8 文件".into()),
                Err(_) => continue,
            };
            // skills.sh slugs often match SKILL.md frontmatter `name` rather than the directory name.
            let matched_name = match source.skill.as_deref() {
                None => Some(dir_name),
                Some(want) if want == dir_name => Some(dir_name),
                Some(want) if frontmatter_name(&body) == Some(want) && valid_skill_name(want) => {
                    Some(want.to_owned())
                }
                Some(_) => None,
            };
            if let Some(name) = matched_name {
                let preview = body.chars().take(12000).collect();
                found.push(Candidate {
                    path,
                    name,
                    preview,
                });
            }
            continue;
        }
        if depth >= 8 {
            continue;
        }
        let entries = fs::read_dir(&dir).map_err(|e| format!("读取仓库目录失败：{e}"))?;
        for item in entries {
            let item = item.map_err(|e| format!("读取仓库目录失败：{e}"))?;
            let ty = item
                .file_type()
                .map_err(|e| format!("读取仓库目录失败：{e}"))?;
            let name = item.file_name().to_string_lossy().to_string();
            if ty.is_dir()
                && !ty.is_symlink()
                && (!name.starts_with('.')
                    || matches!(
                        name.as_str(),
                        ".agents" | ".claude" | ".codex" | ".gemini" | ".dsh"
                    ))
                && !matches!(name.as_str(), "node_modules" | "target" | "vendor")
            {
                pending.push((item.path(), depth + 1));
            }
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    if found.is_empty() {
        return Err("来源中没有找到匹配的 SKILL.md".into());
    }
    Ok(found)
}
pub fn inspect(input: &str, proxy: Option<&UpdateNetworkConfig>) -> Result<Inspection, String> {
    let source = source_from(input)?;
    let (_tmp, repo, revision) = clone_source(&source, proxy)?;
    let candidates = discover(&repo, &source)?;
    Ok(Inspection {
        source,
        revision,
        candidates,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_credentials_and_classifies_git_stderr() {
        let msg = format_command_stderr(
            "Git 获取仓库失败",
            "fatal: unable to access 'https://user:secret@github.com/a/b.git/': Failed to connect",
        );
        assert!(!msg.contains("secret"));
        assert!(msg.contains("网络") || msg.contains("代理"));
        assert!(format_command_stderr("失败", "fatal: Repository not found").contains("未找到"));
        assert!(format_command_stderr("失败", "error: returned error: 429").contains("限流"));
    }

    #[test]
    fn parses_blob_skill_md_urls() {
        let parsed =
            source_from("https://github.com/owner/repo/blob/main/skills/demo/SKILL.md").unwrap();
        assert_eq!(parsed.branch.as_deref(), Some("main"));
        assert_eq!(parsed.subpath.as_deref(), Some("skills/demo"));
    }

    #[test]
    fn parses_git_smart_http_info_refs_packets() {
        let pkt = |s: &str| format!("{:04x}{s}", s.len() + 4);
        let head = "1111111111111111111111111111111111111111";
        let main = "2222222222222222222222222222222222222222";
        let raw = format!(
            "{}0000{}{}",
            pkt("# service=git-upload-pack\n"),
            pkt(&format!(
                "{head} HEAD\0symref=HEAD:refs/heads/main agent=git/2.45\n"
            )),
            pkt(&format!("{main} refs/heads/main\n"))
        );
        assert_eq!(
            parse_git_info_refs(raw.as_bytes(), &["HEAD".into()]).as_deref(),
            Some(head)
        );
        assert_eq!(
            parse_git_info_refs(raw.as_bytes(), &["refs/heads/main".into()]).as_deref(),
            Some(main)
        );
        assert_eq!(
            parse_git_info_refs(raw.as_bytes(), &["refs/heads/missing".into()]),
            None
        );
        assert_eq!(parse_git_info_refs(b"00zzbad", &["HEAD".into()]), None);
    }

    #[test]
    fn discover_matches_frontmatter_skill_name_when_folder_differs() {
        let temp = Temp::new().unwrap();
        let skill_dir = temp.0.join("skills/composition-patterns");
        fs::create_dir_all(&skill_dir).unwrap();
        fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: vercel-composition-patterns\ndescription: demo\n---\nbody\n",
        )
        .unwrap();
        let source = source_from("vercel-labs/agent-skills/vercel-composition-patterns").unwrap();
        let found = discover(&temp.0, &source).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, "skills/composition-patterns");
        assert_eq!(found[0].name, "vercel-composition-patterns");

        let mismatch = source_from("vercel-labs/agent-skills/nonexistent-skill").unwrap();
        assert!(discover(&temp.0, &mismatch).is_err());
    }
}
