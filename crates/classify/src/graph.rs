//! The graph, through the commands of `grove`.

use crate::question::INBOX;
use crate::{Failure, io_error};
use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value, json};
use std::io::{self, BufRead, BufReader, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output, Stdio};
use std::thread;

/// The `grove` that started the extension, on the graph it was started for.
pub struct Tg {
    pub bin: PathBuf,
    pub root: PathBuf,
    /// Whether what the agent prints on its error output is kept back, as it may be about the record.
    pub quiet: bool,
}

/// A graph of the configuration that lists the classifier, as `grove graphs` prints it.
#[derive(Deserialize)]
pub struct Listed {
    pub name: String,
    pub root: PathBuf,
    /// Why it can't be used.
    pub problem: Option<String>,
    extensions: Vec<String>,
}

/// The graphs that list the classifier and that it may use, which `grove` knows by the chain it was started with.
pub fn list_graphs(bin: &Path) -> Result<Vec<Listed>, Failure> {
    let output = Command::new(bin).arg("graphs").output().map_err(io_error(bin))?;
    let mut listed: Vec<Listed> = serde_json::from_slice(&printed(output)?).map_err(Failure::TgAnswer)?;
    listed.retain(|graph| graph.extensions.iter().any(|name| name == "classify"));
    Ok(listed)
}

/// What a command of `grove` printed, or how it failed.
fn printed(output: Output) -> Result<Vec<u8>, Failure> {
    if !output.status.success() {
        return Err(Failure::Tg {
            code: code(output.status),
            message: String::from_utf8_lossy(&output.stderr).trim_end().to_owned(),
        });
    }
    Ok(output.stdout)
}

/// A `grove ask` that failed.
pub struct Unanswered {
    /// The exit code of `grove`.
    pub code: u8,
    /// What `grove` printed.
    pub refusal: String,
    /// The end of what the agent printed, when it was kept back.
    pub unshown: String,
}

/// How much is kept of what an agent printed, in characters: its end says why it failed.
const UNSHOWN: usize = 2_000;

/// What is needed of a record as `grove` prints it.
#[derive(Deserialize)]
pub struct Record {
    pub path: String,
    pub name: String,
    pub title: String,
    /// Changes with what is stored of the record, its content included.
    pub revision: String,
    /// The type somebody gave it.
    pub r#type: Option<String>,
    /// `None` for a folder with no text of its own.
    pub content: Option<Content>,
    /// The records in it, as `grove` refers to them.
    pub children: Vec<IgnoredAny>,
    #[serde(default)]
    pub origin: Origin,
    pub resolved: Resolved,
    /// The types and fields that hold from this record down, as `grove` prints them.
    pub declares: Option<Value>,
    #[serde(default, deserialize_with = "without_kept")]
    pub fields: Map<String, Value>,
    #[serde(default)]
    pub problems: Vec<Problem>,
}

/// `grove` prints the value of a field that isn't declared where the record is as `{"kept": <its kind>, "value": ...}`.
/// In the inbox that is most of them, and the value is what counts.
fn without_kept<'de, D: Deserializer<'de>>(fields: D) -> Result<Map<String, Value>, D::Error> {
    let fields: Map<String, Value> = Map::deserialize(fields)?;
    Ok(fields
        .into_iter()
        .map(|(field, value)| (field, unwrap_kept(value)))
        .collect())
}

fn unwrap_kept(value: Value) -> Value {
    match value {
        Value::Object(mut kept) if kept.contains_key("kept") && kept.contains_key("value") => {
            unwrap_kept(kept["value"].take())
        }
        Value::Object(group) => group
            .into_iter()
            .map(|(key, value)| (key, unwrap_kept(value)))
            .collect(),
        Value::Array(values) => values.into_iter().map(unwrap_kept).collect(),
        other => other,
    }
}

#[derive(Deserialize)]
pub struct Content {
    pub extension: String,
    #[serde(rename = "mediaType")]
    pub media_type: String,
    pub hash: String,
}

#[derive(Default, Deserialize)]
pub struct Origin {
    /// The parts an agent wrote and no person has confirmed.
    #[serde(default)]
    pub unconfirmed: Vec<String>,
}

