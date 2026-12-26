//! Processes that a program under test leaves behind, for the tests of ending them.
//!
//! What stays is the test binary itself, started again to run one test that calls [`stay_if_leftover`]. A system `sleep`
//! is no use: on macOS the environment of Apple's own programs can't be read, so a mark in it would never be seen, as it
//! is on the dev servers and watchers that are real leftovers.

use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

const STAYS: &str = "GROVE_TEST_STAYS";

/// The body of a leftover, for a test that does nothing else. Does nothing unless [`Leftover::start`] started it.
pub fn stay_if_leftover() {
    if std::env::var_os(STAYS).is_some() {
        sleep(Duration::from_secs(60));
    }
}

/// The process id of a leftover. It is killed on drop, so a test that fails early leaves nothing behind.
pub struct Leftover(pub u32);

impl Leftover {
    /// Starts one that runs the test named `body`, detached as a real one is: in a process group of its own, its shell
    /// gone and the process reparented to init. `first` is run in that shell before, and its settings are kept; `set`
    /// changes the shell's environment and folder. Returns once the shell has become the leftover, as until then its
    /// environment and folder can't be read.
    ///
    /// # Panics
    ///
    /// When it doesn't start within 10 seconds.
    pub fn start(body: &str, first: &str, set: impl FnOnce(&mut Command)) -> Leftover {
        let exe = std::env::current_exe().expect("this program");
        let mut shell = Command::new("sh");
        shell
            .arg("-c")
            .arg(format!(
                "({first} exec \"$0\" --exact {body}) >/dev/null 2>&1 & echo $!"
            ))
            .arg(&exe)
            .env(STAYS, "1")
            .process_group(0);
        set(&mut shell);
        let output = shell.output().expect("sh runs");
        let printed = String::from_utf8_lossy(&output.stdout);
        let leftover = Leftover(printed.trim().parse().expect("a process id"));
        let deadline = Instant::now() + Duration::from_secs(10);
        while !runs(leftover.0, &exe) {
            assert!(Instant::now() < deadline, "the leftover didn't start");
            sleep(Duration::from_millis(10));
        }
        leftover
    }
}

impl Drop for Leftover {
    fn drop(&mut self) {
        let _ = Command::new("kill")
            .args(["-KILL", &self.0.to_string()])
            .stderr(Stdio::null())
            .status();
    }
}

/// Whether `pid` runs `exe` now. Its command line starts with it only once it has exec'd: before, it is the shell's,
/// which names the program too.
fn runs(pid: u32, exe: &Path) -> bool {
    Command::new("ps")
        .args(["-o", "command=", "-p", &pid.to_string()])
        .output()
        .is_ok_and(|output| {
            String::from_utf8_lossy(&output.stdout)
                .trim_start()
                .starts_with(&*exe.to_string_lossy())
        })
}

pub fn is_alive(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Waits up to 10 seconds for `pid` to be gone: init reaps it after it is signalled, slowly on a busy machine.
pub fn is_gone_soon(pid: u32) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while is_alive(pid) {
        if Instant::now() >= deadline {
            return false;
        }
        sleep(Duration::from_millis(20));
    }
    true
}
