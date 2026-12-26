//! `grove extensions`: which there are, how each stands, and turning one on or off.

use crate::access::{Chain, find_refusal, folder};
use crate::config::{self, Change, Config};
use crate::extension::{
    self, Asked, Description, Need, Scope, Unusable, describe_all, find_missing, list_beside, say_missing,
};
use crate::plan::{NOT_ALLOWED, allows, find_problem, is_on, lists, tell_apart};
use crate::state::{self, Running};
use crate::{Failure, elsewhere};
use grove_elsewhere::REMOTE;
use grove_elsewhere::name::split_extension;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::thread;

/// An extension, as `grove extensions` tells it.
#[derive(Serialize)]
pub struct Listed {
    name: String,
    /// What it says of itself; none when it can't be used.
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<Description>,
    on: bool,
    state: State,
    /// Why it is unusable or failing.
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<String>,
    /// When one that is failing is started again, if that isn't at the next change.
    #[serde(skip_serializing_if = "Option::is_none")]
    retry_at: Option<String>,
    /// What it needs and hasn't.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    missing: Vec<Need>,
    /// The graphs that list it, for one that runs on a graph.
    #[serde(skip_serializing_if = "Option::is_none")]
    graphs: Option<Vec<OnGraph>>,
    muted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<Value>,
}

#[derive(Serialize)]
struct OnGraph {
    /// What `--graph` takes.
    name: String,
    root: PathBuf,
    /// Why it isn't run there.
    #[serde(skip_serializing_if = "Option::is_none")]
    problem: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<Value>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Off,
    NeedsSetup,
    /// It is on, and the service doesn't run it.
    Stopped,
    Running,
    Failing,
    Unusable,
}

/// An extension of this computer, or one of another as it is told there.
#[derive(Serialize)]
#[serde(untagged)]
pub enum Row {
    Here(Box<Listed>),
    There(Value),
}

/// The extensions beside `grove` and those the configuration names, by name; then those elsewhere, for the person.
pub fn list(home: &Path, chain: &Chain, with_status: bool) -> Result<Vec<Row>, Failure> {
    let config = Config::read(home)?;
    let beside = list_beside();
    let names = beside.iter().map(String::as_str).chain(config.names());
    let mut asked = describe_all(names.collect::<std::collections::BTreeSet<_>>());
    // A graph's list is of extensions, so one that isn't there is told.
    for name in config.graphs.iter().flat_map(|graph| &graph.extensions) {
        asked.entry(name.clone()).or_insert_with(|| Err(Unusable::gone(name)));
    }
    let running = state::read(home);
    let mut listed: Vec<_> = asked
        .into_iter()
        .map(|(name, asked)| look_at(&config, chain, running.as_deref(), name, asked))
        .collect();
    if with_status {
        add_status(&mut listed, chain);
    }
    let mut rows: Vec<_> = listed.into_iter().map(|one| Row::Here(Box::new(one))).collect();
    if chain.last().is_none() && config.has_on(REMOTE) {
        rows.extend(list_elsewhere(&config, chain, with_status).map(Row::There));
    }
    Ok(rows)
}

/// Those elsewhere, each with whether it is muted here.
fn list_elsewhere(config: &Config, chain: &Chain, ask: bool) -> impl Iterator<Item = Value> {
    let rows = elsewhere::list_extensions(chain, ask).into_iter();
    rows.filter(|row| row.is_object()).map(|mut row| {
        let is_muted = row["name"].as_str().is_some_and(|name| config.is_muted(name));
        row["muted"] = json!(is_muted);
        row
    })
}

