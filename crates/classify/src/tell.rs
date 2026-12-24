//! Telling the person what became of a capture they asked about with `grove capture --tell`.
//!
//! `grove` leaves a note of each in `.typed-graph/tell`: a file with the path of the capture. Who files or marks the
//! capture takes the note away and sends the notice, with the folder locked from before the change until after. So of
//! two runs at once only the one that made the change tells, and neither drops a note the other is about to tell of.

use crate::graph::{Record, Tg, list_graphs};
use crate::run::{Outcome, waiting};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What stays as it is in a part of an address's path.
const PLAIN: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

/// How long an outcome is of interest, as `grove capture` has it too.
const WITHIN: Duration = Duration::from_secs(3 * 24 * 3600);

/// The notes there are, with the folder locked for as long as this lives.
pub struct Notes {
    _lock: File,
    all: Vec<Note>,
}

struct Note {
    file: PathBuf,
    /// The file or folder it is about; none when the note can't be read.
    capture: Option<PathBuf>,
}

/// What a note holds.
#[derive(Deserialize)]
struct Written {
    path: String,
}

impl Notes {
    /// `None` when there are none, or they can't be read: they are a help to the person, and nothing depends on them.
    pub fn read(grove: &Tg) -> Option<Notes> {
        let folder = grove.root.join(".typed-graph/tell");
        let lock = File::open(&folder).ok()?;
        lock.lock().ok()?;
        let all: Vec<_> = fs::read_dir(&folder)
            .ok()?
            .flatten()
            .map(|entry| {
                let file = entry.path();
                let written: Option<Written> = fs::read(&file).ok().and_then(|text| serde_json::from_slice(&text).ok());
                let capture = written.map(|written| grove.root.join(written.path));
                Note { file, capture }
            })
            .collect();
        (!all.is_empty()).then_some(Notes { _lock: lock, all })
    }

    /// Those about the capture. To be asked while it is in the inbox: once it is filed, its old path says nothing.
    pub fn about(&self, grove: &Tg, capture: &Record) -> Vec<&Path> {
        let found = grove.find_file(capture);
        let notes = self.all.iter();
        notes
            .filter(|note| note.capture.as_ref().is_some_and(|noted| is_same_file(noted, &found)))
            .map(|note| note.file.as_path())
            .collect()
    }
}

/// Told by the file itself, as its name may be written in two ways.
fn is_same_file(a: &Path, b: &Path) -> bool {
    let number = |path: &Path| -> io::Result<_> {
        let found = fs::symlink_metadata(path)?;
        Ok((found.dev(), found.ino()))
    };
    matches!((number(a), number(b)), (Ok(a), Ok(b)) if a == b)
}

/// Takes the notes away and sends one notice, if there were any. `record` is the capture as it is now.
pub fn tell(grove: &Tg, notes: &[&Path], outcome: Outcome, came_as: &str, record: &Record, why: &str) {
    if matches!(outcome, Outcome::Left) || !notes.iter().any(|note| fs::remove_file(note).is_ok()) {
        return;
    }
    // The outcome is on the record too, so a notice that can't be sent is only missed.
    let _ = grove.notify(&notice(grove, outcome, came_as, record, why));
}

/// What `grove graphs` calls the graph, which is how the review's page finds it; its folder's name when it isn't there.
fn name_of(grove: &Tg) -> String {
    let listed = list_graphs(&grove.bin).unwrap_or_default();
    let named = listed.into_iter().find(|graph| is_same_file(&graph.root, &grove.root));
    named.map_or_else(
        || {
            grove
                .root
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        },
        |graph| graph.name,
    )
}

fn notice(grove: &Tg, outcome: Outcome, came_as: &str, record: &Record, why: &str) -> Value {
    let graph = name_of(grove);
    let review = || {
        let parts = ["g", &graph].into_iter().chain(record.path.split('/'));
        let path: String = parts
            .map(|part| format!("/{}", utf8_percent_encode(part, PLAIN)))
            .collect();
        json!(path)
    };
    match outcome {
        Outcome::Filed | Outcome::Left => json!({
            "title": format!("Filed in {graph}"),
            "body": record.path,
            "reveal": grove.find_file(record),
        }),
        Outcome::Unsure => json!({
            "title": format!("{graph} isn't sure where it goes"),
            "body": format!("{came_as}: click to go over it"),
            "open": review(),
        }),
        Outcome::Failed => json!({
            "title": format!("{graph} couldn't file it"),
            "body": format!("{came_as}: {}", why.lines().next().unwrap_or_default()),
            "open": review(),
        }),
    }
}

/// Drops the notes whose capture doesn't wait any more, as it was deleted, moved out by hand, or dealt with by a run that
/// ended before it told; and those the person has forgotten about.
pub fn drop_settled(grove: &Tg) {
    let Some(notes) = Notes::read(grove) else {
        return;
    };
    // After the notes were read: each was left after its capture was there.
    let Ok(tree) = grove.tree() else {
        return;
    };
    let waiting: Vec<_> = waiting(&tree)
        .into_iter()
        .flat_map(|capture| notes.about(grove, &capture.record))
        .collect();
    for note in &notes.all {
        let age = fs::metadata(&note.file)
            .and_then(|found| found.modified())
            .map(|at| at.elapsed());
        let is_old = age.is_ok_and(|age| age.is_ok_and(|age| age > WITHIN));
        if is_old || !waiting.contains(&note.file.as_path()) {
            let _ = fs::remove_file(&note.file);
        }
    }
}
