//! `grove ask`: asks the graph's agent a question about one record, for an extension. The one way to a model, so the
//! one place that says which may read a graph.
//!
//! The question and what the record holds are never in an argument, which `ps` would show, nor in a message of `grove`.

use crate::Failure;
use crate::access;
use crate::config::{self, Config, ConfigError, Models};
use crate::kept;
use serde::de::{self, IgnoredAny};
use serde::{Deserialize, Deserializer};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use typed_graph_ask::{Agent, Given, Question};
use typed_graph_core::{Graph, Ref};
use typed_graph_files::read_folder_with;

/// What to put in the configuration, for Claude Code. It may read files in the folder it is started in, and has no
/// other tool; `--safe-mode` keeps a `CLAUDE.md` among the files from being read as instructions.
const EXAMPLE: &str = r#"[ask]
agent = ["claude", "-p", "--restricted", "--safe-mode", "--tools", "Read", "--strict-mcp-config",
         "--no-session-persistence", "--model", "haiku", "--json-schema", "{schema}"]"#;

/// Why nothing was asked, or no answer came.
#[derive(Debug, thiserror::Error)]
pub enum Refused {
    #[error(
        "no agent is configured. Put the command to ask in {path}, for example Claude Code, which sends the file and \
         the names around it to its model:\n\n{EXAMPLE}\n\nOr name a model that Ollama runs on this computer, and \
         nothing is sent off it:\n\n[ask]\nollama = \"qwen3.5:9b\""
    )]
    NoAgent { path: PathBuf },
    #[error("{path}: {fault}")]
    Config { path: PathBuf, fault: String },
    #[error(
        "{root} may be read only by a model on this computer, as models = \"local\" in {path} says, and its agent is \
         the command {program:?}. Name a model that Ollama runs here in its place, under that graph: \
         ask.ollama = \"qwen3.5:9b\""
    )]
    NotLocal {
        path: PathBuf,
        root: PathBuf,
        program: String,
    },
    /// The parser's own words aren't told, as they may hold the question.
    #[error("the question isn't valid{at}: give a JSON object with question, schema, and either record or sample")]
    Question { at: String },
    #[error("the root of the graph can't be asked about")]
    Root,
    #[error(transparent)]
    Agent(typed_graph_ask::Failure),
}

impl Refused {
    /// The code a program tells it by, and the exit code.
    pub fn codes(&self) -> (&'static str, u8) {
        use typed_graph_ask::Failure as Asked;
        match self {
            Refused::NoAgent { .. } => ("no_agent", 6),
            Refused::Config { .. } => ("invalid_config", 6),
            Refused::NotLocal { .. } => ("not_local", 6),
            Refused::Question { .. } => ("invalid_question", 2),
            Refused::Root => ("unsupported", 3),
            Refused::Agent(Asked::Start { .. }) => ("agent_not_started", 5),
            Refused::Agent(Asked::End { .. }) => ("agent_failed", 5),
            Refused::Agent(Asked::Ollama(_)) => ("ollama_failed", 5),
            Refused::Agent(Asked::TooMuch) => ("too_much", 3),
            Refused::Agent(Asked::Io { .. }) => ("io", 1),
        }
    }
}

impl From<typed_graph_ask::Failure> for Refused {
    fn from(failure: typed_graph_ask::Failure) -> Refused {
        Refused::Agent(failure)
    }
}

/// What stdin holds. One of `record` and `sample` is there.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    question: String,
    schema: serde_json::Value,
    /// A reference to a record.
    record: Option<String>,
    /// A text to try the agent with, in place of a record.
    sample: Option<String>,
}

/// Prints the agent the graph at `root` has, and where the graph's files go when it is asked. Asks nothing.
pub fn who(home: &Path, root: &Path, out: &mut dyn Write) -> Result<(), Failure> {
    #[derive(serde::Serialize)]
    struct Who {
        #[serde(flatten)]
        agent: Agent,
        destination: serde_json::Value,
    }
    let agent = find_agent(home, root)?;
    let destination = agent.destination();
    crate::print_json(out, &Who { agent, destination })
}

