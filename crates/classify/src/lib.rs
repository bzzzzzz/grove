//! `grove classify`: asks an agent where a file belongs in a graph and what it is.
//!
//! An extension of `grove`, which starts it with the graph and itself in the environment. It knows the graph only
//! through `grove`, but for the text of a file in the inbox, which no command of `grove` gives. The agent is the
//! graph's, which `grove ask` asks, and what it answers is a claim: `grove` judges whether the graph could take it.

#![forbid(unsafe_code)]

mod agent;
mod correction;
mod filing;
mod form;
mod graph;
mod old;
mod on;
mod page;
mod question;
mod review;
mod run;
mod status;
mod tell;

use agent::Agent;
use clap::{Parser, Subcommand};
use graph::Tg;
use run::Reading;
use serde_json::{Value, json};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// What `--describe` prints: what `grove` and its apps know of this extension.
fn describe() -> Value {
    json!({
        "api": 1,
        "title": "Classifier",
        "about": "Suggests where what is in a graph's inbox goes, with the help of an agent",
        "scope": "graph",
        "serves": true,
        "page": true,
        "shareable": true,
        "status": true,
    })
}

/// Suggests where what is in a graph's inbox goes, with the help of an agent. Run it as `grove classify`.
#[derive(Debug, Parser)]
#[command(name = "grove-classify", bin_name = "grove classify", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Ask the agent about one record and print its answer, as `run` would. Writes nothing.
    Ask {
        /// The record, by its path or `id:<id>`, such as `Inbox/scan0042`.
        #[arg(value_name = "REF")]
        reference: String,
    },
    /// Have the agent look at what waits in the inbox, and suggest for each capture where it goes, what it is and which
    /// records should link to it. Nothing moves until the person accepts it. Asks again about what they have commented on.
    /// Or suggest a type and fields for what is in its place already.
    Run {
        /// One capture to take, such as `Inbox/scan0042`, also one there is a suggestion about; or a folder to describe,
        /// with all below it that has no type. Default: all that wait in the inbox.
        #[arg(value_name = "REF")]
        reference: Option<String>,
    },
    /// Take what waits in the inbox as `run` does, and print only how many were taken. `grove serve` runs it at each
    /// change, and keeps what it prints in its log: no names, and nothing the agent said.
    Changed,
    /// Go over the suggestions, whoever made them: accept each, correct it, say what is wrong and have it asked again, or
    /// reject it.
    Review,
    /// Print what there is to go over, as JSON, in the order the review goes. `grove suggestions` settles one by its `id`
    /// and `basis`.
    List,
    /// Print where this graph's captures go and how many wait, and how many suggestions there are, as
    /// JSON. Asks nothing.
    Status,
    /// Serve the review as a page on 127.0.0.1, at the port `[classify]` names (4872 by default), for every graph that lists
    /// the classifier. Runs until stopped; `grove serve` keeps it running.
    Serve,
    /// Open the review's page in the browser, signed in, through a link that works once. It must be running.
    Open(page::Page),
    /// Print a link that opens the review's page signed in, on one line. It works once, within a minute.
    Url(page::Page),
    /// Set the graph up: an `Inbox` folder, the fields the classifier writes, and a check that the agent answers.
    On,
}

#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error("run this as `grove classify`: {0} is not set")]
    NotFromTg(&'static str),
    /// Says where to name one.
    #[error("{0}")]
    NoAgent(String),
    /// What the configuration says of agents can't be used, or names one that may not read the graph.
    #[error("{0}")]
    Config(String),
    /// A `grove` command that failed, with its own exit code and what it printed.
    #[error("{message}")]
    Tg { code: u8, message: String },
    #[error("grove answered something that isn't expected: {0}")]
    TgAnswer(serde_json::Error),
    /// A step of the review that the record doesn't offer.
    #[error("{0}")]
    Refused(String),
    #[error("the root of the graph can't be asked about")]
    Root,
    #[error("{0:?} is not directly in the inbox")]
    NotInInbox(String),
    #[error("this graph isn't set up for it: run `grove classify on` first")]
    NotOn,
    #[error("{0}")]
    AgentStart(String),
    #[error("{0}")]
    AgentFailed(String),
    /// What Ollama can't do, or didn't.
    #[error("{0}")]
    Ollama(String),
    #[error("the agent's answer can't be used: {0}")]
    Unusable(String),
    #[error("cannot run the editor {0:?}; set EDITOR to another")]
    Editor(String),
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    /// What stops the page from being served or opened. It names no record.
    #[error("{0}")]
    Page(String),
    #[error("cannot read the choice: {0}")]
    Input(io::Error),
    #[error("cannot write the result: {0}")]
    Output(io::Error),
}

