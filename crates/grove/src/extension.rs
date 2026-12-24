//! What an extension is: the program `grove-<name>`, and what it says of itself when asked with `--describe`.
//!
//! Asking runs the program, so only those beside the real `grove` are asked, and those the person's configuration
//! names. No other that happens to be on the PATH is.

use crate::access::{self, Chain};
use crate::config::Config;
use crate::{API, Failure, secret};
use rustix::process::{Pid, Signal, kill_process_group};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

/// The descriptions this `grove` knows how to read.
const DESCRIPTIONS: u64 = 1;

/// How long an extension may take to describe itself, or to say its status.
const ANSWERS_WITHIN: Duration = Duration::from_secs(5);

/// The most that is read of an answer.
const LONGEST_ANSWER: u64 = 1 << 20;

/// What `grove-<name> --describe` prints. Keys that aren't known are ignored.
#[derive(Clone, Deserialize, Serialize)]
pub struct Description {
    pub api: u64,
    pub title: String,
    pub about: String,
    pub scope: Scope,
    /// It has a `serve` that runs until stopped.
    #[serde(default)]
    pub serves: bool,
    /// Its `url` prints an address that opens it.
    #[serde(default)]
    pub page: bool,
    /// Its page may be opened from another computer: it keeps to the graphs that the request's `Grove-Graphs` names.
    #[serde(default)]
    pub shareable: bool,
    /// Its `status` says how many things wait for the person.
    #[serde(default)]
    pub status: bool,
    /// What must be there before it can be on.
    #[serde(default)]
    pub needs: Vec<Need>,
    /// The arguments of the command that asks for what it needs, in a terminal.
    #[serde(default)]
    pub setup: Vec<String>,
    #[serde(default)]
    pub actions: Vec<Action>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Runs outside any graph.
    Person,
    /// Runs on a graph.
    Graph,
}

/// A key of the extension's table in the configuration, or a secret of its own.
#[derive(Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Need {
    Config { config: String, title: String },
    Secret { secret: String, title: String },
}

impl Need {
    pub fn title(&self) -> &str {
        let (Need::Config { title, .. } | Need::Secret { title, .. }) = self;
        title
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Action {
    pub title: String,
    pub run: Vec<String>,
}

/// An extension that was asked what it is, or why it can't be used.
pub type Asked = Result<Description, Unusable>;

#[derive(Debug, thiserror::Error)]
pub enum Unusable {
    #[error("it needs a newer grove: its description is of version {0}, and this grove knows version {DESCRIPTIONS}")]
    Newer(u64),
    #[error("{0}")]
    Fault(String),
}

impl Unusable {
    pub fn gone(name: &str) -> Unusable {
        Unusable::Fault(format!("there is no grove-{name} beside grove or on the PATH"))
    }
}

/// Whether this can be the name of an extension or a secret, and nothing more, such as a path.
pub fn is_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}

/// The folder of the running `grove`, its links followed, so one linked from elsewhere finds the extensions that came
/// with it.
fn own_folder() -> Option<PathBuf> {
    let real = std::env::current_exe().ok()?.canonicalize().ok()?;
    real.parent().map(Path::to_path_buf)
}

fn is_program(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|found| found.is_file() && found.permissions().mode() & 0o111 != 0)
}

fn find_beside(name: &str) -> Option<PathBuf> {
    own_folder()
        .map(|folder| folder.join(format!("grove-{name}")))
        .filter(|path| is_program(path))
}

/// The program of the extension: beside `grove`, or the first on the PATH.
pub fn find(name: &str) -> Option<PathBuf> {
    find_beside(name).or_else(|| {
        let path = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&path)
            // An empty one is the current folder.
            .map(|folder| Path::new(".").join(folder).join(format!("grove-{name}")))
            .find(|path| is_program(path))
    })
}

/// The names of the programs beside `grove`.
pub fn list_beside() -> BTreeSet<String> {
    let entries = own_folder().and_then(|folder| std::fs::read_dir(folder).ok());
    entries
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| Some(entry.file_name().to_str()?.strip_prefix("grove-")?.to_owned()))
        .filter(|name| is_name(name) && find_beside(name).is_some())
        .collect()
}

/// The command that runs an extension's program, which tells it who it is and which `grove` to call.
pub fn command(program: &Path, name: &str, root: Option<&Path>, chain: &Chain) -> Result<Command, Failure> {
    let bin = std::env::current_exe().map_err(Failure::OwnPath)?;
    let mut command = Command::new(program);
    command
        .env("GROVE_BIN", bin)
        .env("GROVE_API", API)
        .env(access::VARIABLE, chain.then(name).as_variable());
    match root {
        Some(root) => command.env("GROVE_ROOT", root),
        // One it was given is of the extension that ran this `grove`.
        None => command.env_remove("GROVE_ROOT"),
    };
    Ok(command)
}

