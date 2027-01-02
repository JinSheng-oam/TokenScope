use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Instant;

use tokenscope_config::agent_customizations;
mod agent;
mod ai_ops;
#[cfg(windows)]
mod alerts;
mod cli_bridge;
pub mod controller;
pub mod data;
mod diagnostics;
mod finance;
mod fixture;
pub mod format;
mod icons;
pub mod layout;
mod local_accounts;
pub mod optional_cards;
mod paths;
pub mod preferences;
mod pricing;
mod privacy;
pub mod projection;
mod report;
pub mod runtime;
mod session_activity;
mod session_history;
mod share;
mod sync_ops;
mod toolbox;
pub mod trend;
pub mod view_model;
mod widgets;

use data::{check_source, DataMode};

pub use tokenscope_native_ui::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    Help,
    ExampleTools,
    CheckData(DataMode),
    Background(DataMode),
    Open(DataMode),
}

pub fn parse_args(args: impl IntoIterator<Item = OsString>) -> Result<CliAction, String> {
    let mut args = args.into_iter();
    let _program = args.next();
    let mut demo = false;
    let mut live = false;
    let mut background = false;
    let mut check_data = false;
    let mut db: Option<PathBuf> = None;
    let mut pending = args.peekable();

    while let Some(arg) = pending.next() {
        let text = arg
            .to_str()
            .ok_or_else(|| "参数必须是有效的 Unicode 文本".to_owned())?;
        match text {
            "--help" | "-h" => return Ok(CliAction::Help),
            "--example-tools" => return Ok(CliAction::ExampleTools),
            "--demo" => demo = true,
            "--live" => live = true,
            "--background" => background = true,
            "--check-data" => check_data = true,
            "--db" => {
                let value = pending
                    .next()
                    .ok_or_else(|| "--db 需要一个绝对路径".to_owned())?;
                let path = PathBuf::from(value);
                if !path.is_absolute() {
                    return Err("--db 只接受绝对路径".to_owned());
                }
                if db.replace(path).is_some() {
                    return Err("--db 只能指定一次".to_owned());
                }
            }
            other => return Err(format!("未知参数：{other}")),
        }
    }

    if u8::from(demo) + u8::from(live) + u8::from(db.is_some()) > 1 {
        return Err("--demo、--live 与 --db 互斥".to_owned());
    }

    let mode = if live {
        DataMode::Live(paths::database()?)
    } else if let Some(path) = db {
        DataMode::ReadOnly(path)
    } else {
        DataMode::Demo
    };

    if check_data && background {
        return Err("--background 与 --check-data 互斥".into());
    }
    Ok(if background {
        CliAction::Background(mode)
    } else if check_data {
        CliAction::CheckData(mode)
    } else {
        CliAction::Open(mode)
    })
}

pub fn help_text() -> &'static str {
    "TokenScope 原生桌面端\n\n用法：\n  tokenscope-desktop-native [--demo|--live]\n  tokenscope-desktop-native --db <绝对路径>\n  tokenscope-desktop-native [--demo|--live|--db <绝对路径>] --check-data\n\n选项：\n  --demo        使用离线合成数据（默认）\n  --live        连接原版的本机数据库与会话目录\n  --db <路径>   以只读方式打开指定 SQLite 数据库\n  --background  后台启动托盘，按需创建主窗口（Windows）\n  --check-data  不创建窗口，仅校验并输出摘要\n  --help        显示本帮助\n"
}

pub fn execute_cli(action: CliAction) -> Result<(), String> {
    match action {
        CliAction::Help => {
            print!("{}", help_text());
            Ok(())
        }
        CliAction::ExampleTools => toolbox::serve_example(),
        CliAction::CheckData(mode) => {
            let started = Instant::now();
            let summary = check_source(&mode)?;
            println!(
                "mode={} elapsed_ms={} rows={} checksum={}",
                summary.mode,
                started.elapsed().as_millis(),
                summary.rows,
                summary.checksum
            );
            Ok(())
        }
        CliAction::Open(mode) => runtime::run(mode),
        CliAction::Background(mode) => runtime::run_background(mode),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_mode_does_not_fall_through_to_window_or_check() {
        assert_eq!(
            parse_args(args(&["app", "--demo", "--background"])).unwrap(),
            CliAction::Background(DataMode::Demo)
        );
        assert!(parse_args(args(&["app", "--background", "--check-data"])).is_err());
    }

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[test]
    fn defaults_to_demo_window() {
        assert_eq!(
            parse_args(args(&["tokenscope-native"])).unwrap(),
            CliAction::Open(DataMode::Demo)
        );
    }

    #[test]
    fn live_and_read_only_sources_are_explicit_and_mutually_exclusive() {
        assert!(matches!(
            parse_args(args(&["app", "--live"])),
            Ok(CliAction::Open(DataMode::Live(_)))
        ));
        assert!(parse_args(args(&["app", "--live", "--demo"])).is_err());
        assert!(parse_args(args(&["app", "--live", "--db", r"C:\temp\tokenscope.db"])).is_err());
        assert!(matches!(
            parse_args(args(&["app", "--live", "--check-data"])),
            Ok(CliAction::CheckData(DataMode::Live(_)))
        ));
    }

    #[test]
    fn parses_demo_check_data() {
        assert_eq!(
            parse_args(args(&["app", "--demo", "--check-data"])).unwrap(),
            CliAction::CheckData(DataMode::Demo)
        );
    }

    #[test]
    fn rejects_conflicting_modes_and_relative_database() {
        assert!(parse_args(args(&["app", "--demo", "--db", "C:\\data\\tokenscope.db"])).is_err());
        assert!(parse_args(args(&["app", "--db", "relative.db"])).is_err());
    }

    #[test]
    fn rejects_unknown_and_incomplete_arguments() {
        assert!(parse_args(args(&["app", "--wat"])).is_err());
        assert!(parse_args(args(&["app", "--db"])).is_err());
    }
}
