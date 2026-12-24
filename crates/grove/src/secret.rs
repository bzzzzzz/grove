//! `grove secret`: an extension's secrets, in the login Keychain as generic passwords.
//!
//! Through `/usr/bin/security`, not a Keychain library: the item's access list then names Apple's tool, whose signature
//! doesn't change, so reading it doesn't prompt when `grove` is rebuilt and signed again.
//!
//! Where there is no Keychain, each is a file that only the person can read.

use crate::access::Chain;
use crate::cli::SecretStep;
use crate::{Failure, extension};
use std::ffi::OsString;
use std::fs::{self, Permissions};
use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

/// What stands in for the program that keeps the secrets, for tests only.
const PROGRAM_VARIABLE: &str = "GROVE_SECURITY";
/// In place of a program: files, as where there is no Keychain.
const FILES: &str = "files";

/// What `security` ends with when there is no such item.
const NOT_FOUND: i32 = 44;

/// `security` reads its commands in lines of at most 4096 bytes, and the secret is there twice as long.
const LONGEST: usize = 1024;

/// Does the step for the extension that ran this `grove`.
pub fn run(step: &SecretStep, chain: &Chain, input: &mut dyn Read, out: &mut dyn Write) -> Result<(), Failure> {
    let extension = chain.last().ok_or(Failure::Denied {
        code: "not_an_extension",
        message: "a secret is an extension's own, and no extension ran this: GROVE_EXTENSION is not set".to_owned(),
    })?;
    let (SecretStep::Set { name } | SecretStep::Get { name } | SecretStep::Has { name } | SecretStep::Delete { name }) =
        step;
    for part in [extension, name] {
        if !extension::is_name(part) {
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
    match step {
        SecretStep::Set { .. } => set(extension, name, &read_secret(input)?),
        SecretStep::Get { .. } => {
            let secret = get(extension, name)?.ok_or_else(missing)?;
            writeln!(out, "{secret}").map_err(Failure::Output)
        }
        SecretStep::Delete { .. } => delete(extension, name),
        SecretStep::Has { .. } => has(extension, name)?.then_some(()).ok_or_else(missing),
    }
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

/// The file of the secret where there is no Keychain; none on a Mac.
fn file(extension: &str, name: &str) -> Option<PathBuf> {
    let has_none = match std::env::var_os(PROGRAM_VARIABLE) {
        Some(program) => program == FILES,
        None => !cfg!(target_os = "macos"),
    };
    let home = std::env::home_dir().unwrap_or_default();
    has_none.then(|| home.join(format!(".config/typed-graph/secrets/grove-{extension}.{name}")))
}

fn file_failure(source: io::Error) -> Failure {
    Failure::Keychain(format!("the file of the secret: {source}"))
}

/// Writes the file aside and then moves it, readable to nobody else at any moment.
fn write_file(file: &std::path::Path, secret: &str) -> io::Result<()> {
    let folder = file.parent().unwrap_or(file);
    fs::create_dir_all(folder)?;
    fs::set_permissions(folder, Permissions::from_mode(0o700))?;
    // Its mode is 0600.
    let mut new = tempfile::NamedTempFile::new_in(folder)?;
    new.write_all(secret.as_bytes())?;
    new.persist(file).map_err(|e| e.error)?;
    Ok(())
}

fn delete(extension: &str, name: &str) -> Result<(), Failure> {
    if let Some(file) = file(extension, name) {
        return match fs::remove_file(file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(file_failure(e)),
            _ => Ok(()),
        };
    }
    let service = format!("grove-{extension}");
    found(&security(
        &["delete-generic-password", "-s", &service, "-a", name],
        None,
    )?)
    .map(|_| ())
}

/// Keeps the secret, replacing the one kept. It goes to `security` on its standard input, not among its arguments, where
/// `ps` would show it; and in hexadecimal, so nothing in it is read as a part of the command.
fn set(extension: &str, name: &str, secret: &str) -> Result<(), Failure> {
    if let Some(file) = file(extension, name) {
        return write_file(&file, secret).map_err(file_failure);
    }
    let hex: String = secret.bytes().map(|byte| format!("{byte:02x}")).collect();
    let line = format!("add-generic-password -U -s grove-{extension} -a {name} -X {hex}\n");
    let output = security(&["-i"], Some(&line))?;
    // Fed with commands, `security` may end well after one that failed.
    if output.status.success() && get(extension, name)?.as_deref() == Some(secret) {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    // In case it repeats the command.
    let why = said.replace(&hex, "…").replace(secret, "…");
    Err(Failure::Keychain(format!("it didn't keep the secret: {}", why.trim())))
}

fn get(extension: &str, name: &str) -> Result<Option<String>, Failure> {
    if let Some(file) = file(extension, name) {
        return match fs::read_to_string(file) {
            Ok(secret) => Ok(Some(secret)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(file_failure(e)),
        };
    }
    let service = format!("grove-{extension}");
    let output = security(&["find-generic-password", "-s", &service, "-a", name, "-w"], None)?;
    let secret = String::from_utf8_lossy(&output.stdout);
    Ok(found(&output)?.then(|| secret.trim_end_matches('\n').to_owned()))
}

/// Whether there is such a secret. It isn't read, so this never asks the person.
pub fn has(extension: &str, name: &str) -> Result<bool, Failure> {
    if let Some(file) = file(extension, name) {
        return Ok(file.is_file());
    }
    let service = format!("grove-{extension}");
    found(&security(&["find-generic-password", "-s", &service, "-a", name], None)?)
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

fn security(args: &[&str], input: Option<&str>) -> Result<Output, Failure> {
    let program = std::env::var_os(PROGRAM_VARIABLE).unwrap_or_else(|| OsString::from("/usr/bin/security"));
    let failed = |source| Failure::Keychain(format!("cannot run {}: {source}", program.to_string_lossy()));
    let mut child = Command::new(&program)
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
