//! Putting something in a graph's inbox, for the classifier or the person to file.

use crate::error::{ApplyError, ReadError, WriteError, io_error};
use crate::hashes::Hashes;
use crate::ignore::Ignored;
use crate::read::{beside, read_graph_file, split_name};
use crate::{apply_locked, journal};
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::time::Duration;
use typed_graph_core::{ApplyOptions, ApplyRefusal, Edit, EditRef, Ref, SUGGESTIONS, key_of, name_defect};

/// The folder at a graph's root for what isn't filed yet.
const INBOX: &str = "Inbox";
/// The longest name taken from a text, in characters.
const MAX_TITLE: usize = 60;
/// The folder in `.typed-graph` for the notes that say of which captures the outcome is wanted.
const TELL: &str = "tell";
/// How long such a note is kept when nobody tells.
const TELL_WITHIN: Duration = Duration::from_secs(3 * 24 * 3600);

/// What is put in the inbox.
#[derive(Debug)]
pub enum Capture {
    /// A copy of this file or folder.
    Path(PathBuf),
    /// A markdown note that holds this text.
    Text(String),
}

/// Puts the capture in the graph's inbox with the note as its description, all or nothing, and returns its path in the
/// graph. A name that is taken gets a number. Like a file put there by hand, it isn't committed until it is filed, whatever
/// the settings say.
///
/// What is copied is copied to `.typed-graph` first, without the lock, so that the inbox never holds half a file and a
/// slow copy holds nobody up.
///
/// With `tell`, a file of its own in `.typed-graph/tell` says that what becomes of this capture is wanted: `{"path"}`,
/// the path returned here. The classifier takes it away when it tells, and any capture takes away the old ones.
pub fn capture(
    root: &Path,
    capture: &Capture,
    note: Option<&str>,
    tell: bool,
    hashes: &mut Hashes,
) -> Result<String, ApplyError> {
    let staged = stage(root, capture)?;
    let _lock = journal::WriteLock::take(root)?;
    journal::run_pending(root)?;
    place_locked(root, staged, note, tell, hashes)
}

/// A copy of a capture in `.typed-graph`, and the name it is to have. Deleted when it isn't placed.
pub(crate) struct Staged {
    path: PathBuf,
    pub name: String,
}

impl Drop for Staged {
    fn drop(&mut self) {
        // It isn't there once it is placed.
        let _ = remove(&self.path);
    }
}

/// Copies what is captured, without the lock.
pub(crate) fn stage(root: &Path, capture: &Capture) -> Result<Staged, ApplyError> {
    // Or a folder that isn't a graph would be written to.
    read_graph_file(root)?;
    let name = match capture {
        Capture::Path(path) => name_of(root, path)?,
        Capture::Text(text) => format!("{}.md", title_of(text)),
    };
    // Makes the folder to copy to.
    drop(journal::WriteLock::take(root)?);
    let staged = Staged {
        path: journal::state_path(root, "tmp"),
        name,
    };
    copy_to(capture, &staged.path)?;
    Ok(staged)
}

/// The name a file or folder has, which stays the capture's.
fn name_of(root: &Path, path: &Path) -> Result<String, ApplyError> {
    let real = |path: &Path| {
        path.canonicalize().map_err(|source| ReadError::Io {
            path: path.to_path_buf(),
            source,
        })
    };
    let found = real(path)?;
    if real(root)?.starts_with(&found) {
        let message = format!("{} holds the graph itself", path.display());
        return Err(ApplyRefusal::new("files.holds_graph", message).into());
    }
    // `..` has no name of its own.
    let name = path.file_name().or(found.file_name()).unwrap_or_default();
    Ok(name.to_string_lossy().into_owned())
}

/// A name for a text: its first words, without what a file name can't hold.
pub(crate) fn title_of(text: &str) -> String {
    let is_allowed = |c: char| name_defect(&format!("a{c}a")).is_none();
    let line: String = text
        .lines()
        .map(|line| line.trim_start_matches(['#', '-', '*', '>', ' ']))
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default()
        .chars()
        .map(|c| if is_allowed(c) { c } else { ' ' })
        .collect();
    let mut title = String::new();
    for word in line.split_whitespace() {
        if !title.is_empty() && title.chars().count() + 1 + word.chars().count() > MAX_TITLE {
            break;
        }
        if !title.is_empty() {
            title.push(' ');
        }
        title.extend(word.chars().take(MAX_TITLE));
    }
    let title = title.trim_matches(['.', ' ']);
    if name_defect(title).is_some() {
        return "Note".to_owned();
    }
    title.to_owned()
}

fn copy_to(capture: &Capture, staged: &Path) -> Result<(), ApplyError> {
    match capture {
        Capture::Path(path) => copy(path, staged).map_err(|(path, source)| WriteError::Copy { path, source }.into()),
        Capture::Text(text) => write(staged, text).map_err(|source| io_error(staged)(source).into()),
    }
}

/// Copies a file, or a folder with all in it. An error comes with the file or folder that couldn't be copied.
fn copy(from: &Path, to: &Path) -> Result<(), (PathBuf, io::Error)> {
    let failed = |source| (from.to_path_buf(), source);
    if !from.is_dir() {
        return fs::copy(from, to).map(|_| ()).map_err(failed);
    }
    fs::create_dir(to).map_err(failed)?;
    for entry in fs::read_dir(from).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let (from, to) = (entry.path(), to.join(entry.file_name()));
        if entry.file_type().map_err(failed)?.is_symlink() {
            fs::read_link(&from)
                .and_then(|target| symlink(target, &to))
                .map_err(|source| (from, source))?;
        } else {
            copy(&from, &to)?;
        }
    }
    Ok(())
}