/// Asks the question on `input` and writes the answer as the agent gave it.
pub fn ask(home: &Path, root: &Path, input: &mut dyn Read, out: &mut dyn Write) -> Result<(), Failure> {
    let mut text = Vec::new();
    input.read_to_end(&mut text).map_err(Failure::Input)?;
    let asked: Asked = serde_json::from_slice(&text).map_err(|e| Refused::Question {
        at: format!(", at line {}, column {}", e.line(), e.column()),
    })?;
    if asked.record.is_some() == asked.sample.is_some() {
        return Err(Refused::Question { at: String::new() }.into());
    }
    // Both refuse an agent that may not read the graph, so they come before the graph is read.
    let agent = find_agent(home, root)?;
    let agent = agent.prepare().map_err(Refused::from)?;

    let given = match asked.record {
        None => Given::sample(&asked.sample.unwrap_or_default()),
        Some(reference) => {
            let read = read_folder_with(root, &mut kept::hashes(home, root))?;
            let idx = Graph::load(read.records).resolve(&Ref::parse(&reference))?;
            if read.layout[idx].home.is_none() {
                return Err(Refused::Root.into());
            }
            Given::record(&read.layout, idx)
        }
    }
    .map_err(Refused::from)?;
    let question = Question {
        text: asked.question,
        schema: asked.schema,
    };
    let answer = agent.ask(&given, &question).map_err(Refused::from)?;
    out.write_all(&answer).map_err(Failure::Output)
}

/// What the configuration says of agents. What isn't known is refused, at each level: a misplaced or misspelt agent
/// would leave a graph to the one for all, which may send its files where they shouldn't go. Another table is an
/// extension's, and [`Config`] refuses an agent in one.
#[derive(Deserialize)]
struct Settings {
    /// For the graphs that have no agent of their own.
    #[serde(default)]
    ask: Named,
    #[serde(default, deserialize_with = "read_classify")]
    classify: Named,
    #[serde(default)]
    graphs: Vec<Entry>,
    #[serde(flatten, deserialize_with = "check_others")]
    _others: (),
}

/// `[classify]` holds the port of the classifier's page too, which is for the classifier to read.
fn read_classify<'de, D: Deserializer<'de>>(table: D) -> Result<Named, D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Table {
        agent: Option<Vec<String>>,
        ollama: Option<String>,
        #[serde(default, rename = "port")]
        _port: IgnoredAny,
    }
    let Table { agent, ollama, .. } = Table::deserialize(table)?;
    Ok(Named { agent, ollama })
}

/// Takes any other table, as an extension's. A list of tables, such as a misspelt `[[graphs]]`, isn't one.
fn check_others<'de, D: Deserializer<'de>>(others: D) -> Result<(), D::Error> {
    let others = BTreeMap::<String, toml::Value>::deserialize(others)?;
    match others.iter().find(|(_, value)| !value.is_table()) {
        None => Ok(()),
        Some((key, _)) => Err(de::Error::custom(format!("unknown field `{key}`"))),
    }
}

/// A graph's entry. All but its agent is read by [`Config`].
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    #[serde(default, rename = "root")]
    _root: IgnoredAny,
    #[serde(default, rename = "server")]
    _server: IgnoredAny,
    #[serde(default, rename = "name")]
    _name: IgnoredAny,
    #[serde(default, rename = "extensions")]
    _extensions: IgnoredAny,
    #[serde(default, rename = "allow")]
    _allow: IgnoredAny,
    #[serde(default, rename = "models")]
    _models: IgnoredAny,
    #[serde(default)]
    ask: Named,
    #[serde(default)]
    classify: Named,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Named {
    /// The agent's command and its arguments. `None` when it isn't set, which an empty one is.
    agent: Option<Vec<String>>,
    /// In place of a command, the model to ask that Ollama runs on this computer.
    ollama: Option<String>,
}