/// Asks the program what it is.
pub fn describe(program: &Path, name: &str) -> Asked {
    #[derive(Deserialize)]
    struct Api {
        api: u64,
    }
    let mut command = command(program, name, None, &Chain::given()).map_err(|e| Unusable::Fault(e.to_string()))?;
    let answer =
        ask(command.arg("--describe")).map_err(|why| Unusable::Fault(format!("it doesn't describe itself: {why}")))?;
    let unread = |e: serde_json::Error| Unusable::Fault(format!("its description can't be read: {e}"));
    let Api { api } = serde_json::from_slice(&answer).map_err(unread)?;
    if api > DESCRIPTIONS {
        return Err(Unusable::Newer(api));
    }
    serde_json::from_slice(&answer).map_err(unread)
}

/// Asks each of the names that has a program what it is, all at once. A name without one is left out.
pub fn describe_all<'a>(names: impl IntoIterator<Item = &'a str>) -> BTreeMap<String, Asked> {
    thread::scope(|scope| {
        let asked: Vec<_> = names
            .into_iter()
            .filter(|name| is_name(name))
            .filter_map(|name| Some((name, find(name)?)))
            .map(|(name, program)| (name, scope.spawn(move || describe(&program, name))))
            .collect();
        asked
            .into_iter()
            .map(|(name, asked)| {
                let asked = asked
                    .join()
                    .unwrap_or_else(|_| Err(Unusable::Fault("asking it failed".to_owned())));
                (name.to_owned(), asked)
            })
            .collect()
    })
}

/// Runs the command to its end and returns what it prints. One that takes too long is stopped, with all
/// it started.
pub fn ask(command: &mut Command) -> Result<Vec<u8>, String> {
    let until = Instant::now() + ANSWERS_WITHIN;
    let late = || format!("no answer in {} seconds", ANSWERS_WITHIN.as_secs());
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        // A group of its own, so that what it started can be stopped with it.
        .process_group(0)
        .spawn()
        .map_err(|e| e.to_string())?;
    let (sender, answer) = mpsc::channel();
    if let Some(stdout) = child.stdout.take() {
        // Not waited for: what the command started may hold its output open for longer.
        thread::spawn(move || {
            let mut said = Vec::new();
            let read = stdout.take(LONGEST_ANSWER).read_to_end(&mut said);
            let _ = sender.send(read.map(|_| said));
        });
    }
    let answer = answer.recv_timeout(ANSWERS_WITHIN);
    let status = loop {
        // Before it is waited for: the group's number is its own only until then.
        if answer.is_err() {
            break Err(late());
        }
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if Instant::now() >= until => break Err(late()),
            Ok(None) => thread::sleep(Duration::from_millis(5)),
            Err(e) => break Err(e.to_string()),
        }
    };
    if status.is_err() {
        let _ = kill_process_group(Pid::from_child(&child), Signal::KILL);
        let _ = child.wait();
    }
    let status = status?;
    if !status.success() {
        return Err(format!("ended with {status}"));
    }
    answer.map_err(|_| late())?.map_err(|e| e.to_string())
}

/// What the extension needs and isn't there. A secret the Keychain can't tell of counts as there: the extension says
/// better what is wrong with it.
pub fn find_missing(description: &Description, name: &str, config: &Config) -> Vec<Need> {
    let is_there = |need: &Need| match need {
        Need::Config { config: key, .. } => match config.table(name).and_then(|table| table.get(key)) {
            None => false,
            Some(toml::Value::String(text)) => !text.is_empty(),
            Some(toml::Value::Array(values)) => !values.is_empty(),
            Some(_) => true,
        },
        Need::Secret { secret, .. } => secret::has(name, secret).unwrap_or(true),
    };
    description
        .needs
        .iter()
        .filter(|need| !is_there(need))
        .cloned()
        .collect()
}

/// What is missing and what to run, as a sentence's end.
pub fn say_missing(description: &Description, name: &str, missing: &[Need]) -> String {
    let titles: Vec<_> = missing.iter().map(Need::title).collect();
    let run = if description.setup.is_empty() {
        String::new()
    } else {
        format!(". Run grove {name} {}", description.setup.join(" "))
    };
    format!("it needs {}{run}", titles.join(", "))
}

/// Whether the extension a person or a program runs with these arguments runs outside any graph. One that is neither
/// beside `grove` nor in the configuration isn't asked, and runs on a graph.
pub fn runs_outside(home: &Path, name: &str, first: Option<&str>, has_graph: bool) -> Result<bool, Failure> {
    let is_configured = || Config::read(home).is_ok_and(|config| config.names().contains(name));
    let known = find_beside(name).or_else(|| find(name).filter(|_| is_configured()));
    let Some(program) = known else {
        return Ok(false);
    };
    if matches!(first, Some("serve" | "url" | "--describe")) {
        return Ok(true);
    }
    // Who names a graph means it, and needn't wait for the answer.
    if has_graph {
        return Ok(false);
    }
    match describe(&program, name) {
        // What opens its page is about no graph, as `url` is.
        Ok(description) => Ok(description.scope == Scope::Person || (description.page && first == Some("open"))),
        Err(newer @ Unusable::Newer(_)) => Err(Failure::Denied {
            code: "unsupported",
            message: format!("grove-{name} can't be run: {newer}"),
        }),
        // It may still be run by hand.
        Err(Unusable::Fault(_)) => Ok(false),
    }
}
