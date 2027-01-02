//! Local tools use the original configuration crate. Offline examples run in
//! a child with a private home so no global environment is changed in a UI,
//! collection or sync thread.
pub(crate) mod instructions;
pub(crate) mod mcp;
pub(crate) mod shared;
pub(crate) mod skills;

use crate::data::DataMode;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, OnceLock};

pub(crate) const PROVIDERS: [(&str, &str); 5] = [
    ("codex", "Codex"),
    ("claude", "Claude Code"),
    ("antigravity", "Antigravity"),
    ("pi", "Pi Agent"),
    ("deepseek", "DeepSeek Harness"),
];

#[derive(Serialize, Deserialize)]
pub(crate) enum Request {
    Instructions(instructions::Action),
    Mcp(Box<mcp::Action>),
    Shared(shared::Action),
    Skills(skills::Action),
}

#[derive(Serialize, Deserialize)]
pub(crate) enum Response {
    Instructions(instructions::View),
    Mcp(mcp::View),
    Shared(shared::View),
    Skills(Box<skills::View>),
}

fn execute(request: Request, config: &Path, demo: bool) -> Result<Response, String> {
    match request {
        Request::Instructions(action) => instructions::run(action).map(Response::Instructions),
        Request::Mcp(action) => mcp::run(*action).map(Response::Mcp),
        Request::Shared(action) => shared::run(config, action, demo).map(Response::Shared),
        Request::Skills(action) => skills::run(action, demo).map(|v| Response::Skills(Box::new(v))),
    }
}

type Sample = Arc<OnceLock<Result<tempfile::TempDir, String>>>;

#[derive(Clone, Default)]
pub(crate) struct Workspace {
    sample: Sample,
    lock: Arc<std::sync::Mutex<()>>,
}

const FLAG: &str = "TOKENSCOPE_NATIVE_EXAMPLE_ROOT";
const PREFIX: &str = "TokenScope-toolbox-v1 ";
const LIMIT: u64 = 32 * 1024 * 1024;

fn new_example() -> Result<tempfile::TempDir, String> {
    let directory = tempfile::Builder::new()
        .prefix("tokenscope-offline-")
        .tempdir()
        .map_err(|_| "无法初始化离线样例")?;
    let root = directory.path();
    for (name, contents) in [
        (
            ".codex/AGENTS.md",
            "# Codex 工作约定\n\n- 使用简体中文沟通。\n- 变更后运行相关测试。\n\n@review.md\n",
        ),
        (
            ".codex/review.md",
            "# 代码审查\n\n检查数据边界、错误处理和回归测试。\n",
        ),
        (
            ".claude/CLAUDE.md",
            "# 项目说明\n\n先查看仓库中的开发指南。\n",
        ),
        (".gemini/GEMINI.md", "# 开发约定\n\n沿用现有组件和布局。\n"),
        (
            ".pi/agent/AGENTS.md",
            "# 终端约定\n\n使用 UTF-8 读取文本。\n",
        ),
        (".dsh/AGENTS.md", "# 交付要求\n\n记录验证结果。\n"),
        (
            ".codex/config.toml",
            "[mcp_servers.files]\ncommand = \"sample-fs\"\nargs = [\"./examples\"]\n",
        ),
        (".claude/settings.json", "{}"),
        (".gemini/antigravity/installation_id", "offline"),
        (".pi/agent/settings.json", "{}"),
        (".dsh/settings.yaml", "{}\n"),
        (
            "config/instruction-sync/state.json",
            r##"{"draft":"# 协作约定\n\n- 使用简体中文沟通。\n- 修改前先阅读项目约定。\n- 提交前检查改动范围并运行测试。\n","enabled":false,"auto_apply":false,"selected":["codex-instructions/AGENTS.md","claude-instructions/CLAUDE.md"],"base":null,"endpoint":null,"applied":{}}"##,
        ),
    ] {
        write_example(root, name, contents)?;
    }
    for (agent, name, summary) in [
        (
            ".codex",
            "code-review",
            "审查代码变更，检查回归风险与测试覆盖。",
        ),
        (
            ".codex",
            "project-notes",
            "整理项目约定，生成可检索的开发笔记。",
        ),
        (".claude", "release-check", "核对版本、变更记录和构建产物。"),
        (
            ".tokenscope",
            "data-report",
            "汇总表格，按日期与工具生成用量报告。",
        ),
        (
            ".tokenscope",
            "ui-audit",
            "检查布局、颜色对比度与键盘操作。",
        ),
        (
            ".pi/agent",
            "log-reader",
            "定位日志里的异常时间段和错误类型。",
        ),
    ] {
        write_example(root,&format!("{agent}/skills/{name}/SKILL.md"),&format!("---\nname: {name}\ndescription: {summary}\n---\n\n# {name}\n\n{summary}\n\n## 使用步骤\n\n1. 确认目标范围。\n2. 读取输入并核对结果。\n"))?;
    }
    write_example(
        root,
        ".codex/skills/code-review/references/checklist.md",
        "# 检查清单\n\n- 数据边界\n- 回归测试\n",
    )?;
    Ok(directory)
}

