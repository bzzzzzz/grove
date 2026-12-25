//! The files representation: reads a graph folder into the core's input, and writes the core's changes back.
//!
//! Each run walks the whole folder and hashes every blob whose hash isn't known already ([`Hashes`]). That fits the
//! assumed size of a graph, thousands of records; the sidecar index will replace the walk later. A process that stays
//! running keeps the graph it read, and reads again only after a change ([`KeptGraph`]). Reading never refuses a folder for what it holds: a
//! file it can't make sense of becomes a problem on its record.
//!
//! An `apply` is written all or nothing: see [`journal`].

#![forbid(unsafe_code)]

mod capture;
mod commit;
mod declarations;
mod error;
mod hashes;
mod ignore;
mod journal;
mod kept;
mod metadata;
mod read;
mod render;
mod tree_file;
mod update;
mod write;

pub use capture::{Capture, capture};
pub use error::{ApplyError, ReadError, WriteError};
pub use hashes::Hashes;
pub use ignore::Ignored;
pub use journal::recover;
pub use kept::{KeptGraph, Loaded, SETTLES_WITHIN};
pub use read::{Layout, MetadataPlace, ReadFolder, beside, find_root, read_folder, read_folder_with, read_graph};

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use typed_graph_core::{Applied, ApplyOptions, Edit, Graph, Problem};

/// What an `apply` answers, and what it couldn't do after writing.
#[derive(Debug)]
pub struct Written {
    pub applied: Applied,
    /// Why the files were written but not committed, when the graph's settings ask for a commit.
    pub uncommitted: Option<String>,
}

/// Applies the edits to the graph at `root` and writes what they change.
///
/// An `apply` that is not a dry run takes the graph's write lock, waiting for it, and finishes an interrupted
/// `apply` before it reads. A dry run writes nothing and takes no lock. The edits that change nothing write nothing.
/// When the settings say `commit`, the files it changed are then committed, still under the lock; a commit that
/// can't be made leaves the files written and says why in `uncommitted`.
pub fn apply(root: &Path, edits: &[Edit], options: &ApplyOptions) -> Result<Written, ApplyError> {
    apply_with(root, edits, options, &mut Hashes::default())
}

/// The same, hashing only the blobs whose hash isn't known, and learning those.
pub fn apply_with(
    root: &Path,
    edits: &[Edit],
    options: &ApplyOptions,
    hashes: &mut Hashes,
) -> Result<Written, ApplyError> {
    let _lock = if options.dry_run {
        None
    } else {
        let lock = journal::WriteLock::take(root)?;
        // A holder that crashed after `recover` ran may have left a journal.
        journal::run_pending(root)?;
        Some(lock)
    };
    apply_locked(root, edits, options, true, hashes)
}

/// `apply` for a caller that holds the lock, or writes nothing. Without `may_commit` the settings' `commit` is left out.
fn apply_locked(
    root: &Path,
    edits: &[Edit],
    options: &ApplyOptions,
    may_commit: bool,
    hashes: &mut Hashes,
) -> Result<Written, ApplyError> {
    let ReadFolder { records, layout } = read_folder_with(root, hashes)?;
    let mut new_id = || ulid::Ulid::generate().to_string().to_lowercase();
    let read_problems: Vec<Vec<Problem>> = records.iter().map(|record| record.problems.clone()).collect();
    let mut outcome = typed_graph_core::apply(records, edits, options, &mut new_id)?;
    if outcome.changed.is_empty() && outcome.deleted.is_empty() {
        return Ok(Written {
            applied: outcome.applied,
            uncommitted: None,
        });
    }
    let root = &layout[0].path;
    let planned = write::plan(root, &outcome, &layout, &read_problems)?;
    if !planned.blobs.is_empty() {
        // The size and hash of a note are those of the file, which holds its metadata block as well.
        for (idx, size, hash) in planned.blobs {
            if let Some(blob) = outcome.records[idx].blob.as_mut() {
                blob.size = size;
                blob.hash = hash;
            }
        }
        let graph = Graph::load(outcome.records.clone());
        outcome.applied.changed = outcome.changed.iter().map(|&idx| graph.view(idx, true)).collect();
    }
    let mut uncommitted = None;
    if !options.dry_run {
        journal::commit(root, &planned.plan)?;
        if may_commit && commit::is_on(&outcome.records) {
            let records = outcome.changed.len() + outcome.deleted.len();
            uncommitted = commit::commit(root, &planned.plan, records, options).err();
        }
    }
    Ok(Written {
        applied: outcome.applied,
        uncommitted,
    })
}

/// Makes `dir` a graph by writing its graph.toml. Nothing else is written, and a graph.toml that is there is never
/// replaced. What the folder holds becomes the graph's records when it is read.
pub fn init(dir: &Path) -> Result<(), WriteError> {
    let path = dir.join(read::GRAPH_FILE);
    let io_error = |source| WriteError::Io {
        path: path.clone(),
        source,
    };
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(io_error)?;
    file.write_all(format!("format = \"{}\"\n", read::FORMAT).as_bytes())
        .map_err(io_error)
}
