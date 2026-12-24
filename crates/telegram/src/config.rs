//! The person's configuration, `~/.config/typed-graph/config.toml`, which `grove serve` and the classifier read too.
//! Here only the `[telegram]` table and the roots of `[[graphs]]`.

use crate::Failure;
use serde::Deserialize;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use toml_edit::{Array, DocumentMut, Item, Table, value};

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

/// Other tables are other programs'. Keys of `[telegram]` that aren't known are ignored, so a newer setup can add one
/// without stopping an older bot.
#[derive(Default, Deserialize)]
struct File {
    telegram: Option<Telegram>,
    #[serde(default)]
    graphs: Vec<Graph>,
}

#[derive(Deserialize)]
struct Telegram {
    owner: Option<i64>,
    graphs: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct Graph {
    /// None for one on another computer, which the bot can't save to.
    root: Option<String>,
}

fn parse(text: &str, path: &Path) -> Result<File, Failure> {
    toml::from_str(text).map_err(|source| Failure::Config {
        path: path.to_path_buf(),
        source,
    })
}

/// What `serve` needs of `[telegram]`.
#[derive(Debug)]
pub struct Bot {
    pub owner: i64,
    /// The roots, in order, as named in the configuration. The first is where things go.
    pub graphs: Vec<PathBuf>,
}

impl Bot {
    /// The first graph's folder.
    pub fn graph(&self) -> &Path {
        &self.graphs[0]
    }

    /// The first graph's name: its folder's.
    pub fn graph_name(&self) -> String {
        name(self.graph())
    }
}

/// The name of the graph at a root: its folder's.
pub fn name(root: &Path) -> String {
    root.file_name().map_or_else(
        || root.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// The bot's owner and graphs, with `~/` in a root taken as `home`.
pub fn read_bot(text: &str, path: &Path, home: &Path) -> Result<Bot, Failure> {
    let missing = |what: &str| {
        Failure::Said(format!(
            "{}: [telegram] has no {what}. Run grove telegram setup.",
            path.display()
        ))
    };
    let table = parse(text, path)?.telegram.ok_or_else(|| {
        Failure::Said(format!(
            "{}: there is no [telegram]. Run grove telegram setup.",
            path.display()
        ))
    })?;
    let owner = table.owner.ok_or_else(|| missing("owner"))?;
    let roots = table
        .graphs
        .filter(|roots| !roots.is_empty())
        .ok_or_else(|| missing("graphs"))?;
    let graphs = roots
        .iter()
        .map(|root| expand(root, home, path))
        .collect::<Result<_, _>>()?;
    Ok(Bot { owner, graphs })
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
            fault: format!("the root {root:?} is neither a full path nor one that starts with ~/"),
        })
    }
}

/// What setup needs: whether `[telegram].graphs` is named, and the roots of `[[graphs]]` to choose from.
pub struct Named {
    pub graphs: Option<Vec<String>>,
    pub choices: Vec<String>,
}

pub fn read_named(text: &str, path: &Path) -> Result<Named, Failure> {
    let file = parse(text, path)?;
    Ok(Named {
        graphs: file
            .telegram
            .and_then(|table| table.graphs)
            .filter(|roots| !roots.is_empty()),
        choices: file.graphs.into_iter().filter_map(|graph| graph.root).collect(),
    })
}

