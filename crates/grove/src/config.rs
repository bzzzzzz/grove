//! The person's configuration, `~/.config/typed-graph/config.toml`: their graphs, and a table for each extension that
//! has settings.
//!
//! It is outside any graph, whose folder may be a copy of somebody else's: what runs on the person's computer is theirs
//! to say. What is in an extension's table is the extension's, but for `enabled`.

use grove_elsewhere::{SHARE, name};
pub use grove_person::config::path;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use toml_edit::{Array, DocumentMut, Item, Table, TableLike, Value, value};

/// What to put in the configuration.
const EXAMPLE: &str = "[[graphs]]\nroot = \"~/Projects/crafts\"\nextensions = [\"classify\"]";

pub struct Config {
    /// Those on this computer.
    pub graphs: Vec<Served>,
    /// Those on another, which `grove-remote` reaches.
    pub elsewhere: Vec<Elsewhere>,
    muted: Vec<String>,
    /// The whole file, for the extensions' tables.
    tables: toml::Table,
}

/// A graph, the extensions to run when it changes, and those that may use it.
pub struct Served {
    pub root: PathBuf,
    /// Which of the `[[graphs]]` it is, as those elsewhere are among them.
    pub place: usize,
    /// None when the graph is named only for its own settings, such as its agent.
    pub extensions: Vec<String>,
    /// Any may use it when there is no such list.
    pub allow: Option<Vec<String>>,
    /// Any may read it when this isn't said.
    pub models: Option<Models>,
    /// The agents that Upheap's workers run may read it, from other computers.
    pub workers: bool,
}

/// A graph on another computer: the server's name in `[remote.servers]`, and the graph's name there.
#[derive(Clone, PartialEq, Eq)]
pub struct Elsewhere {
    pub server: String,
    pub name: String,
}

impl Elsewhere {
    /// What stands for its folder, and what `--graph` takes.
    pub fn root(&self) -> String {
        name::graph_root(&self.server, &self.name)
    }
}

/// An entry of `[[graphs]]` as it is written: with a `root`, or with a `server` and a `name`.
#[derive(Deserialize)]
struct Entry {
    root: Option<PathBuf>,
    server: Option<String>,
    name: Option<String>,
    #[serde(default)]
    extensions: Vec<String>,
    allow: Option<Vec<String>>,
    models: Option<Models>,
    #[serde(default)]
    workers: bool,
}

/// Which models may read a graph. Anything else said here is an error, so a misspelt one isn't taken for any.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Models {
    /// Only those that run on this computer.
    Local,
}

#[derive(Default, Deserialize)]
struct File {
    #[serde(default)]
    graphs: Vec<Entry>,
    #[serde(default)]
    notices: Notices,
}

#[derive(Default, Deserialize)]
struct Notices {
    #[serde(default)]
    muted: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("{path}: {source}")]
    Toml { path: PathBuf, source: toml::de::Error },
    #[error("{path}: {source}")]
    Edit {
        path: PathBuf,
        source: toml_edit::TomlError,
    },
    #[error("{path}: {what} isn't written as it is expected; change it by hand")]
    Shape { path: PathBuf, what: String },
    #[error("{path}: {fault}")]
    Key { path: PathBuf, fault: String },
    #[error("no graphs to serve. Name them in {path}, for example:\n\n{EXAMPLE}")]
    NoGraphs { path: PathBuf },
    #[error("{path}: the root {root:?} is neither a full path nor one that starts with ~/")]
    Root { path: PathBuf, root: PathBuf },
    #[error(transparent)]
    Written(#[from] grove_person::Fault),
}

/// What is in the file; nothing when there is none.
pub fn read_text(home: &Path) -> Result<String, ConfigError> {
    Ok(read_file(home)?.unwrap_or_default())
}

/// What is in the file, or `None` when there is none. A link that leads nowhere is an error: the file it stood for may
/// have said who may use a graph.
pub fn read_file(home: &Path) -> Result<Option<String>, ConfigError> {
    let path = path(home);
    let is_dangling = |path: &Path| path.is_symlink() && !path.exists();
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound && !path.ancestors().any(is_dangling) => Ok(None),
        Err(source) => Err(ConfigError::Io { path, source }),
    }
}

/// The keys of a graph's entry that are `grove`'s. Any other is an extension's table.
const GRAPH_KEYS: [&str; 7] = ["root", "server", "name", "extensions", "allow", "models", "workers"];

