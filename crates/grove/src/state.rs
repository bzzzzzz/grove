//! What the service runs, for `grove extensions` to tell.
//!
//! The service keeps it in a file, and holds a lock beside it for as long as it runs. The lock goes with the process
//! however it ends, so the file of a service that is gone is never believed. The file says nothing of what an extension
//! printed.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// One extension the service runs: its `serve`, or its `changed` on a graph.
#[derive(Clone, Deserialize, Serialize)]
pub struct Running {
    pub extension: String,
    /// The graph's root; none for a `serve`.
    pub graph: Option<PathBuf>,
    /// How it ended last, when that was a failure and it hasn't run since.
    pub failure: Option<String>,
    /// When a `serve` that ended is started again.
    pub retry_at: Option<String>,
}

pub fn folder(home: &Path) -> PathBuf {
    home.join(".local/state/typed-graph")
}

fn state_file(home: &Path) -> PathBuf {
    folder(home).join("service.json")
}

fn lock_file(home: &Path) -> PathBuf {
    folder(home).join("service.lock")
}

/// What the running service runs; `None` when no service runs.
pub fn read(home: &Path) -> Option<Vec<Running>> {
    let lock = File::open(lock_file(home)).ok()?;
    match lock.try_lock_shared() {
        Err(TryLockError::WouldBlock) => {}
        Ok(()) | Err(TryLockError::Error(_)) => return None,
    }
    let text = fs::read(state_file(home)).ok()?;
    serde_json::from_slice(&text).ok()
}

type Key = (String, Option<PathBuf>);

/// The service's own side of it.
pub struct Board {
    home: PathBuf,
    /// Held until the process ends.
    _lock: File,
    /// `None` once the service is ending.
    running: Mutex<Option<BTreeMap<Key, Running>>>,
}

impl Board {
    /// Takes the lock, and waits for it while another service has it. `on_wait` is called once, when that takes longer
    /// than somebody only looking.
    pub fn take(home: &Path, on_wait: impl FnOnce()) -> io::Result<Board> {
        fs::create_dir_all(folder(home))?;
        let lock = File::options().create(true).append(true).open(lock_file(home))?;
        let start = Instant::now();
        let mut on_wait = Some(on_wait);
        loop {
            match lock.try_lock() {
                Ok(()) => break,
                Err(TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(50)),
                Err(TryLockError::Error(e)) => return Err(e),
            }
            if start.elapsed() > Duration::from_secs(1)
                && let Some(on_wait) = on_wait.take()
            {
                on_wait();
            }
        }
        let board = Board {
            home: home.to_path_buf(),
            _lock: lock,
            running: Mutex::new(Some(BTreeMap::new())),
        };
        board.write(&BTreeMap::new())?;
        Ok(board)
    }

    /// Says how it stands with an extension the service runs.
    pub fn set(&self, running: Running) {
        self.change(|all| {
            all.insert((running.extension.clone(), running.graph.clone()), running);
        });
    }

    /// The service doesn't run this one any more.
    pub fn remove(&self, extension: &str, graph: Option<&Path>) {
        self.change(|all| {
            all.remove(&(extension.to_owned(), graph.map(Path::to_path_buf)));
        });
    }

    /// Takes the file away, for good.
    pub fn close(&self) {
        *self.running.lock().unwrap_or_else(PoisonError::into_inner) = None;
        let _ = fs::remove_file(state_file(&self.home));
    }

    fn change(&self, change: impl FnOnce(&mut BTreeMap<Key, Running>)) {
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(all) = running.as_mut() {
            change(all);
            // What the service does matters more than telling of it.
            let _ = self.write(all);
        }
    }

    fn write(&self, all: &BTreeMap<Key, Running>) -> io::Result<()> {
        let mut new = tempfile::NamedTempFile::new_in(folder(&self.home))?;
        serde_json::to_writer(&mut new, &all.values().collect::<Vec<_>>())?;
        new.flush()?;
        new.persist(state_file(&self.home)).map_err(|e| e.error)?;
        Ok(())
    }
}