impl Failure {
    fn code(&self) -> u8 {
        match self {
            Failure::NotFromTg(_)
            | Failure::TgAnswer(_)
            | Failure::Io { .. }
            | Failure::Page(_)
            | Failure::Input(_)
            | Failure::Output(_) => 1,
            Failure::Root
            | Failure::NotInInbox(_)
            | Failure::Editor(_)
            | Failure::Unusable(_)
            | Failure::Refused(_) => 3,
            Failure::AgentStart(_) | Failure::AgentFailed(_) | Failure::Ollama(_) => 5,
            Failure::NoAgent(_) | Failure::Config(_) | Failure::NotOn => 6,
            Failure::Tg { code, .. } => *code,
        }
    }

    /// What kind it is, for a log: no name or content of a record, and no word of the agent's.
    fn kind(&self) -> String {
        match self {
            Failure::NotFromTg(_) | Failure::NotOn | Failure::Page(_) => self.to_string(),
            Failure::NoAgent(_) => "no agent is configured".to_owned(),
            Failure::Config(_) => "the configuration names no agent that may be asked".to_owned(),
            Failure::AgentStart(_) => "the agent can't be started".to_owned(),
            Failure::AgentFailed(_) => "the agent failed".to_owned(),
            Failure::Ollama(_) => "Ollama can't be asked, or failed".to_owned(),
            Failure::Tg { code, .. } => format!("a grove command failed, with exit code {code}"),
            Failure::TgAnswer(_) => "grove answered something that isn't expected".to_owned(),
            Failure::Io { source, .. } | Failure::Input(source) | Failure::Output(source) => {
                format!("a file can't be read or written: {}", source.kind())
            }
            Failure::Refused(_)
            | Failure::Root
            | Failure::NotInInbox(_)
            | Failure::Unusable(_)
            | Failure::Editor(_) => "a record can't be filed".to_owned(),
        }
    }
}

/// Names the path an IO error is about.
fn io_error(path: &Path) -> impl FnOnce(io::Error) -> Failure {
    let path = path.to_path_buf();
    move |source| Failure::Io { path, source }
}

/// Runs the command line and returns its exit code: 0 done, 1 an IO error, 2 a wrong command line, 3 an answer that
/// can't be used, 5 an agent that can't be run or failed, 6 a configuration that is missing or broken, or a graph that
/// isn't set up; or the code of a `grove` that failed.
pub fn run() -> u8 {
    if grove_person::command::is_described(describe) {
        return 0;
    }
    let command = Cli::parse().command;
    // What the service runs goes to its log.
    let is_logged = matches!(command, Command::Changed);
    match execute(command) {
        Ok(()) => 0,
        Err(failure) => {
            let line = match &failure {
                _ if is_logged => format!("grove classify: {}. grove classify status says more", failure.kind()),
                Failure::Tg { message, .. } => message.clone(),
                _ => format!("grove classify: {failure}"),
            };
            // Nowhere to report a failure to print the error.
            let _ = writeln!(io::stderr(), "{line}");
            failure.code()
        }
    }
}

fn execute(command: Command) -> Result<(), Failure> {
    // These run outside any graph.
    match &command {
        Command::Serve => return page::serve(),
        Command::Open(page) => return page::open(page),
        Command::Url(page) => return page::url(page),
        _ => {}
    }
    let grove = Tg {
        bin: from_tg("GROVE_BIN")?,
        root: from_tg("GROVE_ROOT")?,
        quiet: matches!(command, Command::Changed),
    };
    match command {
        Command::Ask { reference } => ask(&grove, &agent::read(&grove)?, &reference),
        Command::Run { reference: None } => {
            run::keep_end(&grove, agent::read(&grove).and_then(|agent| run::run(&grove, &agent)))
        }
        Command::Run { reference: Some(one) } => run::run_on(&grove, &agent::read(&grove)?, &one),
        Command::Changed => run::keep_end(
            &grove,
            agent::read(&grove).and_then(|agent| run::take_waiting(&grove, &agent)),
        ),
        Command::Review => review::review(&grove),
        Command::List => review::list(&grove),
        Command::Status => status::status(&grove),
        Command::On => on::turn_on(&grove, &agent::read(&grove)?),
        Command::Serve | Command::Open(_) | Command::Url(_) => unreachable!("they were run above"),
    }
}

fn ask(grove: &Tg, agent: &Agent, reference: &str) -> Result<(), Failure> {
    let capture = grove.get(reference)?;
    if capture.path.is_empty() {
        return Err(Failure::Root);
    }
    let reading = Reading::of(grove)?;
    let places = question::list_places(&reading.tree);
    let answer = filing::ask(grove, agent, &capture, &places, &reading.suggestions, None)?;
    let judged = filing::judge(grove, &capture, &reading.tree, &answer);
    let form = judged.as_ref().ok();
    print(&format!(
        "{:#}",
        json!({"capture": capture.path, "answer": answer, "form": form})
    ))?;
    judged.map(|_| ())
}

fn print(line: &str) -> Result<(), Failure> {
    writeln!(io::stdout(), "{line}").map_err(Failure::Output)
}

fn from_tg(variable: &'static str) -> Result<PathBuf, Failure> {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .ok_or(Failure::NotFromTg(variable))
}
