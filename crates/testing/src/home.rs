//! A home folder for the programs that a test runs.

use crate::{make_executable, program, write_file};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tempfile::TempDir;

/// Lets a test's own type, which holds a [`Home`] in the named field, be used as that home.
#[macro_export]
macro_rules! is_a_home {
    ($type:ty, $field:tt) => {
        impl ::std::ops::Deref for $type {
            type Target = $crate::Home;

            fn deref(&self) -> &$crate::Home {
                &self.$field
            }
        }
    };
}

const CONFIG: &str = ".config/typed-graph/config.toml";

/// A home that starts with nothing but its `bin`, whose programs are found first. In it is a `launchctl` that refuses, so
/// that no test turns off the service of the person whose computer it runs on; a test that needs one writes its own.
pub struct Home(TempDir);

impl Default for Home {
    fn default() -> Home {
        let home = Home(tempfile::tempdir().expect("a folder"));
        home.program("bin/launchctl", "echo 'a test may not ask launchd' >&2; exit 1");
        home
    }
}

impl Home {
    pub fn folder(&self) -> &Path {
        self.0.path()
    }

    pub fn path(&self, path: &str) -> PathBuf {
        self.folder().join(path)
    }

    pub fn write(&self, path: &str, content: &str) {
        write_file(&self.path(path), content);
    }

    /// The text of a file; of one that isn't there, none.
    pub fn read(&self, path: &str) -> String {
        fs::read_to_string(self.path(path)).unwrap_or_default()
    }

    /// The person's configuration.
    pub fn config(&self) -> String {
        self.read(CONFIG)
    }

    pub fn configure(&self, config: &str) {
        self.write(CONFIG, config);
    }

    /// An empty graph in this folder.
    pub fn graph(&self, path: &str) {
        self.write(&format!("{path}/graph.toml"), "format = \"0.1\"\n");
    }

    /// A program run by `sh`.
    pub fn program(&self, path: &str, body: &str) {
        self.write(path, &format!("#!/bin/sh\n{body}\n"));
        make_executable(&self.path(path));
    }

    /// An extension at `path`, which says this of itself, besides its title `T` and what it is about, `A`; and else does
    /// what `body` says.
    pub fn extension(&self, path: &str, says: &str, body: &str) {
        let about = format!(r#"{{"api": 1, "title": "T", "about": "A", {says}}}"#);
        self.program(
            path,
            &format!("if [ \"$1\" = --describe ]; then echo '{about}'; exit; fi\n{body}"),
        );
    }

    /// `grove` with these arguments, for the person whose home this is.
    pub fn grove(&self, args: &[&str]) -> Command {
        let mut command = Command::new(program("grove"));
        let path = std::env::var("PATH").unwrap_or_default();
        command
            .args(args)
            .env("HOME", self.folder())
            .env("PATH", format!("{}:{path}", self.path("bin").display()))
            .env_remove("GROVE_EXTENSION")
            // What an agent of Upheap's is given, when it runs the tests.
            .env_remove("GROVE_SERVER")
            .env_remove("GROVE_TOKEN")
            .stdin(Stdio::null());
        command
    }
}