fn look_at(config: &Config, chain: &Chain, running: Option<&[Running]>, name: String, asked: Asked) -> Listed {
    let is_listed = config.graphs.iter().any(|graph| lists(graph, &name));
    let assumed = if is_listed { Scope::Graph } else { Scope::Person };
    let scope = asked.as_ref().map_or(assumed, |description| description.scope);
    let on = is_on(config, &name, scope);
    let missing = match &asked {
        Ok(description) => find_missing(description, &name, config),
        Err(_) => Vec::new(),
    };
    let graphs = config.graphs.iter().filter(|graph| lists(graph, &name));
    let graphs = graphs
        // Not told of a graph they may not use.
        .filter(|graph| find_refusal(&config.graphs, &graph.root, chain).is_none())
        .map(|graph| OnGraph {
            name: tell_apart(&config.graphs, &graph.root),
            root: graph.root.clone(),
            problem: find_problem(graph)
                .or_else(|| (!allows(config, &graph.root, &name)).then(|| NOT_ALLOWED.to_owned())),
            status: None,
        })
        .collect::<Vec<_>>();

    let mut own = running
        .into_iter()
        .flatten()
        .filter(|run| run.extension == name)
        .peekable();
    let is_running = own.peek().is_some();
    let failed = own.find(|run| run.failure.is_some());
    let (state, why, retry_at) = match &asked {
        Err(why) => (State::Unusable, Some(why.to_string()), None),
        Ok(_) if !missing.is_empty() => (State::NeedsSetup, None, None),
        Ok(_) if !on => (State::Off, None, None),
        // The service has nothing to run of one that has no `serve` and is for no graph.
        Ok(description) if !description.serves && scope == Scope::Person && running.is_some() => {
            (State::Running, None, None)
        }
        Ok(_) if !is_running => (State::Stopped, None, None),
        Ok(_) => match failed {
            None => (State::Running, None, None),
            Some(run) => {
                let how = run.failure.clone().unwrap_or_default();
                let why = match &run.graph {
                    Some(root) if find_refusal(&config.graphs, root, chain).is_none() => {
                        format!("{}: {how}", tell_apart(&config.graphs, root))
                    }
                    _ => how,
                };
                (State::Failing, Some(why), run.retry_at.clone())
            }
        },
    };
    Listed {
        on,
        state,
        why,
        retry_at,
        missing,
        graphs: (scope == Scope::Graph).then_some(graphs),
        muted: config.is_muted(&name),
        status: None,
        description: asked.ok(),
        name,
    }
}

/// Asks each that is on and has a `status` for it, all at once.
fn add_status(listed: &mut [Listed], chain: &Chain) {
    thread::scope(|scope| {
        for one in listed {
            let has_status = one.description.as_ref().is_some_and(|description| description.status);
            if !has_status || !one.on || one.state == State::NeedsSetup {
                continue;
            }
            let name = one.name.as_str();
            match &mut one.graphs {
                None => {
                    let status = &mut one.status;
                    scope.spawn(move || *status = Some(ask_status(name, None, chain)));
                }
                Some(graphs) => {
                    for graph in graphs.iter_mut().filter(|graph| graph.problem.is_none()) {
                        scope.spawn(move || graph.status = Some(ask_status(name, Some(&graph.root), chain)));
                    }
                }
            }
        }
    });
}

/// What `status` prints, or `{"problem"}`. Of what it prints only the keys every extension has are passed on.
fn ask_status(name: &str, root: Option<&Path>, chain: &Chain) -> Value {
    #[derive(Deserialize, Serialize)]
    struct Status {
        attention: u64,
        line: String,
        /// The graph it is about, by its folder, for one that runs outside graphs.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        graph: Option<PathBuf>,
    }
    let ask = || {
        let program = extension::find(name).ok_or("its program is gone")?;
        let mut command = extension::command(&program, name, root, chain).map_err(|e| e.to_string())?;
        let answer = extension::ask(command.arg("status"))?;
        serde_json::from_slice::<Status>(&answer).map_err(|e| format!("its status can't be read: {e}"))
    };
    match ask() {
        Ok(status) => json!(status),
        Err::<_, String>(problem) => json!({"problem": problem}),
    }
}

/// What is on is for the person to say, not for an extension.
fn refuse_extensions(chain: &Chain) -> Result<(), Failure> {
    match chain.last() {
        None => Ok(()),
        Some(name) => Err(Failure::Denied {
            code: "not_allowed",
            message: format!("the extension {name:?} may not turn extensions on or off, or mute them"),
        }),
    }
}

