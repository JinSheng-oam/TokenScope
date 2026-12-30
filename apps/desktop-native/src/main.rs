use std::process::ExitCode;

fn main() -> ExitCode {
    let action = match tokenscope_desktop_native::parse_args(std::env::args_os()) {
        Ok(action) => action,
        Err(message) => {
            eprintln!(
                "参数错误：{message}\n\n{}",
                tokenscope_desktop_native::help_text()
            );
            return ExitCode::from(2);
        }
    };

    match tokenscope_desktop_native::execute_cli(action) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("运行失败：{message}");
            ExitCode::FAILURE
        }
    }
}
