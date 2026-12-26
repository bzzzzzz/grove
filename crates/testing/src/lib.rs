//! What the tests share: where a test finds the programs it runs and the repository's files, how it runs them, and a
//! small server in the place of another.
//!
//! Neither path is known when a test is compiled by Bazel, which builds in one folder, runs in another and shares what it
//! built between computers. So they are asked for when the test runs: `tools/bazel/cargo_test.sh` names them, and without
//! it they are where Cargo has them.

mod home;
mod http;
mod leftover;
mod process;
mod secrets;
mod telegram;
mod texts;

pub use home::Home;
pub use http::{Request, answer, read_request};
pub use leftover::{Leftover, is_alive, is_gone_soon, stay_if_leftover};
pub use process::{
    Answer, Killed, Running, expect_says, free_port, free_port_below, git, make_executable, run_with, wait_for,
    wait_until,
};

pub use secrets::{keep_secrets_in, stand_in_security, token_file};
pub use telegram::telegram_message;
pub use texts::{random_words, reordered_pair};

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// The absolute path of a program of this repository, such as `grove`. All that a test may run are in one folder, as
/// `grove` finds its extensions beside itself.
///
/// # Panics
///
/// When the program isn't built. Bazel builds what the test's `programs` name; Cargo builds only those of the test's own
/// crate.
pub fn program(name: &str) -> String {
    let folder = env::var_os("GROVE_TEST_PROGRAMS").map_or_else(cargo_programs, PathBuf::from);
    let program = folder.join(name);
    assert!(
        program.exists(),
        "{} isn't there. Run the test with bazel, or build it first: cargo build --workspace. A Bazel test names it in \
         `programs` of its BUILD.bazel.",
        program.display()
    );
    // Its real path, by which a program knows itself: Bazel's sandbox may be made of links.
    text(&program.canonicalize().expect("it exists"))
}

/// The absolute path of a file or folder of the repository, named from its root.
pub fn repository(path: &str) -> String {
    let root = env::var_os("GROVE_TEST_ROOT").map_or_else(cargo_workspace, PathBuf::from);
    text(&root.join(path))
}

/// Writes a file, and makes the folders it is in.
///
/// # Panics
///
/// When it can't.
pub fn write_file(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
    fs::write(path, content).expect("a file");
}

/// `target/debug`, from the test in `target/debug/deps`.
fn cargo_programs() -> PathBuf {
    let test = env::current_exe().expect("the test's own path");
    let folder = test.parent().and_then(Path::parent).expect("target/debug");
    folder.to_owned()
}

/// The folder with `Cargo.lock`, above the package that `cargo test` runs.
fn cargo_workspace() -> PathBuf {
    let package = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("run by cargo test or bazel test"));
    let root = package.ancestors().find(|folder| folder.join("Cargo.lock").exists());
    root.expect("a folder with Cargo.lock").to_owned()
}

fn text(path: &Path) -> String {
    path.to_str().expect("a path in UTF-8").to_owned()
}
