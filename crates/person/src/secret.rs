//! The token of an extension, kept by `grove secret`: in the Keychain, on a Mac.

use crate::Fault;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

const NAME: &str = "token";

/// What `grove secret get` ends with when there is none.
const NOT_FOUND: i32 = 4;

/// Keeps the token, replacing the one kept. A failure is told as one of `what`.
pub fn store(grove: &Path, what: &str, token: &str) -> Result<(), Fault> {
    let output = run(grove, "set", token)?;
    if output.status.success() {
        Ok(())
    } else {
        Err(refused(what, &output))
    }
}

/// The token kept, or `None` when there is none. A failure is told as one of `what`.
pub fn read(grove: &Path, what: &str) -> Result<Option<String>, Fault> {
    let output = run(grove, "get", "")?;
    match output.status.code() {
        Some(0) => Ok(Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())),
        Some(NOT_FOUND) => Ok(None),
        _ => Err(refused(what, &output)),
    }
}

/// What `grove` says never has the secret in it.
fn refused(what: &str, output: &Output) -> Fault {
    let said = String::from_utf8_lossy(&output.stderr);
    Fault::Said(format!("{what}: {}", said.trim()))
}

fn run(grove: &Path, step: &str, input: &str) -> Result<Output, Fault> {
    let failed = |source| Fault::program(grove, source);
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
