//! The bot's token, kept in the Keychain by `grove secret`.

use crate::Failure;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

const NAME: &str = "token";

/// What `grove secret get` ends with when there is none.
const NOT_FOUND: i32 = 4;

/// Keeps the token, replacing the one kept.
pub fn store(grove: &Path, token: &str) -> Result<(), Failure> {
    let output = secret(grove, "set", token)?;
    if output.status.success() {
        Ok(())
    } else {
        Err(refused(&output))
    }
}

/// The token kept, or `None` when there is none.
pub fn read(grove: &Path) -> Result<Option<String>, Failure> {
    let output = secret(grove, "get", "")?;
    match output.status.code() {
        Some(0) => Ok(Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())),
        Some(NOT_FOUND) => Ok(None),
        _ => Err(refused(&output)),
    }
}

/// What `grove` says never has the secret in it.
fn refused(output: &Output) -> Failure {
    let said = String::from_utf8_lossy(&output.stderr);
    Failure::Said(format!("the token: {}", said.trim()))
}

fn secret(grove: &Path, step: &str, input: &str) -> Result<Output, Failure> {
    let failed = |source| Failure::Program {
        program: grove.display().to_string(),
        source,
    };
    let mut child = Command::new(grove)
        .args(["secret", step, NAME])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(failed)?;
    if let Some(mut stdin) = child.stdin.take() {
        // `grove` may refuse without reading it, and says why. Dropped here, which ends the input.
        let _ = stdin.write_all(input.as_bytes());
    }
    child.wait_with_output().map_err(failed)
}
