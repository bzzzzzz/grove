//! What the service is to run, worked out from the configuration and what the extensions say of themselves.

use crate::access::{Chain, find_refusal, real_path};
use crate::config::{self, Config, ConfigError, Elsewhere, Served};
use crate::extension::{Asked, Description, Scope, Unusable, describe_all, find_missing, say_missing};
use crate::{Failure, extension};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

/// An extension's `serve`, which is kept running.
#[derive(Clone, PartialEq)]
pub struct Kept {
    pub title: String,
    /// Its table, which it reads when it starts: another one means starting it again.
    table: Option<toml::Table>,
}

/// A graph and the extensions to run when it changes.
#[derive(Clone, PartialEq)]
pub struct Watched {
    /// As the configuration has it.
    pub root: PathBuf,
    pub extensions: Vec<String>,
    /// What the configuration says of the graph and of its extensions: when it changes, they are run again, as what
    /// stopped them may be put right.
    settings: Vec<toml::Value>,
}

pub struct Plan {
    pub kept: BTreeMap<String, Kept>,
    /// By the real path, so a graph named twice is served once.
    pub graphs: BTreeMap<PathBuf, Watched>,
    /// What isn't run and why, each with its label: the graph's name or the extension's.
    pub notes: Vec<(String, String)>,
    /// What each extension that is to run says of itself.
    pub running: BTreeMap<String, Description>,
    /// Whether something isn't run that may be put right without a change to the configuration.
    pub is_waiting: bool,
    /// Whether there is anything the service is for: a graph it can serve, or an extension that runs outside graphs, be
    /// it on or off.
    is_for_something: bool,
    has_graphs: bool,
}

impl Plan {
    /// `running` is of the plan before. An extension that runs and now can't say what it is goes on by what it said
    /// then: it may only be slow, or being replaced.
    pub fn make(config: &Config, running: &BTreeMap<String, Description>) -> Plan {
        let mut asked = describe_all(config.names());
        let mut plan = Plan {
            kept: BTreeMap::new(),
            graphs: BTreeMap::new(),
            notes: Vec::new(),
            running: BTreeMap::new(),
            is_waiting: false,
            is_for_something: false,
            has_graphs: !config.graphs.is_empty() || !config.elsewhere.is_empty(),
        };
        for name in config.tables_on() {
            asked
                .entry(name.to_owned())
                .or_insert_with(|| Err(Unusable::gone(name)));
        }
        for (name, before) in running {
            let gone = Err(Unusable::gone(name));
            if let Err(Unusable::Fault(why)) = asked.get(name).unwrap_or(&gone) {
                // One that is off is stopped all the same.
                if is_on(config, name, before.scope) {
                    plan.is_waiting = true;
                    plan.note(name, format!("it goes on as it was, though {why}"));
                }
                asked.insert(name.clone(), Ok(before.clone()));
            }
        }
        for graph in &config.graphs {
            plan.add_graph(config, graph, &asked);
        }
        for (name, asked) in &asked {
            plan.add_kept(config, name, asked);
        }
        let is_running = |name: &String| {
            plan.kept.contains_key(name) || plan.graphs.values().any(|graph| graph.extensions.contains(name))
        };
        let described = asked.into_iter().filter_map(|(name, asked)| Some((name, asked.ok()?)));
        plan.running = described.filter(|(name, _)| is_running(name)).collect();
        plan
    }

    /// An error when there is nothing to run the service for.
    pub fn check(&self, home: &Path) -> Result<(), Failure> {
        if self.is_for_something {
            Ok(())
        } else if self.has_graphs {
            Err(Failure::NothingServed)
        } else {
            let path = config::path(home);
            Err(ConfigError::NoGraphs { path }.into())
        }
    }

    fn add_kept(&mut self, config: &Config, name: &str, asked: &Asked) {
        let is_listed = config.graphs.iter().any(|graph| lists(graph, name));
        let description = match asked {
            Ok(description) => description,
            // For a graph that lists it, this is said there.
            Err(_) if is_listed => return,
            Err(why) => {
                // A table alone may be a mistake, and is nothing to run the service for.
                self.is_for_something |= extension::find(name).is_some();
                if config.has_on(name) {
                    self.is_waiting = true;
                    self.note(name, format!("not served: {why}"));
                }
                return;
            }
        };
        self.is_for_something |= description.scope == Scope::Person;
        if !description.serves || !is_on(config, name, description.scope) {
            return;
        }
        let missing = find_missing(description, name, config);
        if !missing.is_empty() {
            self.is_waiting = true;
            self.note(
                name,
                format!("not served: {}", say_missing(description, name, &missing)),
            );
            return;
        }
        // Whether it is on is no setting of its own.
        let mut table = config.table(name).cloned();
        if let Some(table) = &mut table {
            table.remove("enabled");
        }
        let title = description.title.clone();
        self.kept.insert(name.to_owned(), Kept { title, table });
    }

