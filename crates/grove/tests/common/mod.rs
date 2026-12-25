//! What the tests share.

use std::path::Path;
use std::process::Command;

/// Makes the file a program that can be run. A process of its own writes a copy in its place: a file this process has
/// open for writing is also open in what other tests start meanwhile, and Linux runs no file that is.
pub fn make_executable(path: &Path) {
    let done = Command::new("/bin/sh")
        .args([
            "-c",
            "cp \"$0\" \"$0.new\" && chmod 755 \"$0.new\" && mv \"$0.new\" \"$0\"",
        ])
        .arg(path)
        .status();
    assert!(done.expect("sh runs").success(), "a program");
}
