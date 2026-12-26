//! How the command of an extension starts and ends, which is the same for each.

use crate::Fault;
use serde_json::Value;
use std::fmt::Display;
use std::io::{self, Write};
use std::path::PathBuf;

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

/// The `grove` that ran this; without one, says to run it as `command`.
pub fn grove(command: &str) -> Result<PathBuf, Fault> {
    std::env::var_os("GROVE_BIN")
        .map(PathBuf::from)
        .ok_or_else(|| Fault::Said(format!("run this as {command}: GROVE_BIN is not set")))
}