/// The keys of the entry of a graph elsewhere. What else is to be said of it is said where it is, and here would promise
/// what nobody does.
const ELSEWHERE_KEYS: [&str; 2] = ["server", "name"];

/// The keys that say who may use a graph. Out of place they would say nothing, and leave it open.
const RULES: [&str; 3] = ["allow", "models", "workers"];

/// The keys that only a graph's entry has. In a table of its own it would be the entry of no graph.
const GRAPH_ONLY: [&str; 3] = ["root", "ask", "classify"];

/// The keys that name an agent, and the tables they may be in outside a graph's entry.
const AGENT_KEYS: [&str; 2] = ["agent", "ollama"];
const AGENT_TABLES: [&str; 2] = ["ask", "classify"];

/// What is misspelt or out of place, when it could be a rule about a graph that isn't followed, or an agent of its own
/// in whose place the one for all would be asked.
fn find_misplaced(tables: &toml::Table) -> Option<String> {
    let find_rule = |table: &toml::Table| RULES.into_iter().find(|rule| table.contains_key(*rule));
    let belongs = |rule: &str, place: &str| format!("{rule} belongs right under a [[graphs]], not {place}");
    if let Some(rule) = find_rule(tables) {
        return Some(belongs(rule, "outside one"));
    }
    for (name, value) in tables {
        match value {
            toml::Value::Table(table) => {
                if let Some(rule) = find_rule(table) {
                    return Some(belongs(rule, &format!("in [{name}]")));
                }
                if let Some(key) = GRAPH_ONLY.into_iter().find(|key| table.contains_key(*key)) {
                    return Some(format!(
                        "[{name}] has {key}, as a graph's entry does, which is written [[graphs]]"
                    ));
                }
                let agent = AGENT_KEYS.into_iter().find(|key| table.contains_key(*key));
                if let (Some(key), false) = (agent, AGENT_TABLES.contains(&name.as_str())) {
                    return Some(format!("{key} belongs in [ask] or a graph's ask, not in [{name}]"));
                }
            }
            toml::Value::Array(values) if name != "graphs" && values.iter().any(toml::Value::is_table) => {
                return Some(format!("[[{name}]] isn't known; the graphs are [[graphs]]"));
            }
            _ => {}
        }
    }
    let graphs = tables.get("graphs").and_then(toml::Value::as_array);
    for entry in graphs.into_iter().flatten().filter_map(toml::Value::as_table) {
        let is_elsewhere = entry.contains_key("server");
        if let Some(key) = entry
            .keys()
            .find(|key| is_elsewhere && !ELSEWHERE_KEYS.contains(&key.as_str()))
        {
            return Some(format!(
                "a graph with a server has only server and name: {key} is said where the graph is"
            ));
        }
        if !is_elsewhere && entry.contains_key("name") {
            return Some("name belongs to a graph with a server; one here has the name of its folder".to_owned());
        }
    }
    for (key, value) in graphs.into_iter().flatten().filter_map(toml::Value::as_table).flatten() {
        match value {
            _ if GRAPH_KEYS.contains(&key.as_str()) => {}
            toml::Value::Table(table) => {
                if let Some(rule) = find_rule(table) {
                    return Some(belongs(rule, &format!("in its {key}")));
                }
            }
            _ => return Some(format!("{key} isn't a key of [[graphs]]")),
        }
    }
    None
}

impl Config {
    pub fn read(home: &Path) -> Result<Config, ConfigError> {
        Config::parse(&read_text(home)?, home)
    }

