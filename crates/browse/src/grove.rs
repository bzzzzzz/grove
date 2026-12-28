//! The graphs, read through `$GROVE_BIN` and its JSON.

use serde::Deserialize;
use serde_json::Value;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, PoisonError};
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, Command};

/// The `grove` the extension was run by.
#[derive(Clone)]
pub struct Grove {
    bin: PathBuf,
}

/// A graph as `grove graphs` prints it.
#[derive(Clone, Deserialize)]
pub struct Graph {
    pub name: String,
    pub root: PathBuf,
    pub usable: bool,
    #[serde(default)]
    pub problem: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum GroveError {
    /// Refused as `not_found` (exit 4).
    #[error("{0}")]
    NotFound(String),
    /// Refused for another code (exit 3), such as `ambiguous`.
    #[error("{message}")]
    Refused { code: String, message: String },
    /// Anything else: what `grove` said, and the command and status, which alone are fit for the log.
    #[error("{said}")]
    Failed {
        command: String,
        status: String,
        said: String,
    },
    #[error("cannot run grove: {0}")]
    Spawn(io::Error),
    #[error("grove printed what isn't the JSON expected: {0}")]
    Json(serde_json::Error),
}

impl GroveError {
    /// What the log may say: never what `grove` printed, as it names records, and a record's name is its title.
    pub fn loggable(&self) -> String {
        match self {
            GroveError::NotFound(_) => "not found".to_owned(),
            GroveError::Refused { code, .. } => format!("refused as {code}"),
            GroveError::Failed { command, status, .. } => format!("grove {command} failed ({status})"),
            GroveError::Spawn(source) => format!("cannot run grove: {source}"),
            GroveError::Json(_) => "grove printed what isn't the JSON expected".to_owned(),
        }
    }
}

/// A refusal as `grove` prints it.
#[derive(Deserialize)]
struct Refusal {
    code: String,
    message: String,
}

impl Grove {
    pub fn new(bin: PathBuf) -> Grove {
        Grove { bin }
    }

    /// Runs `grove` with `args` and reads what it prints as JSON.
    async fn run(&self, command: &str, args: Vec<OsString>) -> Result<Value, GroveError> {
        self.run_with(command, args, &[]).await
    }

    /// The same, with `input` on its standard input.
    async fn run_with(&self, command: &str, args: Vec<OsString>, input: &[u8]) -> Result<Value, GroveError> {
        let mut child = start(
            Command::new(&self.bin)
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped()),
        )?;
        if let Some(mut stdin) = child.stdin.take() {
            // `grove` may refuse without reading it, and says why. Dropped here, which ends the input.
            let _ = stdin.write_all(input).await;
        }
        let output = child.wait_with_output().await.map_err(GroveError::Spawn)?;
        if output.status.success() {
            return serde_json::from_slice(&output.stdout).map_err(GroveError::Json);
        }
        // A refusal is printed as JSON on stderr; anything else as `grove: <message>`.
        let refusal = serde_json::from_slice::<Refusal>(&output.stderr)
            .or_else(|_| serde_json::from_slice::<Refusal>(&output.stdout))
            .ok();
        match (output.status.code(), refusal) {
            (Some(4), Some(refusal)) => Err(GroveError::NotFound(refusal.message)),
            (Some(3), Some(refusal)) => Err(GroveError::Refused {
                code: refusal.code,
                message: refusal.message,
            }),
            (_, refusal) => Err(GroveError::Failed {
                command: command.to_owned(),
                status: output.status.to_string(),
                said: refusal.map(|refusal| refusal.message).unwrap_or_else(|| {
                    let said = String::from_utf8_lossy(&output.stderr);
                    said.trim().trim_start_matches("grove: ").to_owned()
                }),
            }),
        }
    }

    /// `grove watch` on the graph, which says on its standard output that the graph changed, and ends when it is dropped.
    pub fn watch(&self, root: &Path) -> Result<Child, GroveError> {
        start(
            Command::new(&self.bin)
                .arg("--graph")
                .arg(root)
                .arg("watch")
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                // It may name the graph's folder, which isn't for the log.
                .stderr(Stdio::null())
                .kill_on_drop(true),
        )
    }

    /// The graphs of the configuration, in its order.
    pub async fn graphs(&self) -> Result<Vec<Graph>, GroveError> {
        let value = self.run("graphs", vec!["graphs".into()]).await?;
        serde_json::from_value(value).map_err(GroveError::Json)
    }

