//! The hashes of blobs, remembered with what the file system said of each file when it was read.

use crate::read::hex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{File, Metadata};
use std::io::{self, BufRead};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How old a file's last change must be for its stamp to tell the next one. Some file systems count in steps of two
/// seconds, and two changes within one step look the same.
pub const SETTLES_WITHIN: Duration = Duration::from_secs(2);

/// What the file system says of a file. It changes with the content: a program can set `modified` back, not `changed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    device: u64,
    inode: u64,
    size: u64,
    /// In nanoseconds since 1970, as is `changed`.
    modified: i64,
    changed: i64,
}

impl Stamp {
    pub fn of(found: &Metadata) -> Stamp {
        let nanoseconds = |seconds: i64, rest: i64| seconds.saturating_mul(1_000_000_000).saturating_add(rest);
        Stamp {
            device: found.dev(),
            inode: found.ino(),
            size: found.size(),
            modified: nanoseconds(found.mtime(), found.mtime_nsec()),
            changed: nanoseconds(found.ctime(), found.ctime_nsec()),
        }
    }

    /// Whether any later change shows in the stamp. Told by `changed` alone, which no program can set.
    pub fn is_settled(&self, now: SystemTime) -> bool {
        let now = now.duration_since(UNIX_EPOCH).unwrap_or_default();
        now.saturating_sub(SETTLES_WITHIN).as_nanos() as i64 > self.changed
    }
}

/// The hashes of the blobs that aren't text, by the file's path. One is believed as long as the file's stamp is the same.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Hashes(HashMap<String, (Stamp, String)>);

impl Hashes {
    /// The size and hash of the file.
    pub(crate) fn find(&mut self, path: &Path) -> io::Result<(u64, String)> {
        let file = File::open(path)?;
        let stamp = Stamp::of(&file.metadata()?);
        // A path that isn't UTF-8 is hashed each time.
        let key = path.to_str();
        if let Some((known, hash)) = key.and_then(|key| self.0.get(key))
            && *known == stamp
        {
            return Ok((stamp.size, hash.clone()));
        }
        let now = SystemTime::now();
        let (size, hash) = hash_stream(&file)?;
        let is_same = Stamp::of(&file.metadata()?) == stamp;
        if let Some(key) = key
            && is_same
            && stamp.is_settled(now)
        {
            self.0.insert(key.to_owned(), (stamp, hash.clone()));
        }
        Ok((size, hash))
    }

    /// Forgets the files that aren't among these.
    pub(crate) fn keep_only<'a>(&mut self, files: impl Iterator<Item = &'a PathBuf>) {
        let files: HashSet<&str> = files.filter_map(|file| file.to_str()).collect();
        self.0.retain(|path, _| files.contains(path.as_str()));
    }
}

/// The size and hash of what is in the file, read in a stream so a large blob isn't held in memory.
fn hash_stream(file: &File) -> io::Result<(u64, String)> {
    let mut reader = io::BufReader::with_capacity(1 << 16, file);
    let mut hasher = Sha256::new();
    let mut size = 0;
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            break;
        }
        hasher.update(chunk);
        let read = chunk.len();
        reader.consume(read);
        size += read as u64;
    }
    Ok((size, format!("sha256:{}", hex(&hasher.finalize()))))
}