/// Turns the extension on or off, and returns how it stands then. `find_graph` finds the graph for one that runs on a
/// graph.
pub fn turn(
    home: &Path,
    chain: &Chain,
    name: &str,
    on: bool,
    find_graph: impl FnOnce() -> Result<PathBuf, Failure>,
) -> Result<Row, Failure> {
    refuse_extensions(chain)?;
    if let Some((_, server)) = split_extension(name) {
        return Err(elsewhere::turned_on_there(server));
    }
    let config = Config::read(home)?;
    let asked = ask_one(name, !on && config.names().contains(name))?;
    let scope = match &asked {
        Ok(description) => description.scope,
        Err(why) if on => {
            return Err(Failure::Denied {
                code: "unusable",
                message: format!("grove-{name} can't be used: {why}"),
            });
        }
        // It can be turned off all the same.
        Err(_) if config.graphs.iter().any(|graph| lists(graph, name)) => Scope::Graph,
        Err(_) => Scope::Person,
    };
    if on && let Ok(description) = &asked {
        let missing = find_missing(description, name, &config);
        if !missing.is_empty() {
            return Err(Failure::Denied {
                code: "needs_setup",
                message: format!(
                    "{name} can't be turned on: {}",
                    say_missing(description, name, &missing)
                ),
            });
        }
    }
    match scope {
        Scope::Person => config::write(home, &Change::Table { name, on })?,
        Scope::Graph => {
            let root = find_graph()?;
            let named = folder(&root);
            let entries: Vec<_> = config
                .graphs
                .iter()
                .filter(|graph| folder(&graph.root) == named)
                .collect();
            if entries.is_empty() {
                return Err(Failure::Denied {
                    code: "not_found",
                    message: format!(
                        "{} isn't among the graphs in {}; name it there first",
                        root.display(),
                        config::path(home).display()
                    ),
                });
            }
            if on && !allows(&config, &root, name) {
                return Err(Failure::Denied {
                    code: "not_allowed",
                    message: format!(
                        "{} doesn't allow {name}: add it to the graph's allow in {} first",
                        root.display(),
                        config::path(home).display()
                    ),
                });
            }
            let is_there = entries.iter().any(|graph| lists(graph, name));
            let entries: Vec<_> = entries.iter().map(|graph| graph.place).collect();
            // On is once, also for a graph that is named twice.
            let entries = match (on, is_there) {
                (true, true) => &[],
                (true, false) => &entries[..1],
                (false, _) => &entries[..],
            };
            config::write(home, &Change::Graphs { name, entries, on })?;
        }
    }
    look_again(home, chain, name, asked)
}

/// Drops the extension's notices from now on, or shows them again.
pub fn mute(home: &Path, chain: &Chain, name: &str, on: bool) -> Result<Row, Failure> {
    refuse_extensions(chain)?;
    if split_extension(name).is_some() {
        let find = || -> Result<_, Failure> {
            let config = Config::read(home)?;
            let mut rows = list_elsewhere(&config, chain, false);
            Ok(rows.find(|row| row["name"] == name))
        };
        let gone = || Failure::NoExtension { name: name.to_owned() };
        // One that is gone can still be taken out of the list.
        if on {
            find()?.ok_or_else(gone)?;
        }
        config::write(home, &Change::Muted { name, on })?;
        return Ok(Row::There(
            find()?.unwrap_or_else(|| json!({"name": name, "muted": on})),
        ));
    }
    let asked = ask_one(name, !on && Config::read(home)?.is_muted(name))?;
    config::write(home, &Change::Muted { name, on })?;
    look_again(home, chain, name, asked)
}

fn look_again(home: &Path, chain: &Chain, name: &str, asked: Asked) -> Result<Row, Failure> {
    let config = Config::read(home)?;
    let running = state::read(home);
    let listed = look_at(&config, chain, running.as_deref(), name.to_owned(), asked);
    Ok(Row::Here(Box::new(listed)))
}

/// Asks the extension a person names what it is. One whose program is gone is an error, unless `may_be_gone`.
fn ask_one(name: &str, may_be_gone: bool) -> Result<Asked, Failure> {
    if !grove_elsewhere::name::is_name(name) {
        return Err(Failure::NoExtension { name: name.to_owned() });
    }
    match extension::find(name) {
        Some(program) => Ok(extension::describe(&program, name)),
        None if may_be_gone => Ok(Err(Unusable::gone(name))),
        None => Err(Failure::NoExtension { name: name.to_owned() }),
    }
}
