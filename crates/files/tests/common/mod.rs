//! Graph folders, and what the tests write in them.

// Each test file uses a part of it.
#![allow(dead_code)]

use serde_json::Value;
use std::fs;
use std::path::Path;
use tempfile::TempDir;
use typed_graph_core::{ApplyOptions, Edit};
use typed_graph_files::{ApplyError, Hashes, Written, apply_with};

/// A graph folder holding the given files, each written with its parent folders.
pub fn graph(files: &[(&str, &str)]) -> TempDir {
    let dir = TempDir::new().expect("a temp dir");
    put(dir.path(), "graph.toml", "format = \"0.1\"\n");
    for (path, content) in files {
        put(dir.path(), path, content);
    }
    dir
}

pub fn put(root: &Path, path: &str, content: impl AsRef<[u8]>) {
    let full = root.join(path);
    fs::create_dir_all(full.parent().expect("a parent")).expect("created folders");
    fs::write(full, content).expect("written file");
}

pub fn edits(value: Value) -> Vec<Edit> {
    serde_json::from_value(value).expect("valid edits")
}

/// Applies the edits, with no hash known.
pub fn apply(root: &Path, edits: &[Edit], options: &ApplyOptions) -> Result<Written, ApplyError> {
    apply_with(root, edits, options, &mut Hashes::default())
}