    pub fn parse(text: &str, home: &Path) -> Result<Config, ConfigError> {
        let path = path(home);
        let toml = |source| ConfigError::Toml {
            path: path.clone(),
            source,
        };
        let file: File = toml::from_str(text).map_err(toml)?;
        let tables: toml::Table = toml::from_str(text).map_err(toml)?;
        if let Some(fault) = find_misplaced(&tables) {
            return Err(ConfigError::Key { path, fault });
        }
        let (mut graphs, mut elsewhere) = (Vec::new(), Vec::new());
        for (place, entry) in file.graphs.into_iter().enumerate() {
            let mut root = match (entry.root, entry.server, entry.name) {
                (Some(root), ..) => root,
                (None, Some(server), Some(name)) => {
                    let is_plain = !name.is_empty() && !name.contains(|c: char| c == '/' || c.is_control());
                    if !name::is_name(&server) || !is_plain {
                        let fault =
                            format!("{server:?} and {name:?} aren't the names of a server and of a graph there");
                        return Err(ConfigError::Key { path, fault });
                    }
                    elsewhere.push(Elsewhere { server, name });
                    continue;
                }
                _ => {
                    let fault = "an entry of [[graphs]] has a root, or a server and a name".to_owned();
                    return Err(ConfigError::Key { path, fault });
                }
            };
            if let Ok(below_home) = root.strip_prefix("~") {
                root = home.join(below_home);
            }
            if !root.is_absolute() {
                return Err(ConfigError::Root { path, root });
            }
            if entry.workers {
                let lacks_share = |allow: &Vec<String>| !allow.iter().any(|name| name == SHARE);
                let against = if entry.models.is_some() {
                    Some("models = \"local\": their agents aren't models of this computer")
                } else if entry.allow.as_ref().is_some_and(lacks_share) {
                    Some("an allow without \"share\", through which they read it")
                } else {
                    None
                };
                if let Some(against) = against {
                    let fault = format!("{} has workers = true, and {against}", root.display());
                    return Err(ConfigError::Key { path, fault });
                }
            }
            graphs.push(Served {
                root,
                place,
                extensions: entry.extensions,
                allow: entry.allow,
                models: entry.models,
                workers: entry.workers,
            });
        }
        Ok(Config {
            graphs,
            elsewhere,
            muted: file.notices.muted,
            tables,
        })
    }

    /// The table of that name. Whether it is an extension's shows by there being such an extension.
    pub fn table(&self, name: &str) -> Option<&toml::Table> {
        self.tables.get(name)?.as_table()
    }

    /// The entry of the graph, with all that is in it.
    pub fn entry(&self, graph: &Served) -> Option<&toml::Value> {
        self.tables.get("graphs")?.as_array()?.get(graph.place)
    }

    /// Whether the table of that name is there, without `enabled = false`.
    pub fn has_on(&self, name: &str) -> bool {
        self.table(name)
            .is_some_and(|table| table.get("enabled").and_then(toml::Value::as_bool) != Some(false))
    }

    pub fn is_muted(&self, name: &str) -> bool {
        self.muted.iter().any(|muted| muted == name)
    }

    /// The model that Ollama runs on this computer for searching by meaning, when one is named.
    pub fn search_model(&self) -> Option<&str> {
        self.has_on("search")
            .then(|| self.table("search")?.get("model")?.as_str())
            .flatten()
    }

    /// The names of the tables that are on and aren't `grove`'s own, which should be extensions'.
    pub fn tables_on(&self) -> impl Iterator<Item = &str> {
        let names = self.tables.keys().map(String::as_str);
        names.filter(|name| self.has_on(name) && !["notices", "ask", "search"].contains(name))
    }

    /// The names that may be extensions': of the tables, and in the graphs' lists.
    pub fn names(&self) -> BTreeSet<&str> {
        let tables = self
            .tables
            .iter()
            .filter(|(name, value)| value.is_table() && *name != "search");
        let listed = self.graphs.iter().flat_map(|graph| &graph.extensions);
        tables
            .map(|(name, _)| name.as_str())
            .chain(listed.map(String::as_str))
            .collect()
    }
}

