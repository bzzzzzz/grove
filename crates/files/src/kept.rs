//! A graph kept in memory by a process that stays running.
//!
//! Nothing here depends on being told of a change: each use looks at every file's stamp, which costs milliseconds, and
//! the files are read again when any is another. So what is answered is what is on disk.

use crate::error::ReadError;
use crate::hashes::{Hashes, Stamp};
use crate::ignore::Ignored;
use crate::read::{ReadFolder, read_folder_with};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use typed_graph_core::{Graph, SERVICE};

pub use crate::hashes::SETTLES_WITHIN;

/// A graph as it was read, and what tells whether it still is so.
pub struct KeptGraph {
    root: PathBuf,
    hashes: Hashes,
    read: Option<Read>,
    readings: u64,
}

struct Read {
    ignored: Ignored,
    look: Look,
    loaded: Loaded,
}

/// A graph that is read, and where its records are.
pub struct Loaded {
    pub graph: Graph,
    /// The file or folder of each record, in the graph's order.
    pub files: Vec<PathBuf>,
    /// The file that holds the blob of each record that has one.
    pub blobs: Vec<Option<PathBuf>>,
    /// Another for each reading of a [`KeptGraph`].
    pub reading: u64,
}

impl Loaded {
    pub fn new(read: ReadFolder) -> Loaded {
        let (files, blobs) = read
            .layout
            .into_iter()
            .map(|place| (place.path, place.blob_file))
            .unzip();
        Loaded {
            graph: Graph::load(read.records),
            files,
            blobs,
            reading: 0,
        }
    }
}

impl KeptGraph {
    /// The graph at `root`, not read yet.
    pub fn new(root: &Path) -> KeptGraph {
        KeptGraph {
            root: root.to_path_buf(),
            hashes: Hashes::default(),
            read: None,
            readings: 0,
        }
    }

    /// The graph as it is on disk now.
    pub fn read(&mut self) -> Result<&Loaded, ReadError> {
        let is_fresh = self.read.as_ref().is_some_and(|read| {
            read.look.is_settled && Look::take(&self.root, &read.ignored).entries == read.look.entries
        });
        if !is_fresh {
            // Not kept when it can't be read.
            self.read = None;
            let ignored = Ignored::read(&self.root)?;
            // Before the files are read, so a change made meanwhile shows at the next use.
            let look = Look::take(&self.root, &ignored);
            let mut loaded = Loaded::new(read_folder_with(&self.root, &mut self.hashes)?);
            self.hashes.keep_only(loaded.blobs.iter().flatten());
            self.readings += 1;
            loaded.reading = self.readings;
            self.read = Some(Read { ignored, look, loaded });
        }
        match &self.read {
            Some(read) => Ok(&read.loaded),
            None => unreachable!("read just now"),
        }
    }

    /// The hashes of its blobs, as far as they are known.
    pub fn hashes(&self) -> &Hashes {
        &self.hashes
    }
}

/// What is in a graph's folder: every name the reading may meet, and the stamp of every file it may read.
struct Look {
    entries: Vec<(PathBuf, Option<Stamp>)>,
    /// Whether any later change shows in another look.
    is_settled: bool,
}

impl Look {
    fn take(root: &Path, ignored: &Ignored) -> Look {
        let mut look = Look {
            entries: Vec::new(),
            is_settled: true,
        };
        look.add_folder(root, root, ignored, SystemTime::now());
        look
    }

    /// A folder that can't be listed is one that holds nothing: reading it says what is wrong.
    fn add_folder(&mut self, root: &Path, folder: &Path, ignored: &Ignored, now: SystemTime) {
        let mut entries: Vec<_> = fs::read_dir(folder).into_iter().flatten().flatten().collect();
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                let below = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
                let is_hidden = entry.file_name().as_encoded_bytes().starts_with(b".") && below != Path::new(SERVICE);
                self.entries.push((path.clone(), None));
                if !is_hidden && !ignored.matches(&below) {
                    self.add_folder(root, &path, ignored, now);
                }
            } else {
                // Followed when it is a link, as metadata may be one.
                let stamp = fs::metadata(&path).ok().map(|found| Stamp::of(&found));
                self.is_settled &= stamp.as_ref().is_none_or(|stamp| stamp.is_settled(now));
                self.entries.push((path, stamp));
            }
        }
    }
}
