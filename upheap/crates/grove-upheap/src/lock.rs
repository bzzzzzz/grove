//! One server to a graph: a second would overwrite the first's changes.

use crate::Failure;
use grove_person::Fault;
use std::fs::{File, TryLockError};
use std::path::Path;

/// The exclusive lock on a graph's `.typed-graph/upheap.lock`, held until this is dropped. `.typed-graph/` is `grove`'s
/// own working folder, not part of the graph.
pub struct Lock {
    _file: File,
}

pub fn take(graph: &Path) -> Result<Lock, Failure> {
    let folder = graph.join(".typed-graph");
    let path = folder.join("upheap.lock");
    let io = |source| Fault::Io {
        path: path.clone(),
        source,
    };
    std::fs::create_dir_all(&folder).map_err(io)?;
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(io)?;
    match file.try_lock() {
        Ok(()) => Ok(Lock { _file: file }),
        Err(TryLockError::WouldBlock) => Err(Failure::Said(format!(
            "Another grove upheap serve is running on {}.",
            graph.display()
        ))),
        Err(TryLockError::Error(source)) => Err(io(source).into()),
    }
}
