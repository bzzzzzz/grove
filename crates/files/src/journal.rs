//! The journal and the lock that make an `apply` on disk all or nothing (files-design.md, "Writing files").
//!
//! An `apply` runs in two halves. The first clears: what is to be moved goes to a name of its own in
//! `.typed-graph/`, and what goes is removed, the deepest path first. The second places: new folders, then what was
//! moved and the new files, each into its place, the shallowest path first. Every new file is first written to
//! `.typed-graph/` too, and the steps that put the files in place are written to `.typed-graph/journal.json`. A
//! command that finds a journal finishes it before anything else: a step whose source isn't there is skipped, so
//! running it again is safe.
//!
//! A checkpoint sits between the halves. On reaching it the journal is replaced, by a rename, with the steps after
//! it, so that the first half never runs again once the second has begun: it would take away what was just placed.

use crate::error::WriteError;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const STATE_DIR: &str = ".typed-graph";
const JOURNAL: &str = "journal.json";
const LOCK: &str = "lock";

/// One step of an `apply` on disk, with paths relative to the graph's root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Step {
    Mkdir(PathBuf),
    /// A file or folder to another place, skipped when it isn't at the first any more.
    Rename(PathBuf, PathBuf),
    /// A file.
    Remove(PathBuf),
    /// A folder and everything in it.
    RemoveDir(PathBuf),
    /// A folder that holds nothing but what has been taken out of it.
    RemoveEmptyDir(PathBuf),
    /// The end of the first half.
    Checkpoint,
}

/// What an `apply` changes on disk, as absolute paths.
#[derive(Debug, Default)]
pub struct Plan {
    /// New folders.
    pub folders: Vec<PathBuf>,
    /// Files and folders that change place, from and to.
    pub moves: Vec<(PathBuf, PathBuf)>,
    /// Files to write, which may replace one that is there.
    pub writes: Vec<(PathBuf, Vec<u8>)>,
    pub removed_files: Vec<PathBuf>,
    /// Folders removed with everything in them.
    pub removed_folders: Vec<PathBuf>,
    /// Folders that are removed once everything in them is gone, and that stay when it isn't.
    pub removed_empty_folders: Vec<PathBuf>,
}

/// The exclusive lock on a graph's writes, held until it is dropped.
pub struct WriteLock {
    // The lock goes with the open file.
    _file: File,
}

impl WriteLock {
    /// Waits for the lock, creating `.typed-graph/lock` and its folder if they are missing. A missing
    /// `.typed-graph/.gitignore` is written too, holding `*`, so git ignores the folder.
    pub fn take(root: &Path) -> Result<WriteLock, WriteError> {
        let dir = root.join(STATE_DIR);
        fs::create_dir_all(&dir).map_err(io_error(&dir))?;
        let ignore = dir.join(".gitignore");
        match OpenOptions::new().write(true).create_new(true).open(&ignore) {
            Ok(mut file) => file.write_all(b"*\n").map_err(io_error(&ignore))?,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(io_error(&ignore)(e)),
        }
        let path = dir.join(LOCK);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(io_error(&path))?;
        file.lock().map_err(io_error(&path))?;
        Ok(WriteLock { _file: file })
    }
}

/// Finishes an interrupted `apply`, if the graph holds a journal. Takes the lock only then.
pub fn recover(root: &Path) -> Result<(), WriteError> {
    let journal = root.join(STATE_DIR).join(JOURNAL);
    if !journal.try_exists().map_err(io_error(&journal))? {
        return Ok(());
    }
    let _lock = WriteLock::take(root)?;
    run_pending(root)
}

