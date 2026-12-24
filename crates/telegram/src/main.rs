use std::process::ExitCode;

fn main() -> ExitCode {
    ExitCode::from(grove_telegram::run())
}
