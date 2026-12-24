//! The secret `url` shows who it is by, which `grove secret` keeps in the Keychain. The server makes it, so the person
//! has nothing to set up.

use crate::{Failure, io_error};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

const NAME: &str = "token";

/// What `grove secret get` ends with when there is none.
const NOT_FOUND: i32 = 4;

/// The secret kept, or `None` when there is none. An empty one is none, as anyone could show it.
pub fn read(grove: &Path) -> Result<Option<String>, Failure> {
    let output = run(grove, "get", "")?;
    match output.status.code() {
        Some(0) => {
            let secret = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            Ok(Some(secret).filter(|secret| !secret.is_empty()))
        }
        Some(NOT_FOUND) => Ok(None),
        _ => Err(refused(&output)),
    }
}

/// The secret kept, or a new one that is kept from now on.
pub fn read_or_make(grove: &Path) -> Result<String, Failure> {
    if let Some(secret) = read(grove)? {
        return Ok(secret);
    }
    let secret = grove_local::random_secret();
    let output = run(grove, "set", &secret)?;
    if output.status.success() {
        Ok(secret)
    } else {
        Err(refused(&output))
    }
}

/// What `grove` says never has the secret in it.
fn refused(output: &Output) -> Failure {
    let said = String::from_utf8_lossy(&output.stderr);
    Failure::Page(format!("the page's secret: {}", said.trim()))
}

fn run(grove: &Path, step: &str, input: &str) -> Result<Output, Failure> {
    let mut child = Command::new(grove)
        .args(["secret", step, NAME])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(io_error(grove))?;
    if let Some(mut stdin) = child.stdin.take() {
        // `grove` may refuse without reading it, and says why. Dropped here, which ends the input.
        let _ = stdin.write_all(input.as_bytes());
    }
    child.wait_with_output().map_err(io_error(grove))
}
