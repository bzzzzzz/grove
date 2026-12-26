//! The `grove` that started this program.

use crate::api::Ran;
use grove_person::Fault;
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

#[derive(Clone)]
pub struct Grove(PathBuf);

impl Grove {
    /// As `grove` says in the environment, which ran this as `command`.
    pub fn given(command: &str) -> Result<Grove, Fault> {
        grove_person::command::grove(command).map(Grove)
    }

    /// Runs it to its end.
    pub async fn run(&self, args: Vec<OsString>, input: Option<&str>) -> io::Result<Ran> {
        let command = grove_person::command::piped(&self.0, input.is_some());
        run(Command::from(command).args(args), input).await
    }

    /// Runs it for as long as it is waited for: for what only reads.
    pub async fn run_while_awaited(&self, args: Vec<OsString>) -> io::Result<Ran> {
        let command = grove_person::command::piped(&self.0, false);
        run(Command::from(command).args(args).kill_on_drop(true), None).await
    }

    /// What it prints, or what it says of why not.
    pub async fn print(&self, args: &[&str], input: Option<&str>) -> Result<String, String> {
        let args = args.iter().map(OsString::from).collect();
        match self.run(args, input).await {
            Ok(ran) if ran.code == 0 => Ok(ran.out),
            Ok(ran) => Err(reason(&ran.err)),
            Err(error) => Err(format!("cannot run grove: {}", error.kind())),
        }
    }
}

async fn run(command: &mut Command, input: Option<&str>) -> io::Result<Ran> {
    let mut child = command.spawn()?;
    let stdin = child.stdin.take();
    let feed = async {
        if let (Some(mut stdin), Some(input)) = (stdin, input) {
            // It may end before it has read all, and then says why.
            let _ = stdin.write_all(input.as_bytes()).await;
        }
    };
    let (output, ()) = tokio::join!(child.wait_with_output(), feed);
    let output = output?;
    let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
    Ok(Ran {
        code: output
            .status
            .code()
            .and_then(|code| u8::try_from(code).ok())
            .unwrap_or(1),
        out: text(output.stdout),
        err: text(output.stderr),
    })
}

/// The message of a refusal, which `grove` prints as JSON; anything else as it is.
pub fn reason(said: &str) -> String {
    let refusal: Result<crate::api::Refusal, _> = serde_json::from_str(said.trim());
    refusal.map_or_else(|_| said.trim().to_owned(), |refusal| refusal.message)
}
