//! Which extensions may use a graph: those its entry in the configuration allows.
//!
//! `grove` tells an extension who it is in `GROVE_EXTENSION`, after the ones that led to it, and refuses a graph unless
//! all of them are allowed there. It only ever adds to what it was given, so an extension can't get rid of one by
//! calling another through `grove`. This stops mistakes, not a program that means harm: it could read the files itself.

use crate::Failure;
use crate::config::{self, Config, Served};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub const VARIABLE: &str = "GROVE_EXTENSION";

/// The extensions that led to this run of `grove`, the first first. None when a person ran it.
#[derive(Clone, Default)]
pub struct Chain(Vec<String>);

impl Chain {
    /// The chain this `grove` was given. One that is set but empty is an extension without a name, which no list allows.
    pub fn given() -> Chain {
        let given = std::env::var_os(VARIABLE);
        Chain(given.map_or_else(Vec::new, |given| {
            given.to_string_lossy().split(',').map(str::to_owned).collect()
        }))
    }

    pub fn then(&self, name: &str) -> Chain {
        Chain(self.0.iter().cloned().chain([name.to_owned()]).collect())
    }

    /// The extension that ran this `grove`.
    pub fn last(&self) -> Option<&str> {
        self.0.last().map(String::as_str)
    }

    pub fn as_variable(&self) -> String {
        self.0.join(",")
    }
}

/// Refuses the graph at `root` unless it allows all in the chain. The configuration is read only when there is a chain,
/// and one that can't be read allows nothing.
pub fn check(home: &Path, root: &Path, chain: &Chain) -> Result<(), Failure> {
    if chain.0.is_empty() {
        return Ok(());
    }
    match find_refusal(&Config::read(home)?.graphs, root, chain) {
        None => Ok(()),
        Some((graph, name)) => Err(Failure::Denied {
            code: "not_allowed",
            message: format!(
                "{} doesn't allow the extension {name:?}: it isn't in the graph's allow in {}",
                graph.root.display(),
                config::path(home).display()
            ),
        }),
    }
}

/// The entry that doesn't allow one of the chain to use the graph at `root`, and which.
pub fn find_refusal<'a>(graphs: &'a [Served], root: &Path, chain: &'a Chain) -> Option<(&'a Served, &'a str)> {
    find_entries(graphs, root).into_iter().find_map(|graph| {
        let allow = graph.allow.as_ref()?;
        let refused = chain.0.iter().find(|name| !allow.contains(name))?;
        Some((graph, refused.as_str()))
    })
}

/// The entries whose rules hold for the graph at `root`.
///
/// They are those of the graph itself, all of them when it is named twice; without one, of the nearest folder above
/// that is named, whose files these are; and those of the graphs inside it, which would be read with it.
pub fn find_entries<'a>(graphs: &'a [Served], root: &Path) -> Vec<&'a Served> {
    let above = folders(root);
    let entries: Vec<_> = graphs.iter().map(|graph| (folders(&graph.root), graph)).collect();
    let nearest = above
        .iter()
        .find(|folder| entries.iter().any(|(entry, _)| entry[0] == **folder));
    entries
        .iter()
        .filter(|(entry, _)| entry.contains(&above[0]) || Some(&entry[0]) == nearest)
        .map(|(_, graph)| *graph)
        .collect()
}

/// A folder, told by its device and number and not by its path, as macOS has several for one. With them comes the rest
/// of the path when it isn't there yet.
#[derive(PartialEq, Eq)]
pub struct Folder(Option<(u64, u64)>, PathBuf);

/// The folder at the path, never missing, and those it is in, the nearest first.
fn folders(path: &Path) -> Vec<Folder> {
    real_path(path).ancestors().map(find_folder).collect()
}

/// The folder at the path.
pub fn folder(path: &Path) -> Folder {
    find_folder(&real_path(path))
}

fn find_folder(real: &Path) -> Folder {
    for there in real.ancestors() {
        if let Ok(found) = there.metadata() {
            let rest = real.strip_prefix(there).unwrap_or(real);
            return Folder(Some((found.dev(), found.ino())), rest.to_path_buf());
        }
    }
    Folder(None, real.to_path_buf())
}

/// The path with its links followed, as far as it is there: a graph may be about to be made.
pub fn real_path(path: &Path) -> PathBuf {
    if let Ok(real) = path.canonicalize() {
        return real;
    }
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    match (full.parent(), full.file_name()) {
        (Some(parent), Some(name)) => real_path(parent).join(name),
        _ => full,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    fn refused(config: &str, root: &str, chain: &str) -> Option<String> {
        let config = Config::parse(config, Path::new("/no/home")).expect("a configuration");
        let chain = Chain(chain.split(',').map(str::to_owned).collect());
        find_refusal(&config.graphs, Path::new(root), &chain).map(|(_, name)| name.to_owned())
    }

    #[gtest]
    fn all_in_the_chain_must_be_allowed() {
        let config = "[[graphs]]\nroot = \"/no/Papers\"\nallow = [\"classify\", \"browse\"]\n";

        expect_that!(refused(config, "/no/Papers", "classify"), none());
        expect_that!(refused(config, "/no/Papers", "telegram,classify"), some(eq("telegram")));
        expect_that!(refused(config, "/no/Papers", ""), some(eq("")));
        expect_that!(refused(config, "/no/Other", "telegram"), none());
    }

    #[gtest]
    fn no_list_is_any_and_an_empty_one_is_none() {
        expect_that!(refused("[[graphs]]\nroot = \"/no/a\"\n", "/no/a", "x"), none());
        expect_that!(
            refused("[[graphs]]\nroot = \"/no/a\"\nallow = []\n", "/no/a", "x"),
            some(eq("x"))
        );
    }

    #[gtest]
    fn a_graph_named_twice_needs_both_to_allow() {
        let config = "[[graphs]]\nroot = \"/no/a\"\n[[graphs]]\nroot = \"/no/a/\"\nallow = [\"y\"]\n";

        expect_that!(refused(config, "/no/a", "x"), some(eq("x")));
        expect_that!(refused(config, "/no/a", "y"), none());
    }

    #[gtest]
    fn a_folder_in_a_graph_or_around_one_is_no_way_past_it() {
        let config = "[[graphs]]\nroot = \"/no/a\"\nallow = [\"y\"]\n[[graphs]]\nroot = \"/no/a/own\"\n";

        expect_that!(refused(config, "/no/a/sub", "x"), some(eq("x")));
        expect_that!(refused(config, "/no", "x"), some(eq("x")));
        expect_that!(refused(config, "/no/a/own", "x"), none());
        expect_that!(refused(config, "/no/ab", "x"), none());
    }
}