/// Synced, as there may be no other copy of a text.
fn write(path: &Path, text: &str) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(text.trim_end().as_bytes())?;
    file.write_all(b"\n")?;
    file.sync_all()
}

/// Moves what was staged into the inbox and gives it the note, under the lock that the caller holds: nothing else that
/// writes sees it without.
pub(crate) fn place_locked(
    root: &Path,
    staged: Staged,
    note: Option<&str>,
    tell: bool,
    hashes: &mut Hashes,
) -> Result<String, ApplyError> {
    let inbox = root.join(INBOX);
    let name = find_free_name(&inbox, &staged.name, staged.path.is_dir()).map_err(io_error(&inbox))?;
    let path = format!("{INBOX}/{name}");
    if Ignored::read(root)?.is_outside(Path::new(&path)) {
        let message = format!("{path} wouldn't be in the graph: its name starts with a dot, or the settings ignore it");
        return Err(ApplyRefusal::new("files.path_ignored", message).into());
    }
    fs::create_dir_all(&inbox).map_err(io_error(&inbox))?;
    let target = inbox.join(&name);
    fs::rename(&staged.path, &target).map_err(io_error(&target))?;
    if let Some(note) = note {
        let describe = Edit::Set {
            target: EditRef::Ref(Ref::Path(path.clone())),
            field: "description".to_owned(),
            value: note.into(),
        };
        if let Err(error) = apply_locked(root, &[describe], &ApplyOptions::default(), false, hashes) {
            let _ = remove(&target);
            return Err(error);
        }
    }
    drop_old_notes(root);
    if tell {
        // Still under the lock, which filing the capture takes too: so the note is there before the capture is filed,
        // and never without its capture. A help to the person only, so failing to leave it is no reason to fail.
        let _ = leave_note(root, &path);
    }
    Ok(path)
}

/// Written aside and then moved, so it is never read half written.
fn leave_note(root: &Path, path: &str) -> io::Result<()> {
    let written = journal::state_path(root, "tmp");
    let note = journal::state_path(root, "json");
    let folder = note.with_file_name(TELL);
    fs::create_dir_all(&folder)?;
    fs::write(&written, serde_json::json!({ "path": path }).to_string())?;
    fs::rename(&written, folder.join(note.file_name().unwrap_or_default()))
}

/// Removes the notes that nobody told of, as when no classifier runs on the graph any more.
fn drop_old_notes(root: &Path) {
    let folder = journal::state_path(root, "json").with_file_name(TELL);
    for note in fs::read_dir(folder).into_iter().flatten().flatten() {
        let age = note
            .metadata()
            .and_then(|found| found.modified())
            .map(|at| at.elapsed());
        if age.is_ok_and(|age| age.is_ok_and(|age| age > TELL_WITHIN)) {
            let _ = fs::remove_file(note.path());
        }
    }
}

/// The name, or the first with a number that is free: `scan.pdf`, then `scan 2.pdf`. It is free when the capture will be
/// a record of its own, and its path and those of the others there each find one record.
pub(crate) fn find_free_name(inbox: &Path, name: &str, is_folder: bool) -> io::Result<String> {
    let mut others = Vec::new();
    match fs::read_dir(inbox) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry?;
                let name = entry.file_name().to_string_lossy().into_owned();
                others.push((name, entry.file_type()?.is_dir()));
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let is_free = |name: &str| {
        let (stem, extension) = split(name, is_folder);
        // A file would be what the folder itself holds, and the suggestions have a place in the inbox.
        let folder = inbox.file_name().unwrap_or_default().to_string_lossy();
        let is_folders_own = !is_folder && key_of(stem) == key_of(&folder);
        let is_reserved = SUGGESTIONS
            .rsplit('/')
            .next()
            .is_some_and(|reserved| key_of(stem) == key_of(reserved));
        // What is left of a file that was moved away would become about this one, or this one about a file.
        let is_metadata = fs::symlink_metadata(beside(&inbox.join(name))).is_ok()
            || name
                .strip_suffix(".toml")
                .is_some_and(|file| fs::symlink_metadata(inbox.join(file)).is_ok());
        !is_folders_own
            && !is_reserved
            && !is_metadata
            && others.iter().all(|(other, is_folder)| {
                let (other_stem, other_extension) = split(other, *is_folder);
                // Two files may differ in their extension alone. A path without one means either.
                let may_share_stem = !extension.is_empty() && !other_extension.is_empty();
                key_of(name) != key_of(other) && (may_share_stem || key_of(stem) != key_of(other_stem))
            })
    };
    let (stem, extension) = split(name, is_folder);
    let mut free = name.to_owned();
    let mut number = 1;
    while !is_free(&free) {
        number += 1;
        free = if extension.is_empty() {
            format!("{stem} {number}")
        } else {
            format!("{stem} {number}.{extension}")
        };
    }
    Ok(free)
}

/// The name a record has, and its extension, which a folder has none of.
fn split(name: &str, is_folder: bool) -> (&str, &str) {
    if is_folder { (name, "") } else { split_name(name) }
}

pub(crate) fn remove(path: &Path) -> io::Result<()> {
    if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}