fn write_example(root: &Path, name: &str, contents: &str) -> Result<(), String> {
    let path = root.join(name);
    std::fs::create_dir_all(path.parent().ok_or("无效样例目录")?)
        .and_then(|_| std::fs::write(path, contents))
        .map_err(|_| "无法创建离线样例".into())
}

impl Workspace {
    pub(crate) fn run(&self, mode: &DataMode, request: Request) -> Result<Response, String> {
        let _guard = self.lock.lock().map_err(|_| "配置操作已中断")?;
        match mode {
            DataMode::ReadOnly(_) => {
                Err("只读数据库模式不访问本机配置。可在系统设置中连接本机或切换到离线样例。".into())
            }
            DataMode::Live(_) => execute(request, &crate::paths::config_dir()?, false),
            DataMode::Demo => {
                let dir = self
                    .sample
                    .get_or_init(new_example)
                    .as_ref()
                    .map_err(Clone::clone)?;
                run_example(dir.path(), request)
            }
        }
    }
}

/// No app environment or credentials are inherited by the example process.
/// Only a compact, in-memory JSON message passes over each pipe.
fn run_example(dir: &Path, request: Request) -> Result<Response, String> {
    let payload = serde_json::to_vec(&request).map_err(|_| "无法编码样例操作")?;
    if payload.len() as u64 > LIMIT {
        return Err("请求超过样例大小上限".into());
    }
    let mut command = Command::new(std::env::current_exe().map_err(|_| "找不到原生程序")?);
    #[cfg(test)]
    command.args([
        "--exact",
        "toolbox::tests::sample_worker",
        "--nocapture",
        "--test-threads=1",
    ]);
    #[cfg(not(test))]
    command.arg("--example-tools");
    command
        .env_clear()
        .current_dir(dir)
        .env(FLAG, dir)
        .env("USERPROFILE", dir)
        .env("HOME", dir)
        .env("LOCALAPPDATA", dir.join("local"))
        .env("APPDATA", dir.join("config"))
        .env("TOKENSCOPE_LOCAL_DATA_DIR", dir.join("local"))
        .env("PATH", dir.join("bin"))
        .env("TEMP", dir)
        .env("TMP", dir)
        .env("TMPDIR", dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if let Some(root) = std::env::var_os("SYSTEMROOT") {
            command.env("SYSTEMROOT", root);
        }
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|_| "无法启动隔离样例")?;
    let result = child
        .stdin
        .take()
        .ok_or("样例管道不可用")?
        .write_all(&payload);
    let output = child.wait_with_output().map_err(|_| "无法读取样例结果")?;
    if result.is_err() || !output.status.success() {
        return Err("离线配置操作未完成".into());
    }
    let raw = std::str::from_utf8(&output.stdout).map_err(|_| "样例结果编码无效")?;
    let json = raw
        .lines()
        .find_map(|line| line.strip_prefix(PREFIX))
        .ok_or("未收到样例结果")?;
    serde_json::from_str::<Result<Response, String>>(json).map_err(|_| "样例结果解析失败")?
}

