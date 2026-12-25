//! The devices that may use this computer's graphs, and what each was given: kept in a file only the person can read,
//! with a hash in place of the token.
//!
//! A device is another computer, whose `grove remote` sends its token, or a browser, such as a phone's, which keeps it in a
//! cookie. Neither's token does for the other.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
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
    /// Of a browser alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser: Option<Browser>,
}

/// How long the link that lets a browser in is good.
pub const LINK_GOOD_FOR: Duration = Duration::from_secs(10 * 60);
/// How long a browser is let in, from when it spent its link.
pub const BROWSER_GOOD_FOR: Duration = Duration::from_secs(90 * 24 * 60 * 60);

#[derive(Clone, Deserialize, Serialize)]
pub struct Browser {
    /// Where it finds this computer.
    pub address: String,
    /// Of the link that wasn't used yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    code: Option<Code>,
    /// Till when its token is good, in seconds since 1970; 0 when it has none yet.
    #[serde(default)]
    until: u64,
}

#[derive(Clone, Deserialize, Serialize)]
struct Code {
    /// Its SHA-256, as for a token.
    hash: String,
    until: u64,
}

fn seconds(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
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

/// Changes the devices, one change at a time: the server writes too, when a browser spends its link. Nothing is written
/// when `change` fails.
pub fn update<T, E: From<io::Error>>(
    home: &Path,
    change: impl FnOnce(&mut Vec<Device>) -> Result<T, E>,
) -> Result<T, E> {
    let lock = file(home).with_extension("lock");
    fs::create_dir_all(lock.parent().unwrap_or(home))?;
    let lock = fs::File::create(lock)?;
    // Given back when it is closed.
    lock.lock()?;
    let mut devices = read(home)?;
    let done = change(&mut devices)?;
    write(home, &devices)?;
    Ok(done)
}

/// Replaces the file in one step, so nobody reads half of it.
fn write(home: &Path, devices: &[Device]) -> io::Result<()> {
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
        browser: None,
    };
    (device, secret)
}

/// A new browser, to be let in at `address` by a link made with `Device::make_code`.
pub fn make_browser(name: String, graphs: Vec<PathBuf>, pages: Vec<String>, address: String) -> Device {
    Device {
        name,
        token: String::new(),
        graphs,
        pages,
        browser: Some(Browser {
            address,
            code: None,
            until: 0,
        }),
    }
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

    /// Tells this sign-in from every other, and can't be used as one.
    pub fn id(&self) -> &str {
        &self.token
    }

    /// The code of a new link for a browser, in place of the one before; none for another computer. What it signed in with
    /// before stays good until the link is used.
    pub fn make_code(&mut self, now: SystemTime) -> Option<String> {
        let browser = self.browser.as_mut()?;
        let secret = grove_local::random_secret();
        browser.code = Some(Code {
            hash: hash(&secret),
            until: seconds(now + LINK_GOOD_FOR),
        });
        Some(secret)
    }

    fn has_code(&self, code: &str, now: SystemTime) -> bool {
        let made = self.browser.as_ref().and_then(|browser| browser.code.as_ref());
        made.is_some_and(|made| is_of(&made.hash, code) && made.until > seconds(now))
    }

    pub fn is_signed_in(&self, now: SystemTime) -> bool {
        self.browser
            .as_ref()
            .is_some_and(|browser| !self.token.is_empty() && browser.until > seconds(now))
    }
}

fn is_of(kept: &str, secret: &str) -> bool {
    kept.as_bytes().ct_eq(hash(secret).as_bytes()).into()
}

/// The computer whose token this is.
pub fn find(devices: Vec<Device>, secret: &str) -> Option<Device> {
    devices
        .into_iter()
        .find(|device| device.browser.is_none() && is_of(&device.token, secret))
}

/// The browser whose token this is, while it is good.
pub fn find_browser(devices: Vec<Device>, secret: &str, now: SystemTime) -> Option<Device> {
    devices
        .into_iter()
        .find(|device| device.is_signed_in(now) && is_of(&device.token, secret))
}

/// Whether `spend` would take the code.
pub fn is_good(devices: &[Device], code: &str, now: SystemTime) -> bool {
    devices.iter().any(|device| device.has_code(code, now))
}

/// Spends the code of a link: the browser it was made for gets a new token, which is returned, and the one it had stops
/// working. None when the code isn't good.
pub fn spend(devices: &mut [Device], code: &str, now: SystemTime) -> Option<String> {
    let device = devices.iter_mut().find(|device| device.has_code(code, now))?;
    let browser = device.browser.as_mut()?;
    let secret = grove_local::random_secret();
    device.token = hash(&secret);
    browser.code = None;
    browser.until = seconds(now + BROWSER_GOOD_FOR);
    Some(secret)
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    fn phone() -> Device {
        make_browser(
            "phone".to_owned(),
            Vec::new(),
            vec!["browse".to_owned()],
            "https://home.example".to_owned(),
        )
    }

    #[gtest]
    fn a_link_lets_a_browser_in_once_and_for_a_time() {
        let now = SystemTime::now();
        let mut devices = vec![phone()];
        let code = devices[0].make_code(now).expect("a code");
        expect_false!(devices[0].is_signed_in(now));
        expect_eq!(spend(&mut devices, "", now), None);
        expect_eq!(spend(&mut devices, &code, now + LINK_GOOD_FOR), None);

        let token = spend(&mut devices, &code, now).expect("a token");

        expect_eq!(spend(&mut devices, &code, now), None);
        expect_true!(find_browser(devices.clone(), &token, now).is_some());
        for (secret, at) in [
            ("", now),
            (code.as_str(), now),
            (token.as_str(), now + BROWSER_GOOD_FOR),
        ] {
            expect_true!(find_browser(devices.clone(), secret, at).is_none(), "{secret}");
        }
    }

    #[gtest]
    fn a_new_link_ends_the_one_before_and_using_it_ends_the_sign_in_before() {
        let now = SystemTime::now();
        let mut devices = vec![phone()];
        let first = devices[0].make_code(now).expect("a code");
        let second = devices[0].make_code(now).expect("a code");
        expect_eq!(spend(&mut devices, &first, now), None);
        let before = spend(&mut devices, &second, now).expect("a token");

        let third = devices[0].make_code(now).expect("a code");
        expect_true!(find_browser(devices.clone(), &before, now).is_some());
        let after = spend(&mut devices, &third, now).expect("a token");

        expect_true!(find_browser(devices.clone(), &before, now).is_none());
        expect_true!(find_browser(devices, &after, now).is_some());
    }

    #[gtest]
    fn the_token_of_a_computer_and_of_a_browser_do_not_do_for_each_other() {
        let now = SystemTime::now();
        let (laptop, of_laptop) = make("laptop".to_owned(), Vec::new(), Vec::new());
        let mut devices = vec![laptop, phone()];
        expect_eq!(devices[0].make_code(now), None);
        let code = devices[1].make_code(now).expect("a code");
        let of_phone = spend(&mut devices, &code, now).expect("a token");

        expect_true!(find(devices.clone(), &of_phone).is_none());
        expect_true!(find(devices.clone(), "").is_none());
        expect_true!(find_browser(devices.clone(), &of_laptop, now).is_none());
        expect_true!(find(devices, &of_laptop).is_some());
    }
}
