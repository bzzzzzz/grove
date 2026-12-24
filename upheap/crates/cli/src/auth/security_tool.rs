//! The macOS keychain through `/usr/bin/security`, the system's own command-line tool.
//!
//! A keychain entry lets the program that made it read it without asking, and macOS tells programs apart by their
//! code signature. An entry `upheap` made itself was therefore closed to the next build of `upheap`: every upgrade
//! of an unsigned binary, and every rebuild from source, put a dialog in front of the user, and a command run by a
//! script or an agent waited on it for ever. An entry made by `security` trusts `security`, which is the same
//! program whatever calls it. The cost is that any program running as the user can read the entry the same way,
//! without a dialog; the keychain still keeps it encrypted at rest and away from other users.
//!
//! Only reads: `grove upheap setup` writes the owner's token.

use std::ffi::OsString;
use std::process::{Command, Stdio};

/// What `security` exits with when no entry matches (`errSecItemNotFound`, 25300, modulo 256).
const NOT_FOUND: i32 = 44;

#[derive(Debug, thiserror::Error)]
pub enum SecurityToolError {
    #[error("can't run {program}")]
    Start {
        program: String,
        #[source]
        source: std::io::Error,
    },
    #[error("`security {command}` failed{}: {stderr}", exit_text(*code))]
    Failed {
        command: &'static str,
        code: Option<i32>,
        stderr: String,
    },
}

fn exit_text(code: Option<i32>) -> String {
    code.map(|code| format!(" with exit code {code}")).unwrap_or_default()
}

/// The `security` program, and how to start it.
pub struct SecurityTool {
    program: OsString,
    /// Arguments that go before the tool's own. Empty for the real tool; a test runs a script through `sh`.
    leading: Vec<OsString>,
}

impl SecurityTool {
    /// The system's tool, by its full path, so nothing on `PATH` can stand in for it.
    #[cfg(target_os = "macos")]
    pub fn system() -> Self {
        Self {
            program: "/usr/bin/security".into(),
            leading: Vec::new(),
        }
    }

    /// The secret of the generic password `service` holds for `account`, as the tool prints it: as written when
    /// it's printable text, in hexadecimal otherwise. `None` when there's no such entry.
    pub fn find(&self, service: &str, account: &str) -> Result<Option<String>, SecurityToolError> {
        let output = self.run(
            "find-generic-password",
            &["find-generic-password", "-s", service, "-a", account, "-w"],
        )?;
        Ok(output.map(|stdout| stdout.trim_end_matches('\n').to_owned()))
    }

    /// Runs the tool with `args`. Its standard output, or `None` when it says there's no such entry.
    fn run(&self, command: &'static str, args: &[&str]) -> Result<Option<String>, SecurityToolError> {
        let start = |source| SecurityToolError::Start {
            program: self.program.to_string_lossy().into_owned(),
            source,
        };
        let output = Command::new(&self.program)
            .args(&self.leading)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(start)?;
        match output.status.code() {
            Some(0) => Ok(Some(String::from_utf8_lossy(&output.stdout).into_owned())),
            Some(NOT_FOUND) => Ok(None),
            code => Err(SecurityToolError::Failed {
                command,
                code,
                stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            }),
        }
    }
}

#[cfg(test)]
mod tests;
