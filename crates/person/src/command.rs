//! How the command of an extension starts and ends, which is the same for each.

use crate::Fault;
use serde_json::Value;
use std::fmt::Display;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Prints what `grove` and its apps are to know of the extension, when they ask with `--describe`, and whether they did.
/// It is no command for a person.
pub fn is_described(describe: impl FnOnce() -> Value) -> bool {
    let is_asked = std::env::args().nth(1).is_some_and(|first| first == "--describe");
    if is_asked {
        println!("{:#}", describe());
    }
    is_asked
}

/// The exit code of what `command` did: 0 done, 1 anything that stopped it, which is told.
pub fn end<E: Display>(command: &str, done: Result<(), E>) -> u8 {
    match done {
        Ok(()) => 0,
        Err(failure) => {
            // Nowhere to report a failure to print the error.
            let _ = writeln!(io::stderr(), "{command}: {failure}");
            1
        }
    }
}

/// Runs the command line of an extension called as `command`, whose `work` reads the arguments, and returns its exit code.
pub async fn run<E: Display>(
    command: &str,
    describe: impl FnOnce() -> Value,
    work: impl AsyncFnOnce() -> Result<(), E>,
) -> u8 {
    if is_described(describe) {
        return 0;
    }
    end(command, work().await)
}

/// The `grove` that ran this; without one, says to run it as `command`.
pub fn grove(command: &str) -> Result<PathBuf, Fault> {
    std::env::var_os("GROVE_BIN")
        .map(PathBuf::from)
        .ok_or_else(|| Fault::Said(format!("run this as {command}: GROVE_BIN is not set")))
}

/// `program`, to be run with what it prints kept, and with a pipe to its standard input when `has_input`.
pub fn piped(program: &Path, has_input: bool) -> Command {
    let mut command = Command::new(program);
    command
        .stdin(if has_input { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}