/// Runs the journal if there is one, then deletes it. The caller holds the lock.
pub fn run_pending(root: &Path) -> Result<(), WriteError> {
    let path = root.join(STATE_DIR).join(JOURNAL);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(source) => return Err(WriteError::Io { path, source }),
    };
    let steps: Vec<Step> = serde_json::from_slice(&bytes).map_err(|source| WriteError::Journal {
        path: path.clone(),
        source,
    })?;
    for (at, step) in steps.iter().enumerate() {
        match step {
            Step::Checkpoint => replace_journal(root, &steps[at + 1..])?,
            step => run_step(root, step)?,
        }
    }
    remove_if_present(&path, false)
}

/// Writes the plan: the new files, then the journal, then the steps, then the journal's removal.
pub fn commit(root: &Path, plan: &Plan) -> Result<(), WriteError> {
    let steps = prepare(root, plan)?;
    replace_journal(root, &steps)?;
    run_pending(root)
}

/// The steps of a plan, with each new file written to `.typed-graph` already.
fn prepare(root: &Path, plan: &Plan) -> Result<Vec<Step>, WriteError> {
    // Each pair is the path a step works at, which orders the steps of its half, and the step.
    let mut clear: Vec<(&Path, Step)> = Vec::new();
    let mut place: Vec<(&Path, Step)> = Vec::new();
    place.extend(
        plan.folders
            .iter()
            .map(|dir| (dir.as_path(), Step::Mkdir(relative(root, dir)))),
    );
    for (from, to) in &plan.moves {
        let aside = state_path(root, "moved");
        clear.push((from, Step::Rename(relative(root, from), relative(root, &aside))));
        place.push((to, Step::Rename(relative(root, &aside), relative(root, to))));
    }
    for (target, bytes) in &plan.writes {
        let temporary = write_temporary(root, bytes)?;
        place.push((target, Step::Rename(relative(root, &temporary), relative(root, target))));
    }
    clear.extend(
        plan.removed_files
            .iter()
            .map(|file| (file.as_path(), Step::Remove(relative(root, file)))),
    );
    clear.extend(
        plan.removed_folders
            .iter()
            .map(|dir| (dir.as_path(), Step::RemoveDir(relative(root, dir)))),
    );
    clear.extend(
        plan.removed_empty_folders
            .iter()
            .map(|dir| (dir.as_path(), Step::RemoveEmptyDir(relative(root, dir)))),
    );
    // What is inside goes before what holds it, and what holds goes in place before what is inside.
    clear.sort_by_key(|(path, _)| std::cmp::Reverse(depth(path)));
    place.sort_by_key(|(path, _)| depth(path));

    Ok(clear
        .into_iter()
        .map(|(_, step)| step)
        .chain([Step::Checkpoint])
        .chain(place.into_iter().map(|(_, step)| step))
        .collect())
}

fn depth(path: &Path) -> usize {
    path.components().count()
}

/// Writes steps as the journal, all at once: to a file of their own first, which is then renamed over it.
fn replace_journal(root: &Path, steps: &[Step]) -> Result<(), WriteError> {
    let journal = root.join(STATE_DIR).join(JOURNAL);
    // Plain data always serialises.
    let json = serde_json::to_vec_pretty(steps).unwrap_or_default();
    let staged = write_temporary(root, &json)?;
    fs::rename(&staged, &journal).map_err(io_error(&journal))
}

/// A path of its own in `.typed-graph`, which is never inside what is moving.
pub fn state_path(root: &Path, kind: &str) -> PathBuf {
    root.join(STATE_DIR)
        .join(format!("{}.{kind}", ulid::Ulid::generate().to_string().to_lowercase()))
}

/// Writes bytes to a temporary file in `.typed-graph`, synced, and returns its path.
fn write_temporary(root: &Path, bytes: &[u8]) -> Result<PathBuf, WriteError> {
    let temporary = state_path(root, "tmp");
    let mut file = File::create(&temporary).map_err(io_error(&temporary))?;
    file.write_all(bytes).map_err(io_error(&temporary))?;
    file.sync_all().map_err(io_error(&temporary))?;
    Ok(temporary)
}