    /// `grove --graph <root> <command> [options] -- <reference>`.
    async fn on(&self, root: &Path, command: &str, options: &[&str], reference: &str) -> Result<Value, GroveError> {
        let mut args: Vec<OsString> = vec!["--graph".into(), root.into(), command.into()];
        args.extend(options.iter().map(OsString::from));
        args.extend(["--".into(), reference.into()]);
        self.run(command, args).await
    }

    /// The record at `path`, as `grove get` prints it.
    pub async fn get(&self, root: &Path, path: &str) -> Result<Value, GroveError> {
        self.on(root, "get", &[], path).await
    }

    /// What holds at the record at `path`, its declarations among it, as `grove describe` prints it.
    pub async fn describe(&self, root: &Path, path: &str) -> Result<Value, GroveError> {
        self.on(root, "describe", &[], path).await
    }

    /// Makes `edits` as the person, unless the record at `path` has changed since `revision`, as `grove apply` does.
    /// `reason` is the message of the commit, in a graph that commits its changes.
    pub async fn apply(
        &self,
        root: &Path,
        path: &str,
        revision: &str,
        edits: &Value,
        reason: &str,
    ) -> Result<Value, GroveError> {
        let args = vec![
            "--graph".into(),
            root.into(),
            "apply".into(),
            "--as=person".into(),
            format!("--revision={path}={revision}").into(),
            format!("--reason={reason}").into(),
        ];
        self.run_with("apply", args, edits.to_string().as_bytes()).await
    }

    /// The record at `path` and its children, as `grove tree --depth 1` prints them.
    pub async fn children(&self, root: &Path, path: &str) -> Result<Value, GroveError> {
        self.on(root, "tree", &["--depth", "1"], path).await
    }

    /// The record at `path` and every record below it, as `grove tree` prints them.
    pub async fn tree(&self, root: &Path, path: &str) -> Result<Value, GroveError> {
        self.on(root, "tree", &[], path).await
    }

    /// The records where every word of `text` appears, best first, as `grove search` prints them.
    pub async fn search(&self, root: &Path, text: &str) -> Result<Value, GroveError> {
        self.on(root, "search", &[], text).await
    }

    /// The records a query matches.
    pub async fn query(&self, root: &Path, query: &str) -> Result<Value, GroveError> {
        self.on(root, "query", &[], query).await
    }
}

/// Starts a program, one at a time. macOS can't make a pipe that other programs don't get in one step, so a `grove watch`
/// started at the same moment could hold the end of another's output, which would then never end.
fn start(command: &mut Command) -> Result<Child, GroveError> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    command.spawn().map_err(GroveError::Spawn)
}

/// A query for the records named `name`, compared by key, as a wikilink finds its record. Two are enough to tell that
/// the name is ambiguous.
pub fn named(name: &str) -> String {
    format!("where name = {} limit 2", quoted(name))
}

/// A query for the records named `name` whose file has the extension `extension`, as a wikilink with an extension
/// finds its record.
pub fn named_with_extension(name: &str, extension: &str) -> String {
    format!(
        "where name = {} and extension = {} limit 2",
        quoted(name),
        quoted(extension)
    )
}

/// `text` as a string of the query language.
fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;
    use std::time::Duration;

    #[tokio::test(flavor = "multi_thread")]
    async fn what_grove_prints_ends_while_a_watch_starts() {
        // `echo` prints its arguments, and `yes` goes on as a watch does.
        let grove = |bin: &str| Grove::new(bin.into());
        for _ in 0..300 {
            let watch = tokio::spawn({
                let yes = grove("/usr/bin/yes");
                async move { yes.watch(Path::new("graph")) }
            });
            let read = tokio::spawn({
                let echo = grove("/bin/echo");
                async move { echo.run("echo", vec!["1".into()]).await }
            });
            let read = tokio::time::timeout(Duration::from_secs(10), read).await;
            drop(watch.await.expect("it starts"));
            assert_eq!(read.expect("it ends").expect("it runs").expect("a number"), 1);
        }
    }

    #[gtest]
    fn a_name_is_quoted_in_the_query() {
        expect_that!(
            named(r#"say "hi" \ o"#),
            eq(r#"where name = "say \"hi\" \\ o" limit 2"#)
        );
        expect_that!(
            named_with_extension("re\"port", "pdf"),
            eq(r#"where name = "re\"port" and extension = "pdf" limit 2"#)
        );
    }
}
