//! Secrets without the person's own Keychain.

use crate::{make_executable, write_file};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Where the secrets of a home are, on any system: there `grove` keeps them itself where there is no Keychain.
const SECRETS: &str = ".config/typed-graph/secrets";

/// Writes a program like macOS's `security` in `folder`, and returns its path. It keeps each secret in a file in
/// `secrets`, named `<service>.<account>`, and what it is asked in `security.calls` beside itself.
pub fn stand_in_security(folder: &Path, secrets: &Path) -> PathBuf {
    let program = folder.join("security");
    let script = format!(
        r#"#!/bin/sh
secrets='{}'
echo "$@" >> "$0.calls"
if [ "$1" = -i ]; then read -r command; set -- $command
  [ "$1 $2 $3 $5 $7" = "add-generic-password -U -s -a -X" ] || exit 2
  mkdir -p "$secrets"; printf %s "$8" | perl -ne 'print pack(q(H*), $_)' > "$secrets/$4.$6"; exit; fi
file="$secrets/$3.$5"
[ -e "$file" ] || exit 44
[ "$1" = delete-generic-password ] && rm "$file"
[ "$6" = -w ] && cat "$file" && echo; exit 0
"#,
        secrets.display()
    );
    write_file(&program, &script);
    make_executable(&program);
    program
}

/// Has the command find the stand-in for `security` before macOS's own, with the secrets in `home`. Call it once the
/// command has its PATH.
pub fn keep_secrets_in<'a>(home: &Path, command: &'a mut Command) -> &'a mut Command {
    let folder = home.join("stand-ins");
    if !folder.join("security").exists() {
        stand_in_security(&folder, &home.join(SECRETS));
    }
    let own = command.get_envs().find(|(name, _)| *name == "PATH");
    let path = own.map_or_else(|| std::env::var_os("PATH"), |(_, path)| path.map(OsString::from));
    let mut all = folder.into_os_string();
    all.push(":");
    all.push(path.unwrap_or_default());
    command.env("HOME", home).env("PATH", all)
}

/// The file with the token of an extension, where [`keep_secrets_in`] has it kept.
pub fn token_file(home: &Path, extension: &str) -> PathBuf {
    home.join(SECRETS).join(format!("grove-{extension}.token"))
}