impl Record {
    /// Whether it is in the inbox, at any depth.
    pub fn is_in_inbox(&self) -> bool {
        self.path.split_once('/').is_some_and(|(first, _)| first == INBOX)
    }

    /// The path of the place it is in. The root's is `/`.
    pub fn home(&self) -> &str {
        self.path.rsplit_once('/').map_or("/", |(home, _)| home)
    }

    /// Whether a person wrote the part: the type, or a field.
    pub fn is_by_person(&self, part: &str) -> bool {
        let is_set = match part {
            "type" => self.r#type.is_some(),
            field => self.fields.contains_key(field),
        };
        is_set && !self.origin.unconfirmed.iter().any(|unconfirmed| unconfirmed == part)
    }
}

#[derive(Deserialize)]
pub struct Resolved {
    pub name: String,
}

#[derive(Deserialize)]
pub struct Problem {
    pub code: String,
    pub message: String,
}

/// A record and those below it.
#[derive(Deserialize)]
pub struct Tree {
    pub record: Record,
    pub children: Vec<Tree>,
}

impl Tree {
    /// The record at the path, if it is this one or below it.
    pub fn find(&self, path: &str) -> Option<&Tree> {
        if self.record.path == path {
            return Some(self);
        }
        self.children.iter().find_map(|child| child.find(path))
    }
}

/// Why `grove` refused a command, as it prints it.
#[derive(Deserialize)]
pub struct Refusal {
    message: String,
    /// The errors the edits would add, if that is why.
    #[serde(default)]
    problems: Vec<Reported>,
}

impl Refusal {
    /// Reads what `grove` printed. `None` when it is no refusal.
    pub fn read(printed: &str) -> Option<Refusal> {
        serde_json::from_str(printed).ok()
    }

    /// The first error the edits would add, else the refusal's own message.
    pub fn reason(self) -> String {
        let first = self.problems.into_iter().next();
        first.map_or(self.message, |reported| reported.problem.message)
    }

    /// Whether the name a record was to get is another's in that place, or the place's own.
    pub fn is_name_taken(&self) -> bool {
        let codes = ["duplicate_key", "named_like_parent"];
        self.problems
            .iter()
            .any(|reported| codes.contains(&reported.problem.code.as_str()))
    }
}

#[derive(Deserialize)]
struct Reported {
    problem: Problem,
}

/// What an `apply` would change.
#[derive(Deserialize)]
struct Applied {
    changed: Vec<Record>,
}

impl Tg {
    pub fn get(&self, reference: &str) -> Result<Record, Failure> {
        self.call(&["get", "--", reference], &Value::Null)
    }

    pub fn tree(&self) -> Result<Tree, Failure> {
        self.call(&["tree"], &Value::Null)
    }

    /// Where the record is on disk: a file, or a folder when it holds others.
    pub fn find_file(&self, record: &Record) -> PathBuf {
        let home = record.path.rsplit_once('/').map_or("", |(home, _)| home);
        let folder = self.root.join(home);
        let file = record.content.as_ref().map(|content| match content.extension.as_str() {
            "" => folder.join(&record.name),
            extension => folder.join(format!("{}.{extension}", record.name)),
        });
        // A symlink of that name isn't the record: `grove` ignores it, and it may lead out of the graph.
        file.filter(|file| file.symlink_metadata().is_ok_and(|found| found.is_file()))
            .unwrap_or_else(|| folder.join(&record.name))
    }

    /// Applies the edits and returns the record the first one names, as it reads now, or `None` when they change nothing.
    pub fn apply(&self, edits: &[Value], options: &[&str]) -> Result<Option<Record>, Failure> {
        let args = [&["apply"], options].concat();
        let applied: Applied = self.call(&args, &json!(edits))?;
        // The records are in the order the edits name them.
        Ok(applied.changed.into_iter().next())
    }

