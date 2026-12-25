//! What was read out of a graph's files, on disk: `~/.local/state/typed-graph/search/<graph>/`, with a file for each text
//! and for the vectors of each.
//!
//! All of it can be worked out again from the graph. It holds what the files say, so only the person can read it, and it
//! goes when the graph is no longer in the configuration.

use super::key;
use super::meaning::Vectors;
use crate::state;
use std::collections::HashSet;
use std::fs::{self, DirBuilder};
use std::io::{self, Write};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

/// Another when a file is read otherwise than before, so that all are read again.
const TEXTS: &str = "texts-1";
/// Another when texts are cut otherwise, or their vectors are written otherwise.
const VECTORS: &str = "vectors-1";

#[derive(Clone)]
pub struct Store(PathBuf);

fn all(home: &Path) -> PathBuf {
    state::folder(home).join("search")
}

fn name_of(root: &Path) -> String {
    let real = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    key(&[&real.to_string_lossy()])[..16].to_owned()
}

/// Takes away what is kept of graphs that aren't among these.
pub fn sweep<'a>(home: &Path, roots: impl Iterator<Item = &'a Path>) {
    let names: HashSet<String> = roots.map(name_of).collect();
    keep_only(&all(home), |name| names.contains(name));
}

/// Deletes the entries of the folder that aren't wanted. What can't be deleted stays: it does no harm.
fn keep_only(folder: &Path, is_wanted: impl Fn(&str) -> bool) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_name().to_str().is_some_and(&is_wanted) {
            continue;
        }
        let _ = if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            fs::remove_dir_all(entry.path())
        } else {
            fs::remove_file(entry.path())
        };
    }
}

fn vectors_of(model: &str) -> String {
    format!("{VECTORS}-{}", &key(&[model])[..16])
}

impl Store {
    pub fn of(home: &Path, root: &Path) -> Store {
        Store(all(home).join(name_of(root)))
    }

    /// The text that is kept, which is empty for a file that has none.
    pub fn text(&self, key: &str) -> Option<String> {
        fs::read_to_string(self.0.join(TEXTS).join(key)).ok()
    }

    pub fn keep_text(&self, key: &str, text: &str) {
        // Without it the file is only read again.
        let _ = write(&self.0.join(TEXTS), key, text.as_bytes());
    }

    pub fn vectors(&self, model: &str, key: &str) -> Option<Vectors> {
        Vectors::parse(fs::read(self.0.join(vectors_of(model)).join(key)).ok()?)
    }

    pub fn keep_vectors(&self, model: &str, key: &str, vectors: &Vectors) {
        let _ = write(&self.0.join(vectors_of(model)), key, vectors.bytes());
    }

    /// Takes away the texts that aren't among these, and what an older `grove` or another model left.
    pub fn keep_only_texts(&self, keys: &HashSet<&str>, model: Option<&str>) {
        let vectors = model.map(vectors_of);
        keep_only(&self.0, |name| name == TEXTS || Some(name) == vectors.as_deref());
        keep_only(&self.0.join(TEXTS), |name| keys.contains(name));
    }

    pub fn keep_only_vectors(&self, model: &str, keys: &HashSet<&str>) {
        keep_only(&self.0.join(vectors_of(model)), |name| keys.contains(name));
    }
}

/// Writes the file in one step, so that nobody reads half of it. Only the person can read it.
fn write(folder: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(bytes)?;
    file.persist(folder.join(name)).map_err(|e| e.error)?;
    Ok(())
}