/// A command and a model are named in one place.
struct Both;

impl Named {
    fn is_set(&self) -> bool {
        self.agent.is_some() || self.ollama.is_some()
    }

    /// The agent this names; `None` when it says nothing of one. An empty one is none, also not one named elsewhere.
    fn agent(&self) -> Result<Option<Option<Agent>>, Both> {
        match (&self.agent, &self.ollama) {
            (Some(_), Some(_)) => Err(Both),
            (Some(command), None) => Ok(Some((!command.is_empty()).then(|| Agent::Command(command.clone())))),
            (None, Some(model)) => Ok(Some((!model.is_empty()).then(|| Agent::Ollama(model.clone())))),
            (None, None) => Ok(None),
        }
    }
}

/// The agent of one level, a graph's or the one for all: `ask`, or in its absence `classify`, where it was named before
/// others than the classifier could ask. Two in either is a fault, whichever counts.
fn agent_of(ask: &Named, classify: &Named) -> Result<Option<Option<Agent>>, String> {
    let both = |table: &str| format!("[{table}] has both an agent and a model of Ollama; name one");
    let ask = ask.agent().map_err(|Both| both("ask"))?;
    let classify = classify.agent().map_err(|Both| both("classify"))?;
    Ok(ask.or(classify))
}

/// The agent for the graph at `root`: its own, or else the one for all. An error when the graph's `models` doesn't
/// allow it, or when what the configuration says can't be told for sure.
fn find_agent(home: &Path, root: &Path) -> Result<Agent, Failure> {
    let path = config::path(home);
    let text = config::read_text(home)?;
    let config = Config::parse(&text, home)?;
    let settings: Settings = toml::from_str(&text).map_err(|source| ConfigError::Toml {
        path: path.clone(),
        source,
    })?;
    let fault = |fault: String| Refused::Config {
        path: path.clone(),
        fault,
    };

    let asked = access::folder(root);
    let (mut own, mut lost) = (Vec::new(), None);
    // Both are read from the same text, so each graph's entry is at its place.
    let entries = config.graphs.iter().map(|graph| (graph, &settings.graphs[graph.place]));
    for (graph, entry) in entries {
        if access::folder(&graph.root) == asked {
            own.push((graph, entry));
        } else if !graph.root.join("graph.toml").is_file()
            && (entry.ask.is_set() || entry.classify.is_set() || graph.models.is_some())
        {
            lost = Some(graph);
        }
    }
    if let [_, (twice, _), ..] = own[..] {
        return Err(fault(format!("{:?} is a graph that is named twice", twice.root)).into());
    }
    // This may be the graph that was meant, moved or misspelt, so it isn't left to the agent for all.
    if let (true, Some(graph)) = (own.is_empty(), lost) {
        let why = "has an agent or models of its own, and isn't a full path to a graph";
        return Err(fault(format!("{:?} {why}", graph.root)).into());
    }
    let own = match own.pop() {
        None => None,
        Some((graph, entry)) => {
            agent_of(&entry.ask, &entry.classify).map_err(|why| fault(format!("{:?}: {why}", graph.root)))?
        }
    };
    let agent = match own {
        Some(agent) => agent,
        None => agent_of(&settings.ask, &settings.classify).map_err(fault)?.flatten(),
    };
    let agent = agent.ok_or_else(|| Refused::NoAgent { path: path.clone() })?;

    let restricted = access::find_entries(&config.graphs, root)
        .into_iter()
        .find(|graph| graph.models == Some(Models::Local));
    if let (Some(graph), Agent::Command(command)) = (restricted, &agent) {
        // Only the program: its arguments may hold anything.
        return Err(Refused::NotLocal {
            path,
            root: graph.root.clone(),
            program: command[0].clone(),
        }
        .into());
    }
    Ok(agent)
}
