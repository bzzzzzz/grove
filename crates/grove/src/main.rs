use std::process::ExitCode;

fn main() -> ExitCode {
    let code = grove::run(
        std::env::args_os(),
        &mut std::io::stdin(),
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    );
    ExitCode::from(code)
}
