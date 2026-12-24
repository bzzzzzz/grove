//! The `commit` setting: an `apply` as one git commit (files-design.md, "Writing files").
//!
//! This is the only place that runs git. Only the files the `apply` touched go in, whatever else is staged or
//! modified, and a failure comes back as text for the caller to warn with: nothing tells one failure from another.

use crate::ignore::setting;
use crate::journal::Plan;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use typed_graph_core::{ApplyOptions, FieldValue, RecordInput};

/// Whether the settings record, as it stands after the edits, holds `commit = true`.
pub fn is_on(records: &[RecordInput]) -> bool {
    matches!(setting(records, "commit"), Some(FieldValue::Boolean(true)))
}

/// Commits the files the plan touched, as one commit; does nothing when none differs. `records` is how many records
/// were changed or deleted. The error is why it couldn't be made.
pub fn commit(root: &Path, plan: &Plan, records: usize, options: &ApplyOptions) -> Result<(), String> {
    let touched = touched(root, plan);
    // An empty folder is all the plan makes, which git doesn't keep. With no path, git would take the whole repository.
    if touched.is_empty() {
        return Ok(());
    }
    let mut status = args(&[
        "--literal-pathspecs",
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
        "--no-renames",
        "--",
    ]);
    status.extend(touched.into_iter().map(PathBuf::into_os_string));
    let listed = git(root, &status, None)?;
    // Each entry is `XY path`. The paths are relative to the top folder of the repository.
    let mut entries: Vec<(&[u8], bool)> = listed
        .split(|&byte| byte == 0)
        .filter(|entry| entry.len() > 3)
        .map(|entry| (&entry[3..], entry.starts_with(b"??")))
        .collect();
    if entries.is_empty() {
        return Ok(());
    }
    // A file that a folder has replaced: git can't commit its path, and what is in the folder takes its place.
    let listed_paths: Vec<&[u8]> = entries.iter().map(|(path, _)| *path).collect();
    entries.retain(|(path, untracked)| {
        *untracked
            || !listed_paths
                .iter()
                .any(|other| other.strip_prefix(*path).is_some_and(|rest| rest.starts_with(b"/")))
    });
    let specs = |untracked_only: bool| -> Vec<u8> {
        let mut bytes = Vec::new();
        for (path, untracked) in &entries {
            if *untracked || !untracked_only {
                bytes.extend_from_slice(b":(top,literal)");
                bytes.extend_from_slice(path);
                bytes.push(0);
            }
        }
        bytes
    };
    // `commit --only` takes only paths git already knows. Only the paths are added, not what the files hold, so that
    // after a commit that fails the person's next one doesn't take the files along.
    let untracked = specs(true);
    if !untracked.is_empty() {
        git(
            root,
            &args(&[
                "add",
                "--intent-to-add",
                "--pathspec-from-file=-",
                "--pathspec-file-nul",
            ]),
            Some(&untracked),
        )?;
    }
    let message = match &options.reason {
        Some(reason) => reason.clone(),
        None if records == 1 => "Change 1 record".to_owned(),
        None => format!("Change {records} records"),
    };
    let mut commit = args(&["commit", "--quiet", "--only", "-m"]);
    commit.push(message.into());
    if let Some(author) = &options.author {
        // Without a `<`, git would look for the name among the old commits.
        let author = if author.contains('<') {
            author.clone()
        } else {
            format!("{author} <>")
        };
        commit.push(format!("--author={author}").into());
    }
    commit.extend(args(&["--pathspec-from-file=-", "--pathspec-file-nul"]));
    git(root, &commit, Some(&specs(false))).map(|_| ())
}

/// The files and folders the plan touched, relative to the root, both ends of a move.
fn touched(root: &Path, plan: &Plan) -> Vec<PathBuf> {
    let moved = plan.moves.iter().flat_map(|(from, to)| [from, to]);
    let written = plan.writes.iter().map(|(path, _)| path);
    moved
        .chain(written)
        .chain(&plan.removed_files)
        .chain(&plan.removed_folders)
        .map(|path| path.strip_prefix(root).unwrap_or(path).to_path_buf())
        .collect()
}

fn args(parts: &[&str]) -> Vec<OsString> {
    parts.iter().map(OsString::from).collect()
}

/// Runs git in the graph's folder and returns its stdout, or its own words on failure.
fn git(root: &Path, arguments: &[OsString], stdin: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let mut child = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(arguments)
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run git: {e}"))?;
    if let (Some(bytes), Some(mut pipe)) = (stdin, child.stdin.take()) {
        // It fails only when git has stopped reading, and then git's own words say why.
        let _ = pipe.write_all(bytes);
    }
    let output = child.wait_with_output().map_err(|e| format!("cannot run git: {e}"))?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    let words = if output.stderr.is_empty() {
        &output.stdout
    } else {
        &output.stderr
    };
    Err(String::from_utf8_lossy(words).trim().to_owned())
}
