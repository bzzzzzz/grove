//! What Grove's programs share of the person's computer. It knows no web server, as `grove` uses it too.
//!
//! - [`config`]: the person's configuration, read and changed.
//! - [`secret`]: an extension's token, which `grove secret` keeps.
//! - [`command`]: how the command of an extension starts and ends.

#![forbid(unsafe_code)]

pub mod command;
pub mod config;
pub mod secret;

use std::fs::Permissions;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The version of Grove, which all its programs are released with.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Why something of the person's can't be read or kept.
#[derive(Debug, thiserror::Error)]
pub enum Fault {
    #[error("{0}")]
    Said(String),
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("{path}: {source}")]
    Toml { path: PathBuf, source: toml::de::Error },
    #[error("{path}: {fault}")]
    Config { path: PathBuf, fault: String },
    #[error("cannot run {program}: {source}")]
    Program { program: String, source: io::Error },
}

impl Fault {
    /// For a program that can't be started.
    pub fn program(program: &Path, source: io::Error) -> Fault {
        Fault::Program {
            program: program.display().to_string(),
            source,
        }
    }
}

/// The person's home folder.
pub fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

/// Writes the file in one step, so that nobody reads half of it. Only the person can read it. Its folder is made when
/// it isn't there.
pub fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    replace(path, bytes, None)
}

fn replace(path: &Path, bytes: &[u8], permissions: Option<Permissions>) -> io::Result<()> {
    let folder = path.parent().unwrap_or(Path::new("/"));
    std::fs::create_dir_all(folder)?;
    // Its mode is 0600.
    let mut new = tempfile::NamedTempFile::new_in(folder)?;
    new.write_all(bytes)?;
    if let Some(permissions) = permissions {
        new.as_file().set_permissions(permissions)?;
    }
    new.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;
    use std::os::unix::fs::PermissionsExt;

    #[gtest]
    fn a_file_is_written_whole_and_is_the_persons_alone() {
        let home = tempfile::tempdir().expect("a folder");
        let file = home.path().join("new/state.json");

        write_whole(&file, b"longer").expect("written");
        write_whole(&file, b"[]").expect("written again");

        expect_eq!(std::fs::read(&file).expect("a file"), b"[]");
        let mode = file.metadata().expect("a file").permissions().mode();
        expect_eq!(mode & 0o777, 0o600);
        expect_eq!(std::fs::read_dir(home.path().join("new")).expect("a folder").count(), 1);
    }
}
