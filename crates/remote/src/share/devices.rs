//! The devices that may use this computer's graphs, and what each was given: kept in a file only the person can read,
//! with a hash in place of the token.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use subtle::ConstantTimeEq;

#[derive(Clone, Deserialize, Serialize)]
pub struct Device {
    pub name: String,
    /// The SHA-256 of its token, in hexadecimal. The token is 32 random bytes, so it can't be guessed from it.
    token: String,
    /// By their folders, since a graph's name may change with those beside it.
    pub graphs: Vec<PathBuf>,
    /// The extensions whose pages it may open.
    pub pages: Vec<String>,
}

fn file(home: &Path) -> PathBuf {
    home.join(".local/state/typed-graph/devices.json")
}

pub fn read(home: &Path) -> io::Result<Vec<Device>> {
    match fs::read(file(home)) {
        Ok(text) => Ok(serde_json::from_slice(&text)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// Replaces the file in one step, so nobody reads half of it.
pub fn write(home: &Path, devices: &[Device]) -> io::Result<()> {
    let file = file(home);
    let folder = file.parent().unwrap_or(home);
    fs::create_dir_all(folder)?;
    // Its mode is 0600.
    let mut new = tempfile::NamedTempFile::new_in(folder)?;
    new.as_file().set_permissions(Permissions::from_mode(0o600))?;
    serde_json::to_writer_pretty(&mut new, devices)?;
    new.flush()?;
    new.persist(file).map_err(|e| e.error)?;
    Ok(())
}

/// A new device and its token, which is kept nowhere.
pub fn make(name: String, graphs: Vec<PathBuf>, pages: Vec<String>) -> (Device, String) {
    let secret = grove_local::random_secret();
    let token = hash(&secret);
    let device = Device {
        name,
        token,
        graphs,
        pages,
    };
    (device, secret)
}

fn hash(secret: &str) -> String {
    let digest = Sha256::digest(secret.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Device {
    /// The device as it is in the file now, with the same token; none when it was taken out.
    pub fn look_again(&self, home: &Path) -> Option<Device> {
        read(home).ok()?.into_iter().find(|device| device.token == self.token)
    }
}

/// The device whose token this is.
pub fn find(devices: Vec<Device>, secret: &str) -> Option<Device> {
    let given = hash(secret);
    devices
        .into_iter()
        .find(|device| bool::from(device.token.as_bytes().ct_eq(given.as_bytes())))
}
