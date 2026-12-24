//! `grove classify`: asks an agent where a file belongs in a graph and what it is.
//!
//! An extension of `grove`, which starts it with the graph and itself in the environment. It knows the graph only
//! through `grove`, but for the text of a file in the inbox, which no command of `grove` gives. The agent is the
//! graph's, which `grove ask` asks, and what it answers is a claim: `grove` judges whether the graph could take it.

#![forbid(unsafe_code)]

mod agent;
mod correction;
mod filing;
mod graph;
mod on;
mod page;
mod question;
mod review;
mod run;
mod status;
mod tell;

use agent::Agent;
use clap::{Parser, Subcommand};
use graph::{Refusal, Tg};
use serde_json::{Value, json};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// What `--describe` prints: what `grove` and its apps know of this extension.
fn describe() -> Value {
    json!({
        "api": 1,
        "title": "Classifier",
        "about": "Files what is in a graph's inbox with the help of an agent",
        "scope": "graph",
        "serves": true,
        "page": true,
        "shareable": true,
        "status": true,
    })
}

/// Files what is in a graph's inbox with the help of an agent. Run it as `grove classify`.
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
    /// File what waits in the inbox: each capture goes to its place when the agent is sure, and stays with why when not.
    /// Or describe what is in its place already: give each record a type and fields, and leave its name and place alone.
    Run {
        /// One capture to take, such as `Inbox/scan0042`, also one that failed or wasn't sure before; or a folder to
        /// describe, with all below it that has no type. Default: all that wait in the inbox.
        #[arg(value_name = "REF")]
        reference: Option<String>,
    },
    /// File what waits in the inbox as `run` does, and print only how many were taken. `grove serve` runs it at each
    /// change, and keeps what it prints in its log: no names, and nothing the agent said.
    Changed,
    /// Go over what was filed or described, and what wasn't: accept it, correct it or send it back.
    Review,
    /// Print what there is to go over, as JSON, in the order the review goes.
    List,
    /// Do what `a` does in the review: confirm a record as it is, after filing it by its answer when it isn't filed.
    /// Prints its path, as JSON.
    Accept {
        /// The record, by its path, as `list` gave it.
        path: String,
        /// The revision `list` gave; the record is refused if it has changed since.
        #[arg(long)]
        revision: String,
    },
    /// Do what `b` does in the review: put a filed record back in the inbox, with its answer kept. Prints its path,
    /// as JSON.
    Back {
        /// The record, by its path, as `list` gave it.
        path: String,
        /// The revision `list` gave; the record is refused if it has changed since.
        #[arg(long)]
        revision: String,
    },
    /// Do what `r` does in the review: ask the agent again about a record that failed. Prints what `run` prints.
    Retry {
        /// The record, by its path, as `list` gave it.
        path: String,
    },
    /// Do what `c` does in the review, with the text in place of the editor: `--draft` prints the text the editor
    /// would get, and `--revision` reads it as corrected on its input and settles the record by it. Prints its path,
    /// as JSON.
    Correct {
        /// The record, by its path, as `list` gave it.
        path: String,
        /// Print the correction text, and nothing else.
        #[arg(long, conflicts_with = "revision")]
        draft: bool,
        /// Read the corrected text on the input. The revision `list` gave; the record is refused if it has changed
        /// since.
        #[arg(long, required_unless_present = "draft")]
        revision: Option<String>,
    },
    /// Print where this graph's captures go and how many wait, are unsure, failed, and are filed but not gone over, as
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
    // Asked before there is a graph, and no command for a person.
    if std::env::args().nth(1).is_some_and(|first| first == "--describe") {
        return print(&format!("{:#}", describe())).map_or(1, |()| 0);
    }
    let command = Cli::parse().command;
    // Their refusals are one sentence, also when `grove` gave them as JSON.
    let is_step = matches!(
        command,
        Command::Accept { .. } | Command::Back { .. } | Command::Retry { .. } | Command::Correct { .. }
    );
    // What the service runs goes to its log.
    let is_logged = matches!(command, Command::Changed);
    match execute(command) {
        Ok(()) => 0,
        Err(failure) => {
            let line = match &failure {
                _ if is_logged => format!("grove classify: {}. grove classify status says more", failure.kind()),
                Failure::Tg { code: 3 | 4, message } if is_step => {
                    Refusal::read(message).map_or_else(|| message.clone(), Refusal::reason)
                }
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
        Command::Accept { path, revision } => print_path(&review::accept_one(&grove, &path, &revision)?),
        Command::Back { path, revision } => print_path(&review::back_one(&grove, &path, &revision)?),
        Command::Retry { path } => review::retry_one(&grove, &path),
        Command::Correct {
            path, revision: None, ..
        } => {
            // The text ends its own last line.
            write!(io::stdout(), "{}", review::draft_one(&grove, &path)?).map_err(Failure::Output)
        }
        Command::Correct {
            path,
            revision: Some(revision),
            ..
        } => {
            let mut text = String::new();
            io::stdin().read_to_string(&mut text).map_err(Failure::Input)?;
            print_path(&review::correct_one(&grove, &path, &revision, &text)?)
        }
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
    let tree = grove.tree()?;
    let places = question::list_places(&tree);
    let mut answer = filing::ask(grove, agent, &capture, &places)?;
    let judged = filing::judge(grove, &capture, &places, &mut answer);
    print(&format!("{:#}", json!({"capture": capture.path, "answer": answer})))?;
    judged
}

/// Where a record is after a step of the review, as JSON.
fn print_path(path: &str) -> Result<(), Failure> {
    print(&format!("{:#}", json!({ "path": path })))
}

fn print(line: &str) -> Result<(), Failure> {
    writeln!(io::stdout(), "{line}").map_err(Failure::Output)
}

fn from_tg(variable: &'static str) -> Result<PathBuf, Failure> {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .ok_or(Failure::NotFromTg(variable))
}
