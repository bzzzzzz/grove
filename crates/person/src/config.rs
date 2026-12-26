//! The person's configuration, `~/.config/typed-graph/config.toml`, which `grove` and the extensions read. What is in a
//! table of it is for the program whose table it is.

use crate::Fault;
use serde::de::DeserializeOwned;
use std::io;
use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, Item, Table};

pub fn path(home: &Path) -> PathBuf {
    home.join(".config/typed-graph/config.toml")
}

/// What is in the file; nothing when there is none. A link that leads nowhere is an error, as its file is only missing.
pub fn read(path: &Path) -> Result<String, Fault> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == io::ErrorKind::NotFound && !path.is_symlink() => Ok(String::new()),
        Err(source) => Err(Fault::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Replaces the file in one step, so nobody reads half of it. One that is a link stays a link, and a file that others
/// may read stays one.
pub fn write(path: &Path, text: &str) -> Result<(), Fault> {
    let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let permissions = std::fs::metadata(&real).ok().map(|old| old.permissions());
    crate::replace(&real, text.as_bytes(), permissions).map_err(|source| Fault::Io {
        path: path.to_path_buf(),
        source,
    })
}

/// What a program needs of the text of the file at `path`.
pub fn parse<T: DeserializeOwned>(text: &str, path: &Path) -> Result<T, Fault> {
    toml::from_str(text).map_err(|source| Fault::Toml {
        path: path.to_path_buf(),
        source,
    })
}

/// The text of the file at `path` with the extension's table `name` changed, and turned on: who sets it up means to use
/// it. The table is made when there is none, and the rest is as it was, with its comments and order.
pub fn set_up(text: &str, path: &Path, name: &str, change: impl FnOnce(&mut Table)) -> Result<String, Fault> {
    let fault = |fault| Fault::Config {
        path: path.to_path_buf(),
        fault,
    };
    let mut document: DocumentMut = text
        .parse()
        .map_err(|source: toml_edit::TomlError| fault(source.to_string()))?;
    let table = document
        .entry(name)
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_mut()
        .ok_or_else(|| fault(format!("{name} is not a table")))?;
    change(table);
    table.remove("enabled");
    Ok(document.to_string())
}

/// The folder that the file at `path` names as `what`: a full path, or one that starts with `~/`.
pub fn expand(what: &str, folder: &str, home: &Path, path: &Path) -> Result<PathBuf, Fault> {
    let folder = Path::new(folder);
    let full = match folder.strip_prefix("~") {
        Ok(below_home) => home.join(below_home),
        Err(_) => folder.to_path_buf(),
    };
    if full.is_absolute() {
        Ok(full)
    } else {
        Err(Fault::Config {
            path: path.to_path_buf(),
            fault: format!("the {what} {folder:?} is neither a full path nor one that starts with ~/"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[gtest]
    fn a_missing_file_says_nothing_and_a_link_to_none_is_an_error() {
        let home = tempfile::tempdir().expect("a folder");
        let (missing, link) = (home.path().join("missing.toml"), home.path().join("link.toml"));
        symlink(&missing, &link).expect("a link");

        expect_that!(read(&missing), ok(eq("")));
        expect_that!(read(&link).is_err(), eq(true));
    }

    #[gtest]
    fn a_link_stays_one_and_the_file_keeps_its_mode() {
        let home = tempfile::tempdir().expect("a folder");
        let (real, link) = (home.path().join("real.toml"), home.path().join("link.toml"));
        std::fs::write(&real, "a = 1\n").expect("a file");
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o644)).expect("a mode");
        symlink(&real, &link).expect("a link");

        write(&link, "a = 2\n").expect("written");

        expect_that!(link.is_symlink(), eq(true));
        expect_eq!(std::fs::read_to_string(&real).expect("a file"), "a = 2\n");
        let mode = real.metadata().expect("a file").permissions().mode();
        expect_eq!(mode & 0o777, 0o644);
    }

    #[gtest]
    fn what_is_no_table_is_left_alone() {
        let refused = set_up("telegram = 1\n", Path::new("c.toml"), "telegram", |_| ()).expect_err("refused");

        expect_eq!(refused.to_string(), "c.toml: telegram is not a table");
    }

    #[gtest]
    fn a_folder_is_under_home_or_a_full_path() {
        let expand = |folder| expand("graph", folder, Path::new("/home/ann"), Path::new("c.toml"));

        expect_that!(expand("~/Life"), ok(eq(Path::new("/home/ann/Life"))));
        expect_that!(expand("/data/Life"), ok(eq(Path::new("/data/Life"))));
        expect_eq!(
            expand("Life").expect_err("refused").to_string(),
            "c.toml: the graph \"Life\" is neither a full path nor one that starts with ~/"
        );
    }
}