/// Does what a step says, unless its result is already there.
fn run_step(root: &Path, step: &Step) -> Result<(), WriteError> {
    match step {
        Step::Mkdir(dir) => {
            let dir = root.join(dir);
            fs::create_dir_all(&dir).map_err(io_error(&dir))
        }
        Step::Rename(temporary, target) => {
            let (temporary, target) = (root.join(temporary), root.join(target));
            if !temporary.try_exists().map_err(io_error(&temporary))? {
                return Ok(());
            }
            fs::rename(&temporary, &target).map_err(io_error(&target))
        }
        Step::Remove(file) => remove_if_present(&root.join(file), false),
        Step::RemoveDir(dir) => remove_if_present(&root.join(dir), true),
        Step::RemoveEmptyDir(dir) => {
            let dir = root.join(dir);
            match fs::remove_dir(&dir) {
                // A folder that gained a file, such as a `.DS_Store`, since the plan was made stays as it is.
                Err(e) if !matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::DirectoryNotEmpty) => {
                    Err(WriteError::Io { path: dir, source: e })
                }
                _ => Ok(()),
            }
        }
        // `run_pending` replaces the journal at a checkpoint.
        Step::Checkpoint => Ok(()),
    }
}

fn remove_if_present(path: &Path, is_folder: bool) -> Result<(), WriteError> {
    let removed = if is_folder {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    match removed {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(WriteError::Io {
            path: path.to_path_buf(),
            source: e,
        }),
        _ => Ok(()),
    }
}

fn relative(root: &Path, path: &Path) -> PathBuf {
    path.strip_prefix(root).unwrap_or(path).to_path_buf()
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> WriteError {
    let path = path.to_path_buf();
    move |source| WriteError::Io { path, source }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::read_folder;
    use crate::write::plan;
    use googletest::prelude::*;
    use serde_json::json;
    use tempfile::TempDir;
    use typed_graph_core::{ApplyOptions, Edit};

    const FILES: [(&str, &str); 6] = [
        ("graph.toml", "format = \"0.1\"\n"),
        ("X/.node.toml", "title = \"first\"\n"),
        ("X/in.md", "in x\n"),
        ("Y/.node.toml", "title = \"second\"\n"),
        ("Y/in.md", "+++\nid = \"n\"\n+++\nin y [x](../X/in.md)\n"),
        ("Y/old.md", "old\n"),
    ];

    fn folder() -> TempDir {
        let dir = TempDir::new().expect("a temp dir");
        for (path, content) in FILES {
            let full = dir.path().join(path);
            fs::create_dir_all(full.parent().expect("a parent")).expect("folders");
            fs::write(full, content).expect("a file");
        }
        dir
    }

    /// A swap of two folders, an edit inside one, a record gone and another made in its place.
    fn edits() -> Vec<Edit> {
        serde_json::from_value(json!([
            {"set": {"path": "Y/in"}, "field": "title", "value": "Changed"},
            {"move": {"path": "X"}, "to": {"path": ""}, "name": "tmp"},
            {"move": {"path": "Y"}, "to": {"path": ""}, "name": "X"},
            {"move": {"path": "tmp"}, "to": {"path": ""}, "name": "Y"},
            {"delete": {"path": "X/old"}},
            {"create": {"under": {"path": "X"}, "name": "old", "content": {"mediaType": "text/markdown", "bytes": "bmV3Cg=="}}},
        ]))
        .expect("valid edits")
    }

    fn steps_of(dir: &TempDir) -> Vec<Step> {
        let read = read_folder(dir.path()).expect("a graph");
        let mut new_id = || "id".to_owned();
        let no_problems = vec![Vec::new(); read.records.len()];
        let outcome =
            typed_graph_core::apply(read.records, &edits(), &ApplyOptions::default(), &mut new_id).expect("applied");
        let planned = plan(&read.layout[0].path, &outcome, &read.layout, &no_problems).expect("planned");
        // The lock makes the folder in a real `apply`.
        WriteLock::take(dir.path()).expect("a lock");
        prepare(&read.layout[0].path, &planned.plan).expect("prepared")
    }

    /// Every file under the folder but `.typed-graph`, with its bytes, and every folder.
    fn snapshot(root: &Path) -> Vec<(PathBuf, Option<Vec<u8>>)> {
        let mut found = Vec::new();
        let mut pending = vec![root.to_path_buf()];
        while let Some(dir) = pending.pop() {
            for entry in fs::read_dir(&dir).expect("a folder") {
                let path = entry.expect("an entry").path();
                if path == root.join(STATE_DIR) {
                    continue;
                }
                if path.is_dir() {
                    pending.push(path.clone());
                    found.push((path, None));
                } else {
                    found.push((path.clone(), Some(fs::read(&path).expect("a file"))));
                }
            }
        }
        found.sort();
        found
    }

    #[gtest]
    fn an_apply_stopped_after_any_step_is_finished_by_the_next_command() -> Result<()> {
        let finished = folder();
        let steps = steps_of(&finished);
        replace_journal(finished.path(), &steps).or_fail()?;
        run_pending(finished.path()).or_fail()?;
        let wanted = snapshot(finished.path());
        expect_that!(steps.len(), gt(6));

        for stopped in 0..=steps.len() {
            let dir = folder();
            let steps = steps_of(&dir);
            replace_journal(dir.path(), &steps).or_fail()?;
            for (at, step) in steps.iter().enumerate().take(stopped) {
                match step {
                    Step::Checkpoint => replace_journal(dir.path(), &steps[at + 1..]).or_fail()?,
                    step => run_step(dir.path(), step).or_fail()?,
                }
            }

            recover(dir.path()).or_fail()?;

            let found: Vec<(PathBuf, Option<Vec<u8>>)> = snapshot(dir.path())
                .into_iter()
                .map(|(path, bytes)| (path.strip_prefix(dir.path()).expect("inside").to_path_buf(), bytes))
                .collect();
            let wanted: Vec<(PathBuf, Option<Vec<u8>>)> = wanted
                .iter()
                .map(|(path, bytes)| {
                    (
                        path.strip_prefix(finished.path()).expect("inside").to_path_buf(),
                        bytes.clone(),
                    )
                })
                .collect();
            expect_eq!(found, wanted, "stopped after {stopped} steps");
            expect_that!(dir.path().join(STATE_DIR).join(JOURNAL).exists(), eq(false));
        }
        Ok(())
    }

    #[gtest]
    fn a_folder_that_is_no_longer_empty_stays_and_the_step_is_done() -> Result<()> {
        let dir = folder();
        fs::write(dir.path().join("X/.DS_Store"), "x").or_fail()?;

        run_step(dir.path(), &Step::RemoveEmptyDir(PathBuf::from("X"))).or_fail()?;

        expect_that!(dir.path().join("X/.DS_Store").exists(), eq(true));
        Ok(())
    }

    #[gtest]
    fn the_first_half_does_not_run_again_once_the_second_has_begun() -> Result<()> {
        let dir = folder();
        let steps = steps_of(&dir);
        let checkpoint = steps.iter().position(|step| *step == Step::Checkpoint).or_fail()?;
        replace_journal(dir.path(), &steps).or_fail()?;
        for step in &steps[..checkpoint] {
            run_step(dir.path(), step).or_fail()?;
        }
        replace_journal(dir.path(), &steps[checkpoint + 1..]).or_fail()?;

        let journal: Vec<Step> =
            serde_json::from_slice(&fs::read(dir.path().join(STATE_DIR).join(JOURNAL)).or_fail()?).or_fail()?;

        expect_that!(journal.contains(&Step::Checkpoint), eq(false));
        expect_eq!(journal.len(), steps.len() - checkpoint - 1);
        Ok(())
    }
}
