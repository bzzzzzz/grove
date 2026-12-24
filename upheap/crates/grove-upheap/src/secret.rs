//! The owner's token, kept in the Keychain by `grove secret`. The `upheap` command line reads the same item.

use crate::Failure;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const NAME: &str = "token";

/// What stands in for the token kept, for tests only.
const FROM_ENVIRONMENT: &str = "GROVE_UPHEAP_TOKEN";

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

/// The token to serve with and to ask the server with: `GROVE_UPHEAP_TOKEN`, else the one kept; `None` when there is
/// none.
pub fn token() -> Result<Option<String>, Failure> {
    match std::env::var(FROM_ENVIRONMENT) {
        Ok(token) => Ok(Some(token)),
        Err(_) => kept(&grove()?),
    }
}

/// The `grove` that ran this.
pub fn grove() -> Result<PathBuf, Failure> {
    std::env::var_os("GROVE_BIN")
        .map(PathBuf::from)
        .ok_or_else(|| Failure::Said("run this as `grove upheap`: GROVE_BIN is not set".to_owned()))
}

/// The token kept in the Keychain, or `None` when there is none.
pub fn kept(grove: &Path) -> Result<Option<String>, Failure> {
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
