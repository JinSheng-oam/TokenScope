//! Standalone CLI for managing TokenScope skills, skill sources, and MCP configs.
//! Reuses `tokenscope-config` directly so CLI and desktop share one implementation.

mod args;
mod cmd_mcp;
mod cmd_repo;
mod cmd_skills;
mod output;

use output::{print_err, CliError};
use std::env;

const USAGE: &str = r#"TokenScope CLI — 统一管理多 Agent 技能与 MCP 配置

用法:
  tokenscope-cli [--json] <group> <command> [options]

命令组:
  repo status                     查看中央库路径、数量汇总与更新代理配置
  agents list                     查看各 Agent 安装状态、技能根目录与 MCP 配置路径

  skills list                     列出全部技能（--provider, --enabled-only, --source-type, --tag, --include-builtin）
  skills show <name>              查看单个技能详情、部署状态、诊断与摘要
  skills status <name>            查看单个技能在各 Agent 的部署与来源状态
  skills inspect <source>         预览远程 GitHub / skills.sh 来源候选技能
  skills install <source>         安装来源（--name, --skill-path, --agent, --mode link|copy, --local）
  skills check [<name>...|--all]  检查上游更新
  skills update <name>...|--all   更新指定或全部已绑定来源的技能
  skills detect-source [<name>...|--all]  自动识别未绑定来源
  skills bind-source <name> <source> [--candidate-path P]  绑定来源以便自动更新
  skills deploy <name>... --agent A [--agent B]... [--mode link|copy]
  skills undeploy <name>... --agent A [--agent B]...
  skills remove <name> [--dry-run] [--yes]   移入回收站（须 --yes 执行）
  skills trash list | restore <slot> | purge <slot> --yes
  skills presets list | save <name> | delete <name> --yes | apply <name> [--dry-run]
  skills manifest export | preview <file>

  mcp list [--provider P] [--include-secrets]
  mcp show <name> [--provider P] [--include-secrets]
  mcp upsert <name> [options | --from-json <file|->]
  mcp enable <name> (--agent A... | --all)
  mcp disable <name> (--agent A... | --all)
  mcp remove <name> [--agent A]... [--delete-central] [--dry-run] [--yes]
  mcp import <file|-> [--agent A]... [--no-central] [--overwrite]

全局选项:
  --json                          输出结构化 JSON（错误写入 stderr，退出码非 0）
  -h, --help                      显示帮助
  -V, --version                   显示版本

退出码:
  0 成功 | 1 一般错误 | 2 参数错误 | 3 目标冲突 | 4 需要 --yes 确认
"#;

fn dispatch(json_mode: bool, rest: &[String]) -> Result<(), CliError> {
    if rest.is_empty() {
        return Err(CliError::usage("缺少命令；使用 --help 查看用法"));
    }
    let group = rest[0].as_str();
    let tail = &rest[1..];
    match group {
        "repo" => cmd_repo::run_repo(json_mode, tail),
        "agents" => cmd_repo::run_agents(json_mode, tail),
        "skills" => cmd_skills::run(json_mode, tail),
        "mcp" => cmd_mcp::run(json_mode, tail),
        other => Err(CliError::usage(format!(
            "未知命令组：{other}；使用 --help 查看可用命令"
        ))),
    }
}

fn main() {
    let raw: Vec<String> = env::args().skip(1).collect();
    let (json_mode, help, version, rest) = args::extract_globals(&raw);

    if version {
        if json_mode {
            println!(
                "{}",
                serde_json::json!({
                    "ok": true,
                    "data": { "name": "tokenscope-cli", "version": env!("CARGO_PKG_VERSION") }
                })
            );
        } else {
            println!("tokenscope-cli {}", env!("CARGO_PKG_VERSION"));
        }
        return;
    }
    if help && rest.is_empty() {
        print!("{USAGE}");
        return;
    }
    if help {
        // Print concise help for any subcommand when -h/--help is given.
        print!("{USAGE}");
        return;
    }
    if let Err(err) = dispatch(json_mode, &rest) {
        print_err(json_mode, &err);
        std::process::exit(err.exit_code);
    }
}