/// A change to the configuration.
pub enum Change<'a> {
    /// Turns the extension's own table on, which it gets if it has none, or off.
    Table { name: &'a str, on: bool },
    /// Puts the extension in the lists of the entries at these places in `[[graphs]]`, or takes it out.
    Graphs {
        name: &'a str,
        entries: &'a [usize],
        on: bool,
    },
    /// Drops the extension's notices, or shows them.
    Muted { name: &'a str, on: bool },
}

/// Writes the change to the file, with its comments and order kept. The file is replaced in one step, so the service
/// never reads half of it.
pub fn write(home: &Path, change: &Change) -> Result<(), ConfigError> {
    let path = path(home);
    let text = read_text(home)?;
    let changed = edit(&text, change, &path)?;
    if changed == text {
        return Ok(());
    }
    Ok(grove_person::config::write(&path, &changed)?)
}

fn edit(text: &str, change: &Change, path: &Path) -> Result<String, ConfigError> {
    let mut document: DocumentMut = text.parse().map_err(|source| ConfigError::Edit {
        path: path.to_path_buf(),
        source,
    })?;
    let shape = |what: &str| ConfigError::Shape {
        path: path.to_path_buf(),
        what: what.to_owned(),
    };
    match change {
        Change::Table { name, on } => {
            if !on && document.get(name).is_none() {
                return Ok(text.to_owned());
            }
            let table = document
                .entry(name)
                .or_insert_with(|| Item::Table(Table::new()))
                .as_table_like_mut()
                .ok_or_else(|| shape(name))?;
            match table.get_mut("enabled").and_then(Item::as_value_mut) {
                Some(enabled) => {
                    let mut new = Value::from(*on);
                    new.decor_mut().clone_from(enabled.decor());
                    *enabled = new;
                }
                None if *on => {}
                None => {
                    table.insert("enabled", value(false));
                }
            }
        }
        Change::Graphs { name, entries, on } => {
            let mut graphs: Vec<&mut dyn TableLike> = match document.get_mut("graphs") {
                Some(Item::ArrayOfTables(tables)) => {
                    tables.iter_mut().map(|table| table as &mut dyn TableLike).collect()
                }
                Some(Item::Value(Value::Array(tables))) => tables
                    .iter_mut()
                    .filter_map(|table| table.as_inline_table_mut().map(|table| table as &mut dyn TableLike))
                    .collect(),
                _ => return Err(shape("graphs")),
            };
            for &index in *entries {
                let list = graphs
                    .get_mut(index)
                    .ok_or_else(|| shape("graphs"))?
                    .entry("extensions")
                    .or_insert_with(|| value(Array::new()));
                put(list, name, *on).ok_or_else(|| shape("extensions"))?;
            }
        }
        Change::Muted { name, on } => {
            if !on && document.get("notices").is_none() {
                return Ok(text.to_owned());
            }
            let list = document
                .entry("notices")
                .or_insert_with(|| Item::Table(Table::new()))
                .as_table_like_mut()
                .ok_or_else(|| shape("notices"))?
                .entry("muted")
                .or_insert_with(|| value(Array::new()));
            put(list, name, *on).ok_or_else(|| shape("muted"))?;
        }
    }
    Ok(document.to_string())
}

/// Has the list hold the name, or not. `None` when it isn't a list.
fn put(list: &mut Item, name: &str, on: bool) -> Option<()> {
    let list = list.as_array_mut()?;
    if !on {
        list.retain(|value| value.as_str() != Some(name));
    } else if !list.iter().any(|value| value.as_str() == Some(name)) {
        list.push(name);
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    fn edited(text: &str, change: &Change) -> String {
        edit(text, change, Path::new("config.toml")).expect("edited")
    }

    #[gtest]
    fn a_rule_that_would_not_be_followed_is_refused() {
        let parse = |text: &str| Config::parse(text, Path::new("/home/ann")).map(|_| ());
        let graph = "[[graphs]]\nroot = \"/a\"\n";

        for (text, said) in [
            (format!("{graph}allows = [\"x\"]\n"), "allows isn't a key"),
            (format!("{graph}[graphs.classify]\nallow = []\n"), "not in its classify"),
            (format!("{graph}classify.models = \"local\"\n"), "not in its classify"),
            (format!("{graph}[upheap]\nworkers = true\n"), "not in [upheap]"),
            (
                format!("{graph}workers = true\nmodels = \"local\"\n"),
                "aren't models of this computer",
            ),
            (
                format!("{graph}workers = true\nallow = [\"browse\"]\n"),
                "allow without \"share\"",
            ),
            (
                "[[graph]]\nroot = \"/a\"\nallow = []\n".to_owned(),
                "[[graph]] isn't known",
            ),
            (format!("allow = []\n{graph}"), "not outside one"),
            (format!("{graph}[browse]\nallow = []\n"), "not in [browse]"),
            (format!("{graph}[graph.ask]\nollama = \"m\"\n"), "[graph] has ask"),
            (format!("{graph}[graph]\nclassify.agent = []\n"), "[graph] has classify"),
            (format!("{graph}[graph]\nroot = \"/b\"\n"), "[graph] has root"),
            (format!("{graph}[aks]\nollama = \"m\"\n"), "not in [aks]"),
            (format!("{graph}[browse]\nagent = [\"x\"]\n"), "not in [browse]"),
        ] {
            let error = parse(&text).expect_err("refused").to_string();
            expect_that!(error, contains_substring(said), "{text}");
        }
        let fine = format!(
            "{graph}allow = []\nmodels = \"local\"\nclassify.ollama = \"m\"\n[ask]\nagent = [\"x\"]\n[classify]\nollama = \"m\"\n[browse]\nport = 1\n"
        );
        expect_that!(parse(&fine), ok(anything()));
        let opened = format!("{graph}workers = true\nallow = [\"share\"]\n");
        expect_that!(parse(&opened), ok(anything()));
    }

    #[gtest]
    fn a_graph_elsewhere_has_a_server_and_a_name_and_nothing_that_is_said_there() {
        let parse = |text: &str| Config::parse(text, Path::new("/home/ann"));
        let there = "[[graphs]]\nserver = \"home\"\nname = \"Life\"\n";

        let config = parse(&format!("{there}[[graphs]]\nroot = \"/a\"\nmodels = \"local\"\n")).expect("read");
        expect_eq!(config.elsewhere[0].root(), "home:Life");
        expect_eq!((config.graphs.len(), config.graphs[0].place), (1, 1));
        expect_that!(
            config.entry(&config.graphs[0]).and_then(|entry| entry.get("models")),
            some(anything())
        );

        for (text, said) in [
            (format!("{there}allow = []\n"), "allow is said where the graph is"),
            (format!("{there}models = \"local\"\n"), "models is said where"),
            (format!("{there}classify.ollama = \"m\"\n"), "classify is said where"),
            (format!("{there}root = \"/a\"\n"), "root is said where"),
            ("[[graphs]]\nserver = \"home\"\n".to_owned(), "a server and a name"),
            ("[[graphs]]\nroot = \"/a\"\nname = \"b\"\n".to_owned(), "name belongs"),
            (
                "[[graphs]]\nserver = \"../x\"\nname = \"a\"\n".to_owned(),
                "aren't the names",
            ),
            (
                "[[graphs]]\nserver = \"home\"\nname = \"a/b\"\n".to_owned(),
                "aren't the names",
            ),
        ] {
            let error = parse(&text).map(|_| ()).expect_err("refused").to_string();
            expect_that!(error, contains_substring(said), "{text}");
        }
    }

    #[gtest]
    fn a_table_is_turned_off_and_on_with_the_rest_as_it_was() {
        let text = "# mine\n[telegram] # the bot\nowner = 5 # me\n\n[browse]\n";
        let name = "telegram";

        let off = edited(text, &Change::Table { name, on: false });
        let on = edited(&off, &Change::Table { name, on: true });

        expect_eq!(
            off,
            "# mine\n[telegram] # the bot\nowner = 5 # me\nenabled = false\n\n[browse]\n"
        );
        expect_eq!(
            on,
            "# mine\n[telegram] # the bot\nowner = 5 # me\nenabled = true\n\n[browse]\n"
        );
        expect_eq!(edited(text, &Change::Table { name, on: true }), text);
    }

    #[gtest]
    fn a_table_that_is_not_there_is_added_by_turning_it_on_only() {
        let name = "browse";

        expect_eq!(edited("", &Change::Table { name, on: true }), "[browse]\n");
        expect_eq!(edited("", &Change::Table { name, on: false }), "");
    }

    #[gtest]
    fn a_graph_gets_the_extension_once_and_loses_it() {
        let text = "[[graphs]]\nroot = \"/a\"\n\n[[graphs]] # b\nroot = \"/b\"\nextensions = [\"x\"] # one\n";
        let change = |entries, on| Change::Graphs {
            name: "classify",
            entries,
            on,
        };

        let both = edited(&edited(text, &change(&[0, 1], true)), &change(&[1], true));
        let gone = edited(&both, &change(&[1], false));

        expect_eq!(
            both,
            "[[graphs]]\nroot = \"/a\"\nextensions = [\"classify\"]\n\n[[graphs]] # b\nroot = \"/b\"\nextensions = [\"x\", \"classify\"] # one\n"
        );
        expect_that!(gone, contains_substring("extensions = [\"x\"] # one"));
        let inline = edited("graphs = [{ root = \"/a\" }]\n", &change(&[0], true));
        expect_that!(inline, contains_substring("extensions = [\"classify\"]"));
    }

    #[gtest]
    fn muting_adds_the_name_and_unmuting_takes_it_out() {
        let muted = edited(
            "# mine\n",
            &Change::Muted {
                name: "upheap",
                on: true,
            },
        );
        let shown = edited(
            &muted,
            &Change::Muted {
                name: "upheap",
                on: false,
            },
        );

        expect_that!(muted, contains_substring("[notices]\nmuted = [\"upheap\"]\n"));
        expect_that!(shown, contains_substring("muted = []"));
        expect_that!(shown, contains_substring("# mine"));
    }
}
