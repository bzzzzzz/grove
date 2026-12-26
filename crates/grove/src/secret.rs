//! `grove secret`: an extension's secrets, in the login Keychain as generic passwords.
//!
//! Through macOS's `security`, not a Keychain library: the item's access list then names Apple's tool, whose signature
//! doesn't change, so reading it doesn't prompt when `grove` is rebuilt and signed again.
//!
//! Where there is no Keychain, each is a file that only the person can read.

use crate::Failure;
use crate::access::Chain;
use crate::cli::SecretStep;
use std::fs::{self, Permissions};
use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// What `security` ends with when there is no such item.
const NOT_FOUND: i32 = 44;

/// `security` reads its commands in lines of at most 4096 bytes, and the secret is there twice as long.
const LONGEST: usize = 1024;

/// Where the secrets are kept.
enum Keeper {
    /// The login Keychain, by its program.
    Keychain(PathBuf),
    /// A file for each in this folder.
    Files(PathBuf),
}

/// Does the step for the extension that ran this `grove`.
pub fn run(step: &SecretStep, chain: &Chain, input: &mut dyn Read, out: &mut dyn Write) -> Result<(), Failure> {
    let extension = chain.last().ok_or(Failure::Denied {
        code: "not_an_extension",
        message: "a secret is an extension's own, and no extension ran this: GROVE_EXTENSION is not set".to_owned(),
    })?;
    let (SecretStep::Set { name } | SecretStep::Get { name } | SecretStep::Has { name } | SecretStep::Delete { name }) =
        step;
    for part in [extension, name] {
        if !grove_elsewhere::name::is_name(part) {
            return Err(Failure::Denied {
                code: "invalid_name",
                message: format!("{part:?} isn't a name: letters, digits, - and _"),
            });
        }
    }
    let missing = || Failure::Denied {
        code: "not_found",
        message: format!("grove-{extension} has no secret {name:?}"),
    };
    let keeper = Keeper::of_this_computer();
    match step {
        SecretStep::Set { .. } => keeper.set(extension, name, &read_secret(input)?),
        SecretStep::Get { .. } => {
            let secret = keeper.get(extension, name)?.ok_or_else(missing)?;
            writeln!(out, "{secret}").map_err(Failure::Output)
        }
        SecretStep::Delete { .. } => keeper.delete(extension, name),
        SecretStep::Has { .. } => keeper.has(extension, name)?.then_some(()).ok_or_else(missing),
    }
}

/// Whether the extension has such a secret. It isn't read, so this never asks the person.
pub fn has(extension: &str, name: &str) -> Result<bool, Failure> {
    Keeper::of_this_computer().has(extension, name)
}

/// The secret on the input, which is one line. Only what `security` gives back as it was put is taken: other text it
/// prints as hexadecimal.
fn read_secret(input: &mut dyn Read) -> Result<String, Failure> {
    let mut text = String::new();
    input.read_to_string(&mut text).map_err(Failure::Input)?;
    let secret = text.trim_end_matches(['\n', '\r']);
    let is_plain = secret.bytes().all(|byte| (b' '..=b'~').contains(&byte));
    if secret.is_empty() || !is_plain || secret.len() > LONGEST {
        return Err(Failure::Denied {
            code: "invalid_secret",
            message: format!("a secret is one line of at most {LONGEST} letters, digits and signs of ASCII"),
        });
    }
    Ok(secret.to_owned())
}

fn file_failure(source: io::Error) -> Failure {
    Failure::Keychain(format!("the file of the secret: {source}"))
}

/// Writes the file aside and then moves it, readable to nobody else at any moment.
fn write_file(file: &Path, secret: &str) -> io::Result<()> {
    let folder = file.parent().unwrap_or(file);
    fs::create_dir_all(folder)?;
    fs::set_permissions(folder, Permissions::from_mode(0o700))?;
    grove_person::write_whole(file, secret.as_bytes())
}

fn file(folder: &Path, extension: &str, name: &str) -> PathBuf {
    folder.join(format!("grove-{extension}.{name}"))
}

impl Keeper {
    fn of_this_computer() -> Keeper {
        if cfg!(target_os = "macos") {
            Keeper::Keychain("security".into())
        } else {
            Keeper::Files(grove_person::home().join(".config/typed-graph/secrets"))
        }
    }