    /// Runs `grove ask`, and returns the agent's answer as it gave it, or how it failed. What the agent prints on its
    /// error output shows as it comes, unless this is quiet.
    pub fn ask(&self, question: &Value) -> Result<Result<Vec<u8>, Unanswered>, Failure> {
        let mut child = self
            .command(&["ask"], question)?
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(io_error(&self.bin))?;
        let errors = child.stderr.take();
        // Beside the answer: a pipe that nobody reads stops who writes to it.
        let quiet = self.quiet;
        let errors = thread::spawn(move || {
            let mut unshown = String::new();
            let show = |text: &str| {
                if quiet {
                    unshown.push_str(text);
                    let extra = unshown.chars().count().saturating_sub(UNSHOWN);
                    unshown = unshown.chars().skip(extra).collect();
                } else {
                    // Nowhere to report a failure to print it.
                    let _ = io::stderr().write_all(text.as_bytes());
                }
            };
            let refusal = errors.map_or_else(String::new, |errors| pass_on(errors, show));
            (refusal, unshown.trim().to_owned())
        });
        let output = child.wait_with_output().map_err(io_error(&self.bin))?;
        let (refusal, unshown) = errors.join().unwrap_or_default();
        if output.status.success() {
            return Ok(Ok(output.stdout));
        }
        Ok(Err(Unanswered {
            code: code(output.status),
            refusal,
            unshown,
        }))
    }

    /// Has Grove.app show the notice.
    pub fn notify(&self, notice: &Value) -> Result<(), Failure> {
        self.output(&["notify"], notice).map(|_| ())
    }

    pub fn call<T: DeserializeOwned>(&self, args: &[&str], input: &Value) -> Result<T, Failure> {
        serde_json::from_slice(&self.output(args, input)?).map_err(Failure::TgAnswer)
    }

    /// What the command printed.
    fn output(&self, args: &[&str], input: &Value) -> Result<Vec<u8>, Failure> {
        printed(self.command(args, input)?.output().map_err(io_error(&self.bin))?)
    }

    /// A command of `grove` on the graph, with the input in a file: `grove` may end before it has read all of it.
    fn command(&self, args: &[&str], input: &Value) -> Result<Command, Failure> {
        let temp = std::env::temp_dir();
        let mut stdin = tempfile::tempfile().map_err(io_error(&temp))?;
        write!(stdin, "{input}")
            .and_then(|()| stdin.rewind())
            .map_err(io_error(&temp))?;
        let mut command = Command::new(&self.bin);
        command
            .arg("--graph")
            .arg(&self.root)
            .args(args)
            .stdin(Stdio::from(stdin));
        Ok(command)
    }
}

fn code(status: ExitStatus) -> u8 {
    status.code().and_then(|code| code.try_into().ok()).unwrap_or(1)
}

/// Shows each line, but for the last if it is `grove`'s refusal, which it returns. Without one it returns the last line,
/// shown as it is.
fn pass_on(errors: impl Read, mut show: impl FnMut(&str)) -> String {
    let mut errors = BufReader::new(errors);
    let (mut last, mut held) = (String::new(), false);
    loop {
        let mut line = Vec::new();
        // One that can't be read is the end.
        if errors.read_until(b'\n', &mut line).unwrap_or(0) == 0 {
            return last.trim_end().to_owned();
        }
        if held {
            show(&last);
        }
        last = String::from_utf8_lossy(&line).into_owned();
        // The agent may have left its own last line without an end. In the refusal no other quote is bare before `code`.
        let refusal = last.rfind("{\"code\":").map(|start| last.split_off(start));
        show(&last);
        held = refusal.is_some();
        if let Some(refusal) = refusal {
            last = refusal;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn a_refusal_is_found_behind_what_the_agent_printed() {
        let refusal = r#"{"code":"agent_failed","message":"it said {\"code\": 1}"}"#;

        expect_eq!(pass_on(format!("a\nb{refusal}\n").as_bytes(), |_| {}), refusal);
        expect_eq!(pass_on("a\nb\n".as_bytes(), |_| {}), "b");
        expect_eq!(pass_on("".as_bytes(), |_| {}), "");
    }

    #[gtest]
    fn kept_values_are_unwrapped_at_any_depth() {
        let kept = json!({"kept": "many", "value": [
            {"kept": "text", "value": "a"},
            {"kept": "group", "value": {"n": {"kept": "number", "value": 1.5}}},
        ]});

        expect_eq!(unwrap_kept(kept), json!(["a", {"n": 1.5}]));
        expect_eq!(unwrap_kept(json!({"to": {"path": "A"}})), json!({"to": {"path": "A"}}));
    }
}
