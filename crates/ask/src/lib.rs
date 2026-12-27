//! Asking a model about a record: a command the person configured, or a model that Ollama runs on this computer.
//!
//! The model is given a copy of the record's files and nothing else of the graph. Whether an agent may be asked at all
//! is found out first, by [`Agent::prepare`], so that nothing is copied for one that may not.

#![forbid(unsafe_code)]

mod command;
mod embedding;
mod given;
mod material;
mod ollama;

pub use embedding::Embedder;
pub use given::Given;

use serde::Serialize;
use serde_json::Value;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

/// Who is asked about a graph's files. As JSON it is what the person's configuration says: `{"agent": [...]}` or
/// `{"ollama": "..."}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum Agent {
    /// A command and its arguments, started in a folder that holds the record. It answers on its output.
    #[serde(rename = "agent")]
    Command(Vec<String>),
    /// A model that Ollama runs on this computer, by its name there.
    #[serde(rename = "ollama")]
    Ollama(String),
}

/// What this computer is called where files are said to stay on it.
const THIS_COMPUTER: &str = if cfg!(target_os = "macos") {
    "this Mac"
} else {
    "this computer"
};

/// What is asked.
pub struct Question {
    pub text: String,
    /// The JSON Schema of the answer. A model of Ollama is held to it; a command gets it in place of `{schema}`.
    pub schema: Value,
}

/// An agent that may be given files.
pub struct Ready<'a>(Kind<'a>);

enum Kind<'a> {
    Command(&'a [String]),
    Ollama(ollama::Model),
}

#[derive(Debug, thiserror::Error)]
pub enum Failure {
    #[error("cannot run the agent {command:?}: {source}")]
    Start { command: String, source: io::Error },
    #[error("the agent {command:?} failed: {status}{output}")]
    End {
        command: String,
        status: ExitStatus,
        /// What it said on its output, on a line of its own; or nothing.
        output: String,
    },
    /// What Ollama can't do, or didn't.
    #[error("{0}")]
    Ollama(String),
    #[error("the file and the places of the graph are too much for a model on this computer")]
    TooMuch,
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
}

impl Agent {
    /// Where a graph's files go when it is asked, in the words every surface says it with: they stay on this computer
    /// with a model here, and go to a command, which may send them on. A command is said by its program's name alone,
    /// as its arguments may hold anything.
    pub fn destination(&self) -> Value {
        match self {
            Agent::Command(command) => {
                let program = command.first().map(String::as_str).unwrap_or_default();
                let name = Path::new(program).file_name().unwrap_or_default();
                serde_json::json!({"kind": "goes", "to": name.to_string_lossy()})
            }
            Agent::Ollama(_) => serde_json::json!({"kind": "stays", "on": THIS_COMPUTER}),
        }
    }

    /// Refuses a model that Ollama would ask its servers about.
    pub fn prepare(&self) -> Result<Ready<'_>, Failure> {
        Ok(Ready(match self {
            Agent::Command(command) => Kind::Command(command),
            Agent::Ollama(model) => Kind::Ollama(ollama::Model::find(model)?),
        }))
    }
}

impl Ready<'_> {
    /// Asks the question and returns what the agent answered as it is, which should be JSON.
    pub fn ask(&self, given: &Given, question: &Question) -> Result<Vec<u8>, Failure> {
        match &self.0 {
            Kind::Command(command) => command::run(command, given, question),
            Kind::Ollama(model) => model.ask(given, question),
        }
    }
}

/// Names the path an IO error is about.
fn io_error(path: &Path) -> impl FnOnce(io::Error) -> Failure {
    let path = path.to_path_buf();
    move |source| Failure::Io { path, source }
}