    fn delete(&self, extension: &str, name: &str) -> Result<(), Failure> {
        match self {
            Keeper::Files(folder) => match fs::remove_file(file(folder, extension, name)) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(file_failure(e)),
                _ => Ok(()),
            },
            Keeper::Keychain(program) => {
                let service = format!("grove-{extension}");
                let args = ["delete-generic-password", "-s", &service, "-a", name];
                found(&security(program, &args, None)?).map(|_| ())
            }
        }
    }

    /// Keeps the secret, replacing the one kept. It goes to `security` on its standard input, not among its arguments,
    /// where `ps` would show it; and in hexadecimal, so nothing in it is read as a part of the command.
    fn set(&self, extension: &str, name: &str, secret: &str) -> Result<(), Failure> {
        let program = match self {
            Keeper::Files(folder) => return write_file(&file(folder, extension, name), secret).map_err(file_failure),
            Keeper::Keychain(program) => program,
        };
        let hex: String = secret.bytes().map(|byte| format!("{byte:02x}")).collect();
        let line = format!("add-generic-password -U -s grove-{extension} -a {name} -X {hex}\n");
        let output = security(program, &["-i"], Some(&line))?;
        // Fed with commands, `security` may end well after one that failed.
        if output.status.success() && self.get(extension, name)?.as_deref() == Some(secret) {
            return Ok(());
        }
        let said = String::from_utf8_lossy(&output.stderr);
        // In case it repeats the command.
        let why = said.replace(&hex, "…").replace(secret, "…");
        Err(Failure::Keychain(format!("it didn't keep the secret: {}", why.trim())))
    }

    fn get(&self, extension: &str, name: &str) -> Result<Option<String>, Failure> {
        match self {
            Keeper::Files(folder) => match fs::read_to_string(file(folder, extension, name)) {
                Ok(secret) => Ok(Some(secret)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(file_failure(e)),
            },
            Keeper::Keychain(program) => {
                let service = format!("grove-{extension}");
                let args = ["find-generic-password", "-s", &service, "-a", name, "-w"];
                let output = security(program, &args, None)?;
                let secret = String::from_utf8_lossy(&output.stdout);
                Ok(found(&output)?.then(|| secret.trim_end_matches('\n').to_owned()))
            }
        }
    }

    fn has(&self, extension: &str, name: &str) -> Result<bool, Failure> {
        match self {
            Keeper::Files(folder) => Ok(file(folder, extension, name).is_file()),
            Keeper::Keychain(program) => {
                let service = format!("grove-{extension}");
                let args = ["find-generic-password", "-s", &service, "-a", name];
                found(&security(program, &args, None)?)
            }
        }
    }
}

fn found(output: &Output) -> Result<bool, Failure> {
    match output.status.code() {
        Some(0) => Ok(true),
        Some(NOT_FOUND) => Ok(false),
        _ => {
            let said = String::from_utf8_lossy(&output.stderr);
            Err(Failure::Keychain(format!("it can't be read: {}", said.trim())))
        }
    }
}

fn security(program: &Path, args: &[&str], input: Option<&str>) -> Result<Output, Failure> {
    let failed = |source| Failure::Keychain(format!("cannot run {}: {source}", program.display()));
    let mut child = Command::new(program)
        .args(args)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(failed)?;
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        // Dropped at the end of the block, which closes the pipe, so the tool sees the end of its commands.
        stdin.write_all(input.as_bytes()).map_err(failed)?;
    }
    child.wait_with_output().map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    /// Keeps a secret, reads it, replaces it and deletes it.
    fn go_over(keeper: &Keeper) {
        let value = "123:a \"b\" \\c 'd' $HOME";
        let get = || keeper.get("bot", "token").expect("it is read");

        expect_eq!(get(), None);
        expect_that!(keeper.has("bot", "token"), ok(eq(&false)));
        expect_that!(keeper.set("bot", "token", "one"), ok(eq(&())));
        expect_that!(keeper.set("bot", "token", value), ok(eq(&())));
        expect_eq!(get().as_deref(), Some(value));
        expect_that!(keeper.has("bot", "token"), ok(eq(&true)));
        expect_that!(keeper.has("other", "token"), ok(eq(&false)));
        expect_that!(keeper.delete("bot", "token"), ok(eq(&())));
        expect_that!(keeper.delete("bot", "token"), ok(eq(&())));
        expect_eq!(get(), None);
    }

    #[gtest]
    fn the_keychain_keeps_a_secret_as_it_was_and_is_not_asked_for_it_to_tell_whether_it_is_there() {
        let folder = tempfile::tempdir().expect("a folder");
        let program = grove_testing::stand_in_security(folder.path(), &folder.path().join("secrets"));
        let calls = folder.path().join("security.calls");
        let keeper = Keeper::Keychain(program);

        go_over(&keeper);
        fs::remove_file(&calls).expect("it was called");
        let there = keeper.has("bot", "token");

        expect_that!(there, ok(eq(&false)));
        // Without -w, which reads it and may ask the person.
        expect_eq!(
            fs::read_to_string(calls).expect("a call"),
            "find-generic-password -s grove-bot -a token\n"
        );
    }

    #[gtest]
    fn without_a_keychain_a_secret_is_a_file_that_only_the_person_reads() {
        let home = tempfile::tempdir().expect("a folder");
        let folder = home.path().join("secrets");
        let keeper = Keeper::Files(folder.clone());
        let mode = |path: &Path| fs::metadata(path).expect("there").permissions().mode() & 0o777;

        go_over(&keeper);
        keeper.set("bot", "token", "one").expect("it is kept");

        expect_eq!((mode(&folder), mode(&folder.join("grove-bot.token"))), (0o700, 0o600));
    }
}
