//! Programs that a test runs.

use serde_json::Value;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::Write;
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// A port that nothing listens on, and that no other test of the same program gets. Below those the system gives to
/// outgoing connections, or one of them could take it before the server does.
pub fn free_port() -> u16 {
    free_port_below(30_000)
}

/// Such a port from 10,000 up to `end`.
pub fn free_port_below(end: u16) -> u16 {
    static START: LazyLock<u64> = LazyLock::new(|| RandomState::new().build_hasher().finish() >> 1);
    static TAKEN: AtomicU64 = AtomicU64::new(0);
    let ports = u64::from(end - 10_000);
    loop {
        let next = (*START + TAKEN.fetch_add(1, Ordering::Relaxed)) % ports;
        let port = 10_000 + next as u16;
        // Asked by connecting: a listener opened here could be inherited by a program another test starts just then,
        // and would hold the port.
        if TcpStream::connect(("127.0.0.1", port)).is_err() {
            return port;
        }
    }
}

/// Makes the file a program that can be run. A process of its own writes a copy in its place: a file this process has
/// open for writing is also open in what other tests start meanwhile, and Linux runs no file that is.
pub fn make_executable(path: &Path) {
    let done = Command::new("/bin/sh")
        .args([
            "-c",
            "cp \"$0\" \"$0.new\" && chmod 755 \"$0.new\" && mv \"$0.new\" \"$0\"",
        ])
        .arg(path)
        .status();
    assert!(done.expect("sh runs").success(), "a program");
}

/// Runs the program to its end with `input` on its standard input, which it may leave unread.
pub fn run_with(command: &mut Command, input: &str) -> Output {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the program runs");
    // It may refuse without reading it, and then what it printed says so.
    let _ = child.stdin.take().expect("piped").write_all(input.as_bytes());
    child.wait_with_output().expect("the program ends")
}

/// Runs `git` in a folder, and returns what it printed.
pub fn git(folder: &Path, args: &[&str]) -> String {
    let output = Command::new("git").arg("-C").arg(folder).args(args).output();
    let answer = Answer::from(output.expect("git runs"));
    assert_eq!(answer.code, Some(0), "git {args:?}: {}", answer.err);
    answer.out
}

/// How a program ended, and what it printed.
pub struct Answer {
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

impl From<Output> for Answer {
    fn from(output: Output) -> Answer {
        Answer {
            code: output.status.code(),
            out: String::from_utf8_lossy(&output.stdout).into_owned(),
            err: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }
}

impl Answer {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.out).unwrap_or_else(|e| panic!("{e}: {}{}", self.out, self.err))
    }

    /// The exit code and the code of the refusal.
    pub fn refusal(&self) -> (Option<i32>, String) {
        (self.code, self.refused("code"))
    }

    /// What the refusal says as `key`.
    pub fn refused(&self, key: &str) -> String {
        let refusal: Value = serde_json::from_str(&self.err).unwrap_or_default();
        refusal[key].as_str().unwrap_or_default().to_owned()
    }
}

/// A program that runs until this is dropped, so a failing test leaves nothing running. It is asked to end, so that it
/// ends what it runs itself.
pub struct Running(pub Child);

impl Running {
    /// Asks it to end, and waits for it.
    pub fn stop(&mut self) {
        if self.0.try_wait().is_ok_and(|status| status.is_none()) {
            let _ = Command::new("kill").arg(self.0.id().to_string()).status();
        }
        let _ = self.0.wait();
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The same, but ended without being asked, which is sooner: for one that runs nothing itself.
pub struct Killed(pub Child);

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// What `look` finds, once it does. Fails after half a minute.
pub fn wait_for<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let until = Instant::now() + Duration::from_secs(30);
    while Instant::now() < until {
        if let Some(found) = look() {
            return found;
        }
        sleep(Duration::from_millis(50));
    }
    panic!("waited too long for {what}");
}

/// Waits until it is so. Fails after half a minute.
pub fn wait_until(what: &str, mut is_so: impl FnMut() -> bool) {
    wait_for(what, || is_so().then_some(()));
}

/// Checks what `grove` read of what the extension says of itself, in a home with nothing in it: each part of `expected`.
///
/// # Panics
///
/// When `grove` read something else, or the extension isn't listed.
pub fn expect_says(extension: &str, expected: &Value) {
    let home = tempfile::tempdir().expect("a folder");
    let output = crate::keep_secrets_in(home.path(), &mut Command::new(crate::program("grove")))
        .arg("extensions")
        .output()
        .expect("grove runs");
    let listed: Vec<Value> = serde_json::from_slice(&output.stdout).expect("JSON");
    let own = listed.into_iter().find(|one| one["name"] == extension);
    let says = own.expect("it is listed")["description"].take();
    for (part, value) in expected.as_object().expect("an object") {
        assert_eq!(&says[part], value, "{part} of {extension}");
    }
}
