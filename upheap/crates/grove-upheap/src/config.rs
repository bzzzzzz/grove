//! The person's configuration, `~/.config/typed-graph/config.toml`, which `grove serve` and the classifier read too.
//! Here only the `[upheap]` table.

use crate::Failure;
use serde::Deserialize;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, Item, Table, value};

pub const DEFAULT_GRAPH: &str = "~/Documents/Tasks";
pub const DEFAULT_PORT: u16 = 4870;
/// The folder of the graph that the tasks are in, which is the heap every other is under.
pub const DEFAULT_FOLDER: &str = "Tasks";

pub fn path(home: &Path) -> PathBuf {
    home.join(".config/typed-graph/config.toml")
}

/// What is in the file; nothing when there is none. A link that leads nowhere is an error, as its file is only missing.
pub fn read(path: &Path) -> Result<String, Failure> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == io::ErrorKind::NotFound && !path.is_symlink() => Ok(String::new()),
        Err(source) => Err(Failure::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Replaces the file in one step, so nobody reads half of it. One that is a link stays a link.
pub fn write(path: &Path, text: &str) -> Result<(), Failure> {
    let failed = |source| Failure::Io {
        path: path.to_path_buf(),
        source,
    };
    let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let folder = real.parent().unwrap_or(Path::new("/"));
    std::fs::create_dir_all(folder).map_err(failed)?;
    let mut new = tempfile::NamedTempFile::new_in(folder).map_err(failed)?;
    new.write_all(text.as_bytes()).map_err(failed)?;
    if let Ok(old) = std::fs::metadata(&real) {
        new.as_file().set_permissions(old.permissions()).map_err(failed)?;
    }
    new.persist(&real).map_err(|e| failed(e.error))?;
    Ok(())
}

/// Other tables are other programs'. Keys of `[upheap]` that aren't known are ignored, so a newer setup can add one
/// without stopping an older server.
#[derive(Default, Deserialize)]
struct File {
    upheap: Option<Upheap>,
}

#[derive(Deserialize)]
struct Upheap {
    graph: Option<String>,
    folder: Option<String>,
    port: Option<u16>,
}

/// What `serve` and the commands that ask it need of `[upheap]`.
#[derive(Debug, PartialEq, Eq)]
pub struct Served {
    pub graph: PathBuf,
    /// `None` leaves the folder of a graph that has one as it is.
    pub folder: Option<String>,
    pub port: u16,
}

fn parse(text: &str, path: &Path) -> Result<File, Failure> {
    toml::from_str(text).map_err(|source| Failure::Config {
        path: path.to_path_buf(),
        source,
    })
}

/// The graph and the port, with `~/` in the graph taken as `home`.
pub fn read_served(text: &str, path: &Path, home: &Path) -> Result<Served, Failure> {
    let table = parse(text, path)?.upheap.ok_or_else(|| {
        Failure::Said(format!(
            "{}: there is no [upheap]. Run grove upheap setup.",
            path.display()
        ))
    })?;
    let graph = table.graph.ok_or_else(|| {
        Failure::Said(format!(
            "{}: [upheap] has no graph. Run grove upheap setup.",
            path.display()
        ))
    })?;
    if let Some(folder) = &table.folder {
        check_folder(folder)?;
    }
    Ok(Served {
        graph: expand(&graph, home, path)?,
        folder: table.folder,
        port: table.port.unwrap_or(DEFAULT_PORT),
    })
}

/// The port `[upheap]` names, if it does.
pub fn named_port(text: &str, path: &Path) -> Result<Option<u16>, Failure> {
    Ok(parse(text, path)?.upheap.and_then(|table| table.port))
}

/// The folder `[upheap]` names, or the default when it names no graph yet, so that a graph that is in use keeps its own.
pub fn named_folder(text: &str, path: &Path) -> Result<Option<String>, Failure> {
    let table = parse(text, path)?.upheap;
    let is_new = table.as_ref().is_none_or(|table| table.graph.is_none());
    Ok(table
        .and_then(|table| table.folder)
        .or_else(|| is_new.then(|| DEFAULT_FOLDER.to_owned())))
}

/// One folder in the graph's root, by a name a record can have.
pub fn check_folder(folder: &str) -> Result<(), Failure> {
    if graph::is_name(folder) {
        return Ok(());
    }
    Err(Failure::Said(format!(
        "{folder:?} can't name the folder of the tasks: it is one folder in the graph's root, and has none of / \\ : * ? \" < > |"
    )))
}

/// A root is a full path, or starts with `~/`.
pub fn expand(root: &str, home: &Path, path: &Path) -> Result<PathBuf, Failure> {
    let root = Path::new(root);
    let full = match root.strip_prefix("~") {
        Ok(below_home) => home.join(below_home),
        Err(_) => root.to_path_buf(),
    };
    if full.is_absolute() {
        Ok(full)
    } else {
        Err(Failure::ConfigFault {
            path: path.to_path_buf(),
            fault: format!("the graph {root:?} is neither a full path nor one that starts with ~/"),
        })
    }
}

/// The configuration with `graph` in `[upheap]`, and `folder` and `port` too when one is given; the rest as it was.
pub fn with_served(
    text: &str,
    path: &Path,
    graph: &str,
    folder: Option<&str>,
    port: Option<u16>,
) -> Result<String, Failure> {
    let fault = |what: String| Failure::ConfigFault {
        path: path.to_path_buf(),
        fault: what,
    };
    let mut document: DocumentMut = text
        .parse()
        .map_err(|source: toml_edit::TomlError| fault(source.to_string()))?;
    let table = document
        .entry("upheap")
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_mut()
        .ok_or_else(|| fault("upheap is not a table".to_owned()))?;
    table["graph"] = value(graph);
    if let Some(folder) = folder {
        table["folder"] = value(folder);
    }
    // Who sets it up means to use it.
    table.remove("enabled");
    if let Some(port) = port {
        table["port"] = value(i64::from(port));
    }
    Ok(document.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    const HOME: &str = "/home/ann";

    fn served(text: &str) -> Result<Served, Failure> {
        read_served(text, Path::new("config.toml"), Path::new(HOME))
    }

    #[gtest]
    fn the_upheap_table_is_read_and_the_others_are_left_alone() {
        let text = "[classify]\nollama = \"m\"\n[upheap]\ngraph = \"~/Documents/Tasks\"\nfolder = \"My work\"\nport = 4999\nlater = 1\n";

        let served = served(text).expect("read");

        expect_eq!(
            served,
            Served {
                graph: PathBuf::from("/home/ann/Documents/Tasks"),
                folder: Some("My work".to_owned()),
                port: 4999
            }
        );
    }

    #[gtest]
    fn the_port_is_4870_unless_named() {
        let served = served("[upheap]\ngraph = \"/data/Tasks\"\n").expect("read");

        expect_eq!(served.port, 4870);
    }

    #[gtest]
    fn what_is_missing_is_named_with_what_to_run() {
        for (text, what) in [
            ("", "there is no [upheap]"),
            ("[upheap]\nport = 1\n", "[upheap] has no graph"),
        ] {
            let error = served(text).expect_err("refused").to_string();

            expect_that!(error, contains_substring(what));
            expect_that!(error, ends_with("Run grove upheap setup."));
        }
    }

    #[gtest]
    fn a_folder_is_one_name_and_a_graph_in_use_keeps_its_own() {
        let named = |text: &str| named_folder(text, Path::new("c")).expect("read");

        expect_eq!(named(""), Some("Tasks".to_owned()));
        expect_eq!(
            named("[upheap]\ngraph = \"/a\"\nfolder = \"Work\"\n"),
            Some("Work".to_owned())
        );
        expect_eq!(named("[upheap]\ngraph = \"/a\"\n"), None);
        for folder in ["", "a/b", "../a", ".hidden", "a:b"] {
            expect_that!(check_folder(folder).is_err(), eq(true), "{folder:?}");
        }
        expect_that!(
            served("[upheap]\ngraph = \"/a\"\nfolder = \"a/b\"\n").is_err(),
            eq(true)
        );
    }

    #[gtest]
    fn a_relative_graph_is_refused() {
        let error = served("[upheap]\ngraph = \"Tasks\"\n").expect_err("refused");

        expect_that!(
            error.to_string(),
            contains_substring("neither a full path nor one that starts with ~/")
        );
    }

    #[gtest]
    fn setup_adds_the_table_and_keeps_the_comments_and_order() {
        let text = "# mine\n[[graphs]]\nroot = \"~/Life\" # life\n";

        let written =
            with_served(text, Path::new("c"), "~/Documents/Tasks", Some("Tasks"), Some(4871)).expect("written");

        expect_eq!(
            written,
            "# mine\n[[graphs]]\nroot = \"~/Life\" # life\n\n[upheap]\ngraph = \"~/Documents/Tasks\"\nfolder = \"Tasks\"\nport = 4871\n"
        );
    }

    #[gtest]
    fn setup_turns_it_on_again() {
        let written = with_served("[upheap]\nenabled = false\n", Path::new("c"), "/b", None, None).expect("written");

        expect_eq!(written, "[upheap]\ngraph = \"/b\"\n");
    }

    #[gtest]
    fn setup_again_changes_the_graph_and_keeps_the_port_it_is_not_given() {
        let text = "[upheap]\ngraph = \"/a\" # old\nport = 4871\n";

        let written = with_served(text, Path::new("c"), "/b", None, None).expect("written");

        expect_eq!(written, "[upheap]\ngraph = \"/b\"\nport = 4871\n");
    }
}