fn request_from_parent() -> Result<Response, String> {
    let dir = std::env::var_os(FLAG)
        .map(PathBuf::from)
        .ok_or("无效的离线工作区")?;
    if !dir.is_absolute()
        || !dir
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("tokenscope-offline-"))
        || std::env::current_dir().ok().as_ref() != Some(&dir)
        || crate::agent_customizations::home()? != dir
        || std::env::vars_os().any(|(key, _)| {
            matches!(
                key.to_string_lossy().to_uppercase().as_str(),
                "CODEX_HOME"
                    | "CLAUDE_CONFIG_DIR"
                    | "PI_CODING_AGENT_DIR"
                    | "DSH_HOME"
                    | "DSH_AGENTS_HOME"
                    | "TOKENSCOPE_HOME"
                    | "TOKENSCOPE_GEMINI_HOME"
            )
        })
    {
        return Err("样例目录校验失败".into());
    }
    let request =
        serde_json::from_reader(std::io::stdin().take(LIMIT)).map_err(|_| "无法读取操作")?;
    execute(request, &dir.join("config"), true)
}

pub fn serve_example() -> Result<(), String> {
    let response = request_from_parent();
    let mut out = std::io::stdout().lock();
    write!(out, "\n{PREFIX}").map_err(|_| "未连接到原生应用")?;
    serde_json::to_writer(&mut out, &response).map_err(|_| "无法返回样例结果")?;
    writeln!(out).map_err(|_| "无法完成样例操作".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use instructions::Action;
    #[test]
    fn sample_worker() {
        if std::env::var_os(FLAG).is_some() {
            serve_example().unwrap();
        }
    }

    #[test]
    fn isolated_instruction_edits_preserve_the_main_reference_and_check_external_changes() {
        let context = Workspace::default();
        let run = |action| match context
            .run(&DataMode::Demo, Request::Instructions(action))
            .unwrap()
        {
            Response::Instructions(view) => view,
            _ => panic!("unexpected response"),
        };
        let items = run(Action::List {
            provider: "codex".into(),
        });
        let id = items
            .entries
            .iter()
            .find(|row| row.id.name == "review.md")
            .unwrap()
            .id
            .clone();
        let root = context.sample.get().unwrap().as_ref().unwrap().path();
        assert!(Path::new(&items.entries[0].path).starts_with(root));
        let original = run(Action::Select(id.clone()));
        assert!(original.referenced);
        let next = run(Action::Reference {
            id: id.clone(),
            expected: original.content.clone(),
            content: "updated".into(),
            enabled: false,
            target_main: None,
        });
        assert_eq!(next.content.as_deref(), Some("updated"));
        assert!(!next.referenced);
        assert!(context
            .run(
                &DataMode::Demo,
                Request::Instructions(Action::Save {
                    id: id.clone(),
                    expected: original.content,
                    content: "stale".into()
                })
            )
            .is_err());
        assert_eq!(run(Action::Select(id)).content, next.content);
        let shared = |action| match context
            .run(&DataMode::Demo, Request::Shared(action))
            .unwrap()
        {
            Response::Shared(view) => view,
            _ => panic!("unexpected response"),
        };
        let preview = shared(shared::Action::Preview);
        assert_eq!(preview.changes.len(), 2);
        let first = &preview.changes[0];
        let approved = [(first.key.clone(), first.token.clone().unwrap())]
            .into_iter()
            .collect();
        let applied = shared(shared::Action::Apply { approved });
        assert_eq!(
            applied
                .targets
                .iter()
                .filter(|item| item.initialized)
                .count(),
            1
        );
        let body = std::fs::read_to_string(root.join(".codex/AGENTS.md")).unwrap();
        assert!(body.contains("tokenscope:shared-instructions:start"));
        assert!(!body.contains("@review.md"));
        shared(shared::Action::Restore {
            key: first.key.clone(),
        });
        let restored = std::fs::read_to_string(root.join(".codex/AGENTS.md")).unwrap();
        assert!(!restored.contains("tokenscope:shared-instructions:start"));
        assert!(context
            .run(
                &DataMode::ReadOnly(root.join("sample.db")),
                Request::Shared(shared::Action::Load)
            )
            .is_err());
    }
}
