//! The browsers that were let in, in a file only the person can read, with a hash in place of each one's secret. So one
//! stays in when the server is started again, and a bookmark goes on working.

use grove_local::random_secret;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::http::{HeaderMap, HeaderValue, header};

/// How long a browser is let in, from when it spent its link.
const GOOD_FOR: Duration = Duration::from_secs(90 * 24 * 60 * 60);

pub struct Browsers {
    file: PathBuf,
    /// With the port, as a browser sends a cookie to every port of a host.
    cookie: String,
    /// The hash of each secret, and till when it is good, in seconds since 1970.
    let_in: Mutex<BTreeMap<String, u64>>,
}

fn seconds(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn hash(secret: &str) -> String {
    Sha256::digest(secret)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

impl Browsers {
    /// Those in the file under `home`. One that can't be read lets in nobody.
    pub fn read(home: &Path, port: u16) -> Browsers {
        let file = home.join(".local/state/typed-graph/home/browsers.json");
        let let_in = std::fs::read(&file)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default();
        Browsers {
            file,
            cookie: format!("grove-home-{port}"),
            let_in: Mutex::new(let_in),
        }
    }

    pub fn is_let_in(&self, request: &HeaderMap, now: SystemTime) -> bool {
        self.find(request, now).is_some()
    }

    /// The secret that the request comes with, when it is good.
    fn find<'a>(&self, request: &'a HeaderMap, now: SystemTime) -> Option<&'a str> {
        let let_in = self.let_in.lock().unwrap_or_else(PoisonError::into_inner);
        request
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(';'))
            .filter_map(|pair| pair.trim().split_once('='))
            .filter(|(name, _)| *name == self.cookie)
            .map(|(_, secret)| secret)
            .find(|secret| let_in.get(&hash(secret)).is_some_and(|till| *till > seconds(now)))
    }

    /// Lets the browser that sent `request` in from now on, and returns the `Set-Cookie` that says so. One that is in
    /// already keeps its secret, so opening the page often leaves no trail of them.
    pub fn let_in(&self, request: &HeaderMap, now: SystemTime) -> io::Result<HeaderValue> {
        let secret = self
            .find(request, now)
            .map_or_else(random_secret, |secret| secret.to_owned());
        {
            let mut let_in = self.let_in.lock().unwrap_or_else(PoisonError::into_inner);
            let_in.retain(|_, till| *till > seconds(now));
            let_in.insert(hash(&secret), seconds(now + GOOD_FOR));
            self.write(&let_in)?;
        }
        let cookie = format!(
            "{}={secret}; Path=/; HttpOnly; SameSite=Strict; Max-Age={}",
            self.cookie,
            GOOD_FOR.as_secs()
        );
        HeaderValue::try_from(cookie).map_err(io::Error::other)
    }

    /// In one step, so nobody reads half of it. The mode of a new temporary file is 0600.
    fn write(&self, let_in: &BTreeMap<String, u64>) -> io::Result<()> {
        let folder = self.file.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(folder)?;
        let mut new = tempfile::NamedTempFile::new_in(folder)?;
        serde_json::to_writer(&mut new, let_in)?;
        new.flush()?;
        new.persist(&self.file).map_err(|error| error.error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;
    use std::os::unix::fs::PermissionsExt;

    fn sent_back(set: &HeaderValue) -> HeaderMap {
        let set = set.to_str().expect("text");
        let pair = set.split(';').next().expect("a pair");
        let mut request = HeaderMap::new();
        let value = HeaderValue::try_from(format!("other=x; {pair}")).expect("a value");
        request.insert(header::COOKIE, value);
        request
    }

    #[gtest]
    fn a_browser_stays_in_over_a_restart_until_its_time_is_up() {
        let home = tempfile::tempdir().expect("a folder");
        let now = SystemTime::now();
        let set = Browsers::read(home.path(), 4874)
            .let_in(&HeaderMap::new(), now)
            .expect("kept");
        let request = sent_back(&set);

        let again = Browsers::read(home.path(), 4874);
        expect_true!(again.is_let_in(&request, now));
        expect_true!(again.is_let_in(&request, now + GOOD_FOR / 2));
        expect_false!(again.is_let_in(&request, now + GOOD_FOR));
        expect_false!(again.is_let_in(&HeaderMap::new(), now));
        // The server on another port has others.
        expect_false!(Browsers::read(home.path(), 4875).is_let_in(&request, now));
    }

    #[gtest]
    fn the_file_holds_no_secret_and_is_the_persons_alone() {
        let home = tempfile::tempdir().expect("a folder");
        let browsers = Browsers::read(home.path(), 4874);
        let set = browsers.let_in(&HeaderMap::new(), SystemTime::now()).expect("kept");
        let set = set.to_str().expect("text");
        expect_that!(set, ends_with("; Path=/; HttpOnly; SameSite=Strict; Max-Age=7776000"));
        let secret = &set["grove-home-4874=".len()..][..64];

        let text = std::fs::read_to_string(&browsers.file).expect("a file");
        expect_that!(text, not(contains_substring(secret)));
        let mode = browsers.file.metadata().expect("a file").permissions().mode();
        expect_eq!(mode & 0o777, 0o600);
    }

    #[gtest]
    fn a_browser_that_is_in_keeps_its_secret() {
        let home = tempfile::tempdir().expect("a folder");
        let browsers = Browsers::read(home.path(), 4874);
        let now = SystemTime::now();
        let first = browsers.let_in(&HeaderMap::new(), now).expect("kept");
        let second = browsers.let_in(&sent_back(&first), now).expect("kept");
        expect_eq!(first, second);
        expect_eq!(browsers.let_in.lock().expect("a lock").len(), 1);
    }
}
