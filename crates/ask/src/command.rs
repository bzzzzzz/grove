//! Asking a command.

use crate::{Failure, Given, Question, io_error};
use serde_json::json;
use std::io::{Seek, Write};
use std::process::{Command, Stdio};

/// Runs the command in the folder, so an agent held to its own folder sees nothing more of the graph or the computer.
/// The question ends with the files there, as an agent that can only read files can't list them.
pub fn run(command: &[String], given: &Given, question: &Question) -> Result<Vec<u8>, Failure> {
    let text = format!(
        "{}\nThe files in your folder:\n{}\n",
        question.text,
        json!(given.files())
    );
    let temp = std::env::temp_dir();
    // A file, not a pipe: the agent may answer before it has read all of the question.
    let mut stdin = tempfile::tempfile().map_err(io_error(&temp))?;
    stdin
        .write_all(text.as_bytes())
        .and_then(|()| stdin.rewind())
        .map_err(io_error(&temp))?;

    let schema = question.schema.to_string();
    let args = command[1..]
        .iter()
        .map(|arg| if arg == "{schema}" { &schema } else { arg });
    let output = Command::new(&command[0])
        .args(args)
        .current_dir(given.folder())
        .stdin(Stdio::from(stdin))
        .stderr(Stdio::inherit())
        .output()
        .map_err(|source| Failure::Start {
            command: command[0].clone(),
            source,
        })?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    // Claude Code says on its output that it isn't signed in.
    let said = String::from_utf8_lossy(&output.stdout);
    Err(Failure::End {
        command: command[0].clone(),
        status: output.status,
        output: if said.trim().is_empty() {
            String::new()
        } else {
            format!("\n{}", said.trim())
        },
    })
}
