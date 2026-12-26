//! Graphs and extensions on another computer: what is asked of them is handed to `grove-remote`, which reaches it.
//! `grove` itself has no network code.

use crate::access::Chain;
use crate::cli::{Command, Who};
use crate::config::Elsewhere;
use crate::{Failure, extension};
use clap::ValueEnum;
use grove_elsewhere::command::{CaptureOptions, Command as Asked, Handed, Writer};
use grove_elsewhere::{GIVEN_SERVER, REMOTE};
use serde_json::Value;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Output, Stdio};

/// Whether the environment names the computer whose graphs to use.
pub fn is_server_given() -> bool {
    std::env::var_os(GIVEN_SERVER).is_some_and(|server| !server.is_empty())
}

/// Prints the graphs of that computer, as `grove graphs` prints those of the configuration.
pub fn print_given(chain: &Chain, out: &mut dyn Write) -> Result<(), Failure> {
    let ended = remote(chain)?
        .arg("graphs")
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(cannot_run)?;
    pass_on(&ended, out)
}

/// Prints what `grove-remote` printed, or fails as it did.
fn pass_on(ended: &Output, out: &mut dyn Write) -> Result<(), Failure> {
    if ended.status.success() {
        return out.write_all(&ended.stdout).map_err(Failure::Output);
    }
    let code = ended.status.code().and_then(|code| u8::try_from(code).ok());
    Err(Failure::There {
        code: code.unwrap_or(1),
        said: String::from_utf8_lossy(&ended.stderr).into_owned(),
    })
}

/// Runs the command on the graph, and prints what `grove` printed there.
pub fn run(
    there: &Elsewhere,
    command: Command,
    chain: &Chain,
    input: &mut dyn Read,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), Failure> {
    if let Some(name) = chain.last() {
        return Err(Failure::Denied {
            code: "not_allowed",
            message: format!(
                "{} is on another computer, and the extension {name:?} runs where a graph is",
                there.root()
            ),
        });
    }
    let handed = hand(there, command, input)?;
    let mut child = remote(chain)?
        .args(["call", &there.server, &there.name])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(cannot_run)?;
    if let Some(mut stdin) = child.stdin.take() {
        // It may end before it has read all, and then says why.
        let _ = serde_json::to_writer(&mut stdin, &handed);
    }
    let ended = child.wait_with_output().map_err(cannot_run)?;
    if ended.status.success() {
        // Such as that a change isn't committed.
        let _ = err.write_all(&ended.stderr);
    }
    pass_on(&ended, out)
}

fn cannot_run(source: std::io::Error) -> Failure {
    Failure::Extension {
        name: REMOTE.to_owned(),
        source,
    }
}

fn remote(chain: &Chain) -> Result<std::process::Command, Failure> {
    let program = extension::find(REMOTE).ok_or_else(|| Failure::NoExtension {
        name: REMOTE.to_owned(),
    })?;
    extension::command(&program, REMOTE, None, chain)
}

fn hand(there: &Elsewhere, command: Command, input: &mut dyn Read) -> Result<Handed, Failure> {
    let asked = match command {
        Command::Get { reference, service } => Asked::Get { reference, service },
        Command::Tree {
            reference,
            depth,
            service,
        } => Asked::Tree {
            reference,
            depth,
            service,
        },
        Command::Describe { reference } => Asked::Describe { reference },
        Command::Check { reference, service } => Asked::Check { reference, service },
        Command::Query { query, scope, service } => Asked::Query { query, scope, service },
        Command::Search {
            text,
            scope,
            types,
            service,
            replaced,
            by,
        } => Asked::Search {
            text,
            scope,
            types,
            service,
            replaced,
            by: by
                .and_then(|by| by.to_possible_value())
                .map(|by| by.get_name().to_owned()),
        },
        Command::Apply {
            dry_run,
            revisions,
            author,
            reason,
            who,
        } => {
            let mut edits = String::new();
            input.read_to_string(&mut edits).map_err(Failure::Input)?;
            Asked::Apply {
                edits,
                dry_run,
                revisions: revisions.into_iter().map(|(of, is)| format!("{of}={is}")).collect(),
                author,
                reason,
                writer: who.map(|who| match who {
                    Who::Person => Writer::Person,
                    Who::Agent => Writer::Agent,
                }),
            }
        }
        Command::Capture {
            path: Some(path),
            note,
            tell,
            ..
        } => {
            let path = std::path::absolute(&path).map_err(|source| Failure::Io { path, source })?;
            let options = CaptureOptions { note, tell };
            return Ok(Handed::Capture { path, options });
        }
        Command::Capture { text, note, tell, .. } => Asked::CaptureText {
            text: text.unwrap_or_default(),
            note,
            tell,
        },
        Command::Extension(args) if args == ["classify", "status"] => Asked::ClassifierStatus {},
        _ => {
            return Err(Failure::Denied {
                code: "unsupported",
                message: format!(
                    "{} is on another computer, where this command has to be run",
                    there.root()
                ),
            });
        }
    };
    Ok(Handed::Command(asked))
}

/// Runs `url` or `open` of an extension elsewhere, `classify@home`, in the place of `grove`.
pub fn run_page(args: &[OsString], chain: &Chain) -> Result<(), Failure> {
    let source = remote(chain)?.arg("at").args(args).exec();
    Err(cannot_run(source))
}

/// The extensions elsewhere, as `grove extensions` tells them, each with its `server`. None when that can't be told:
/// the extension `remote` says in its own status what is wrong. With `ask`, they are asked how they stand now.
pub fn list_extensions(chain: &Chain, ask: bool) -> Vec<Value> {
    let answer = remote(chain).ok().and_then(|mut command| {
        command.arg("extensions");
        if ask {
            command.arg("--status");
        }
        extension::ask(&mut command).ok()
    });
    answer
        .and_then(|answer| serde_json::from_slice(&answer).ok())
        .unwrap_or_default()
}

pub fn turned_on_there(server: &str) -> Failure {
    Failure::Denied {
        code: "not_allowed",
        message: format!("extensions are turned on and off where they run: run this on {server}"),
    }
}
