//! What `grove remote serve` leaves for the other commands, in `~/.local/state/typed-graph/remote/`: where each page is
//! at hand, how the extensions there stand, and which notices were brought.

use crate::api::Rows;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

const PORTS: &str = "pages.json";
const EXTENSIONS: &str = "extensions.json";
const NOTICES: &str = "notices.json";

/// The extensions of a server as they were last told, and why it can't be asked now.
#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct Found {
    pub rows: Rows,
    pub problem: Option<String>,
}

fn folder(home: &Path) -> PathBuf {
    home.join(".local/state/typed-graph/remote")
}

/// What is in the file; nothing when it can't be read, as `serve` finds it all out again.
fn read<T: DeserializeOwned + Default>(home: &Path, name: &str) -> T {
    let text = std::fs::read(folder(home).join(name)).ok();
    text.and_then(|text| serde_json::from_slice(&text).ok())
        .unwrap_or_default()
}

fn write(home: &Path, name: &str, value: &impl Serialize) -> io::Result<()> {
    let folder = folder(home);
    std::fs::create_dir_all(&folder)?;
    let mut new = tempfile::NamedTempFile::new_in(&folder)?;
    serde_json::to_writer(&mut new, value)?;
    new.persist(folder.join(name)).map_err(|e| e.error)?;
    Ok(())
}

/// The port of each page, by its name, `classify@home`.
pub fn read_ports(home: &Path) -> BTreeMap<String, u16> {
    read(home, PORTS)
}

pub fn write_ports(home: &Path, ports: &BTreeMap<String, u16>) -> io::Result<()> {
    write(home, PORTS, ports)
}

pub fn read_extensions(home: &Path) -> BTreeMap<String, Found> {
    read(home, EXTENSIONS)
}

pub fn write_extensions(home: &Path, found: &BTreeMap<String, Found>) -> io::Result<()> {
    write(home, EXTENSIONS, found)
}

/// What to ask after, for each server.
pub fn read_notices(home: &Path) -> BTreeMap<String, String> {
    read(home, NOTICES)
}

pub fn write_notices(home: &Path, last: &BTreeMap<String, String>) -> io::Result<()> {
    write(home, NOTICES, last)
}

/// Takes the server out, so that one added later by the same name starts anew. What can't be written is written over by
/// `serve`.
pub fn forget(home: &Path, server: &str) {
    let mut found = read_extensions(home);
    let mut last = read_notices(home);
    if found.remove(server).is_some() {
        let _ = write_extensions(home, &found);
    }
    if last.remove(server).is_some() {
        let _ = write_notices(home, &last);
    }
}
