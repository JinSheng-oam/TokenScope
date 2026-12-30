use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Instant;

slint::include_modules!();

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataMode {
    Demo,
    ReadOnly(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    Help,
    CheckData(DataMode),
    Open(DataMode),
}

pub fn parse_args(args: impl IntoIterator<Item = OsString>) -> Result<CliAction, String> {
    let mut args = args.into_iter();
    let _program = args.next();
    let mut demo = false;
    let mut check_data = false;
    let mut db: Option<PathBuf> = None;
    let mut pending = args.peekable();

    while let Some(arg) = pending.next() {
        let text = arg
            .to_str()
            .ok_or_else(|| "参数必须是有效的 Unicode 文本".to_owned())?;
        match text {
            "--help" | "-h" => return Ok(CliAction::Help),
            "--demo" => demo = true,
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

    if demo && db.is_some() {
        return Err("--demo 与 --db 互斥".to_owned());
    }

    let mode = if let Some(path) = db {
        DataMode::ReadOnly(path)
    } else {
        DataMode::Demo
    };

    Ok(if check_data {
        CliAction::CheckData(mode)
    } else {
        CliAction::Open(mode)
    })
}

pub fn help_text() -> &'static str {
    "TokenScope 原生总览试点\n\n用法：\n  tokenscope-desktop-native [--demo]\n  tokenscope-desktop-native --db <绝对路径>\n  tokenscope-desktop-native [--demo|--db <绝对路径>] --check-data\n\n选项：\n  --demo        使用离线合成数据（默认）\n  --db <路径>   以只读方式打开指定 SQLite 数据库\n  --check-data  不创建窗口，仅校验并输出摘要\n  --help        显示本帮助\n"
}

pub fn execute_cli(action: CliAction) -> Result<(), String> {
    match action {
        CliAction::Help => {
            print!("{}", help_text());
            Ok(())
        }
        CliAction::CheckData(mode) => {
            let started = Instant::now();
            let (mode_label, rows, checksum) = match mode {
                DataMode::Demo => ("demo", 0_u64, "empty"),
                DataMode::ReadOnly(path) => {
                    if !path.is_file() {
                        return Err("指定的数据库文件不存在或不是普通文件".to_owned());
                    }
                    ("read-only", 0_u64, "empty")
                }
            };
            println!(
                "mode={mode_label} elapsed_ms={} rows={rows} checksum={checksum}",
                started.elapsed().as_millis()
            );
            Ok(())
        }
        CliAction::Open(_) => {
            let window = AppWindow::new().map_err(|err| err.to_string())?;
            window.run().map_err(|err| err.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
