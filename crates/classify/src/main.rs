use std::process::ExitCode;

fn main() -> ExitCode {
    ExitCode::from(grove_classify::run())
}
