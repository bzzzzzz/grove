//! `grove`, run as a command: the only way the mirror reaches the graph.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::GraphError;

/// A graph and the `grove` that reads and writes it.
#[derive(Clone, Debug)]
pub struct Grove {
    binary: PathBuf,
    root: PathBuf,
}

impl Grove {
    pub fn new(binary: impl Into<PathBuf>, root: impl Into<PathBuf>) -> Self {
        Self {
            binary: binary.into(),
            root: root.into(),
        }
    }

    /// Makes a graph of the existing, empty folder `root`.
    pub fn init(binary: impl Into<PathBuf>, root: impl Into<PathBuf>) -> Result<Self, GraphError> {
        let grove = Self::new(binary, root);
        grove.run(&["init".as_ref(), grove.root.as_os_str()], false, &[])?;
        Ok(grove)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The whole graph, as `grove tree ""` prints it.
    pub fn tree(&self) -> Result<Value, GraphError> {
        self.json(&["tree".as_ref(), "".as_ref()], &[])
    }

    /// The record at `path`, as `grove get` prints it.
    pub fn get(&self, path: &str) -> Result<Value, GraphError> {
        self.json(&["get".as_ref(), path.as_ref()], &[])
    }

    /// What `grove check ""` finds wrong with the graph.
    pub fn check(&self) -> Result<Value, GraphError> {
        self.json(&["check".as_ref(), "".as_ref()], &[])
    }

    /// Applies `edits`, all or none.
    pub fn apply(&self, edits: &[Value]) -> Result<(), GraphError> {
        let body = format!(
            "[{}]",
            edits.iter().map(action_first).collect::<Result<Vec<_>, _>>()?.join(",")
        );
        self.run(&["apply".as_ref()], true, body.as_bytes())?;
        Ok(())
    }

    fn json(&self, args: &[&std::ffi::OsStr], stdin: &[u8]) -> Result<Value, GraphError> {
        let output = self.run(args, true, stdin)?;
        serde_json::from_slice(&output).map_err(GraphError::Json)
    }

    fn run(&self, args: &[&std::ffi::OsStr], in_graph: bool, stdin: &[u8]) -> Result<Vec<u8>, GraphError> {
        let mut command = Command::new(&self.binary);
        if in_graph {
            command.arg("--graph").arg(&self.root);
        }
        let mut child = command
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|source| self.spawn_error(source))?;
        // `grove` reads all its input before it prints, so writing it first can't block on a full pipe.
        if let Some(mut pipe) = child.stdin.take() {
            pipe.write_all(stdin).map_err(|source| self.spawn_error(source))?;
        }
        let output = child.wait_with_output().map_err(|source| self.spawn_error(source))?;
        if output.status.success() {
            return Ok(output.stdout);
        }
        Err(GraphError::Grove {
            command: args
                .first()
                .map(|arg| arg.to_string_lossy().into_owned())
                .unwrap_or_default(),
            status: output.status.to_string(),
            output: format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ),
        })
    }

    fn spawn_error(&self, source: std::io::Error) -> GraphError {
        GraphError::Spawn {
            binary: self.binary.clone(),
            source,
        }
    }
}

/// What an edit does is named by its first key, and `serde_json` keeps keys in alphabetical order, so the edit is
/// written with that key first.
fn action_first(edit: &Value) -> Result<String, GraphError> {
    const ACTIONS: &[&str] = &[
        "create", "set", "unset", "add", "remove", "content", "move", "delete", "identify", "copy", "confirm",
    ];
    let Some(object) = edit.as_object() else {
        return serde_json::to_string(edit).map_err(GraphError::Json);
    };
    let first = object.keys().filter(|key| ACTIONS.contains(&key.as_str()));
    let rest = object.keys().filter(|key| !ACTIONS.contains(&key.as_str()));
    let mut parts = Vec::new();
    for key in first.chain(rest) {
        let key_text = serde_json::to_string(key).map_err(GraphError::Json)?;
        let value_text = serde_json::to_string(&object[key]).map_err(GraphError::Json)?;
        parts.push(format!("{key_text}:{value_text}"));
    }
    Ok(format!("{{{}}}", parts.join(",")))
}
