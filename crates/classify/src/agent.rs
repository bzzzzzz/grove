//! The graph's agent, a command or a model on this computer, as `grove` knows it and asks it.

use crate::Failure;
use crate::graph::Tg;
use serde::Deserialize;
use serde_json::{Value, json};
use std::fmt;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// Who `grove ask` asks about the graph's files. The person names it in their configuration.
#[derive(Deserialize)]
pub enum Agent {
    /// A command and its arguments.
    #[serde(rename = "agent")]
    Command(Vec<String>),
    /// A model that Ollama runs on this computer, by its name there.
    #[serde(rename = "ollama")]
    Ollama(String),
}

impl fmt::Display for Agent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Agent::Command(command) => f.write_str(&command.join(" ")),
            Agent::Ollama(model) => write!(f, "{model}, by Ollama on this computer"),
        }
    }
}

impl Agent {
    /// Who it is, for the page: only the program's name, as its arguments may hold anything.
    pub fn name(&self) -> String {
        match self {
            Agent::Command(command) => {
                let program = command.first().map(String::as_str).unwrap_or_default();
                let name = std::path::Path::new(program).file_name().unwrap_or_default();
                name.to_string_lossy().into_owned()
            }
            Agent::Ollama(model) => format!("{model}, on this computer"),
        }
    }

    /// Where the graph's files go when it is asked, for the page: they stay on this computer with a model here, and go
    /// to a command, which may send them on. Read `from_elsewhere`, on another computer, this one is said by its name.
    pub fn destination(&self, from_elsewhere: bool) -> Value {
        match self {
            Agent::Command(_) => json!({"kind": "goes", "to": self.name()}),
            Agent::Ollama(_) if from_elsewhere => json!({"kind": "stays", "on": own_name()}),
            Agent::Ollama(_) => json!({"kind": "stays", "on": THIS_COMPUTER}),
        }
    }
}

/// What this computer is called where files are said to stay on it.
const THIS_COMPUTER: &str = if cfg!(target_os = "macos") {
    "this Mac"
} else {
    "this computer"
};

/// The name of this computer, as `hostname` has it without its domain; "the computer that has it" when it says none.
fn own_name() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        let said = Command::new("hostname").stdin(Stdio::null()).output().ok();
        let name = said.map(|output| String::from_utf8_lossy(&output.stdout).into_owned());
        let name = name
            .as_deref()
            .and_then(|name| name.trim().split('.').next())
            .unwrap_or_default();
        if name.is_empty() {
            "the computer that has it".to_owned()
        } else {
            name.to_owned()
        }
    })
}

/// What the agent is asked about, and gets.
#[derive(Clone, Copy)]
pub enum Subject<'a> {
    /// A record, by its path: a copy of its files.
    Record(&'a str),
    /// A text, as the file [`SAMPLE`].
    Sample(&'a str),
}

/// The name of the file that `grove ask` gives a sample as.
pub const SAMPLE: &str = "sample.txt";

/// The agent this graph has.
pub fn read(grove: &Tg) -> Result<Agent, Failure> {
    grove
        .call(&["ask", "--who"], &Value::Null)
        .map_err(|failure| match failure {
            Failure::Tg { code, message } => explain(code, message),
            other => other,
        })
}

/// Asks the question and returns what the agent answered, which should be JSON.
pub fn ask(grove: &Tg, subject: Subject, question: &str, schema: &Value) -> Result<Vec<u8>, Failure> {
    let mut asked = json!({"question": question, "schema": schema});
    match subject {
        Subject::Record(path) => asked["record"] = json!(path),
        Subject::Sample(text) => asked["sample"] = json!(text),
    }
    grove.ask(&asked)?.map_err(|unanswered| {
        let failure = explain(unanswered.code, unanswered.refusal);
        match failure {
            // It wasn't shown, so why the agent failed may be nowhere else.
            Failure::AgentFailed(message) if !unanswered.unshown.is_empty() => {
                Failure::AgentFailed(format!("{message}\n{}", unanswered.unshown))
            }
            other => other,
        }
    })
}

/// Why `grove ask` failed, from its exit code and what it printed: about the agent, or as any other command of `grove`.
fn explain(code: u8, printed: String) -> Failure {
    #[derive(Deserialize)]
    struct Refused {
        code: String,
        message: String,
    }
    let Ok(Refused { code: kind, message }) = serde_json::from_str(&printed) else {
        return Failure::Tg { code, message: printed };
    };
    match kind.as_str() {
        "no_agent" => Failure::NoAgent(message),
        "invalid_config" | "not_local" => Failure::Config(message),
        "agent_not_started" => Failure::AgentStart(message),
        "agent_failed" => Failure::AgentFailed(message),
        "ollama_failed" => Failure::Ollama(message),
        "too_much" => Failure::Unusable(message),
        _ => Failure::Tg { code, message: printed },
    }
}