    fn add_graph(&mut self, config: &Config, graph: &Served, asked: &BTreeMap<String, Asked>) {
        let label = tell_apart(&config.graphs, &graph.root);
        if let Some(fault) = find_fault(graph) {
            self.note(&label, format!("not served: {fault}"));
            return;
        }
        self.is_for_something = true;
        let mut extensions = Vec::new();
        for name in &graph.extensions {
            let fault = match asked.get(name) {
                None => {
                    self.is_waiting = true;
                    Some(Unusable::gone(name).to_string())
                }
                Some(Err(why)) => {
                    self.is_waiting = true;
                    Some(why.to_string())
                }
                Some(Ok(description)) if description.scope == Scope::Person => Some(NOT_ON_A_GRAPH.to_owned()),
                Some(Ok(_)) if !allows(config, &graph.root, name) => Some(NOT_ALLOWED.to_owned()),
                Some(Ok(description)) => {
                    let missing = find_missing(description, name, config);
                    self.is_waiting |= !missing.is_empty();
                    (!missing.is_empty()).then(|| say_missing(description, name, &missing))
                }
            };
            match fault {
                Some(fault) => self.note(&label, format!("{name}: not run: {fault}")),
                None => extensions.push(name.clone()),
            }
        }
        if extensions.is_empty() {
            return;
        }
        let tables = extensions.iter().filter_map(|name| config.table(name).cloned());
        let settings = config
            .entry(graph)
            .cloned()
            .into_iter()
            .chain(tables.map(toml::Value::Table));
        let settings: Vec<_> = settings.collect();
        let watched = self.graphs.entry(real_path(&graph.root)).or_insert(Watched {
            root: graph.root.clone(),
            extensions: Vec::new(),
            settings: Vec::new(),
        });
        extensions.retain(|name| !watched.extensions.contains(name));
        watched.extensions.extend(extensions);
        watched.settings.extend(settings);
    }

    fn note(&mut self, label: &str, line: String) {
        self.notes.push((label.to_owned(), line));
    }
}

const NOT_ON_A_GRAPH: &str = "it runs outside graphs; it is turned on by a table of its own";
pub const NOT_ALLOWED: &str = "the graph's allow doesn't have it";

pub fn lists(graph: &Served, name: &str) -> bool {
    graph.extensions.iter().any(|listed| listed == name)
}

/// Whether the extension is on: by its table when it runs outside graphs, else by a graph that lists it.
pub fn is_on(config: &Config, name: &str, scope: Scope) -> bool {
    match scope {
        Scope::Person => config.has_on(name),
        Scope::Graph => config.graphs.iter().any(|graph| lists(graph, name)),
    }
}

/// Whether the graph at `root` may be used by the extension when the service runs it.
pub fn allows(config: &Config, root: &Path, name: &str) -> bool {
    find_refusal(&config.graphs, root, &Chain::given().then(name)).is_none()
}

/// Why a graph can't be used, by its folder.
pub fn find_problem(graph: &Served) -> Option<String> {
    let path = graph.root.join("graph.toml");
    match std::fs::metadata(&path) {
        Ok(found) if found.is_file() => None,
        Err(e) if e.kind() != io::ErrorKind::NotFound => Some(format!("cannot read {}: {e}", path.display())),
        _ => Some(format!("there is no graph.toml in {}", graph.root.display())),
    }
}

/// Why a graph can't be served, before anything is started.
fn find_fault(graph: &Served) -> Option<String> {
    if graph.extensions.is_empty() {
        return Some("it has no extensions to run".to_owned());
    }
    find_problem(graph)
}

/// What a graph of the configuration is called: its folder's name. When another graph's folder has it too, in whatever
/// case, the folders it is in follow, nearest first, as many as tell the two apart: `Notes (Work)`, `Notes (Old, Work)`.
pub fn tell_apart(graphs: &[Served], root: &Path) -> String {
    let name = name_of(root);
    let lower = |path: &Path| name_of(path).to_lowercase();
    let folders = |root: &Path, depth: usize| -> Vec<String> {
        let above = root.ancestors().skip(1).take(depth);
        above.map(lower).filter(|folder| !folder.is_empty()).collect()
    };
    let others: Vec<_> = graphs
        .iter()
        .map(|graph| graph.root.as_path())
        .filter(|other| lower(other) == lower(root) && real_path(other) != real_path(root))
        .collect();
    let is_enough = |depth: &usize| {
        others
            .iter()
            .all(|other| folders(other, *depth) != folders(root, *depth))
    };
    let most = root.ancestors().count();
    let depth = if others.is_empty() {
        0
    } else {
        (1..most).find(is_enough).unwrap_or(most)
    };
    let above = root.ancestors().skip(1).take(depth).map(name_of);
    let above: Vec<_> = above.filter(|folder| !folder.is_empty()).collect();
    if above.is_empty() {
        name
    } else {
        format!("{name} ({})", above.join(", "))
    }
}

/// What a graph on another computer is called here: its name there, with its server when another graph has that name.
pub fn name_elsewhere(config: &Config, graph: &Elsewhere) -> String {
    let is_same = |name: &str| name.to_lowercase() == graph.name.to_lowercase();
    let is_taken = config.graphs.iter().any(|here| is_same(&name_of(&here.root)))
        || config
            .elsewhere
            .iter()
            .any(|other| other != graph && is_same(&other.name));
    if is_taken {
        format!("{} ({})", graph.name, graph.server)
    } else {
        graph.name.clone()
    }
}

/// The name of a graph's folder, which another graph's may have too.
pub fn name_of(root: &Path) -> String {
    root.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