/// The configuration with `owner` in `[telegram]`, and `graphs` too when one is given; the rest as it was.
pub fn claim(text: &str, path: &Path, owner: i64, graph: Option<&str>) -> Result<String, Failure> {
    let mut document: DocumentMut = text
        .parse()
        .map_err(|source: toml_edit::TomlError| Failure::ConfigFault {
            path: path.to_path_buf(),
            fault: source.to_string(),
        })?;
    let fault = |what: &str| Failure::ConfigFault {
        path: path.to_path_buf(),
        fault: format!("{what} is not a table"),
    };
    let table = document
        .entry("telegram")
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_mut()
        .ok_or_else(|| fault("telegram"))?;
    let mut claimed = toml_edit::Value::from(owner);
    // The comment on the old one stays.
    if let Some(old) = table.get("owner").and_then(Item::as_value) {
        claimed.decor_mut().clone_from(old.decor());
    }
    table["owner"] = Item::Value(claimed);
    // Who sets it up means to use it.
    table.remove("enabled");
    if let Some(graph) = graph {
        table["graphs"] = value(Array::from_iter([graph]));
    }
    Ok(document.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    const HOME: &str = "/home/ann";

    fn bot(text: &str) -> Result<Bot, Failure> {
        read_bot(text, Path::new("config.toml"), Path::new(HOME))
    }

    #[gtest]
    fn the_telegram_table_is_read_and_the_others_are_left_alone() {
        let text = "[classify]\nollama = \"m\"\n[[graphs]]\nroot = \"~/Life\"\n[telegram]\nowner = 5\ngraphs = [\"~/Life\", \"/data/Other\"]\n";

        let bot = bot(text).expect("a bot");

        expect_eq!(bot.owner, 5);
        expect_eq!(
            bot.graphs,
            [PathBuf::from("/home/ann/Life"), PathBuf::from("/data/Other")]
        );
        expect_eq!(bot.graph_name(), "Life");
    }

    #[gtest]
    fn a_graph_on_another_computer_is_no_choice() {
        let text = "[[graphs]]\nserver = \"home\"\nname = \"Life\"\n[[graphs]]\nroot = \"~/Notes\"\n";

        let named = read_named(text, Path::new("c")).expect("read");

        expect_eq!(named.choices, ["~/Notes"]);
    }

    #[gtest]
    fn an_unknown_key_is_ignored() {
        let bot = bot("[telegram]\nowner = 5\ngraphs = [\"/a\"]\nlater = 6\n").expect("read");

        expect_eq!(bot.owner, 5);
    }

    #[gtest]
    fn a_relative_root_is_refused() {
        let error = bot("[telegram]\nowner = 5\ngraphs = [\"Life\"]\n").expect_err("refused");

        expect_that!(
            error.to_string(),
            contains_substring("neither a full path nor one that starts with ~/")
        );
    }

    #[gtest]
    fn what_is_missing_is_named_with_what_to_run() {
        for (text, what) in [
            ("", "there is no [telegram]"),
            ("[telegram]\ngraphs = [\"/a\"]\n", "no owner"),
            ("[telegram]\nowner = 5\n", "no graphs"),
        ] {
            let error = bot(text).expect_err("refused").to_string();

            expect_that!(error, contains_substring(what));
            expect_that!(error, ends_with("Run grove telegram setup."));
        }
    }

    #[gtest]
    fn claiming_keeps_the_comments_and_order_and_adds_the_table() {
        let text = "# mine\n[[graphs]]\nroot = \"~/Life\" # life\n";

        let claimed = claim(text, Path::new("c"), 5, Some("~/Life")).expect("claimed");

        expect_eq!(
            claimed,
            "# mine\n[[graphs]]\nroot = \"~/Life\" # life\n\n[telegram]\nowner = 5\ngraphs = [\"~/Life\"]\n"
        );
    }

    #[gtest]
    fn claiming_turns_the_bot_on_again() {
        let text = "[telegram]\nenabled = false\nowner = 5\ngraphs = [\"/a\"]\n";

        let claimed = claim(text, Path::new("c"), 5, None).expect("claimed");

        expect_eq!(claimed, "[telegram]\nowner = 5\ngraphs = [\"/a\"]\n");
    }

    #[gtest]
    fn claiming_again_replaces_the_owner_and_keeps_the_graphs() {
        let text = "[telegram]\nowner = 5 # old\ngraphs = [\"/a\", \"/b\"]\n";

        let claimed = claim(text, Path::new("c"), 9, None).expect("claimed");

        expect_eq!(claimed, "[telegram]\nowner = 9 # old\ngraphs = [\"/a\", \"/b\"]\n");
    }
}
