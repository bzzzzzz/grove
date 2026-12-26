//! Ending what an agent run left running: a dev server, a watcher or a build daemon the tool started and didn't end.
//! They are found by the `UPHEAP_RUN` entry in their environment, which every process the tool starts inherits and
//! which survives `setsid` and reparenting, where a process group or a process tree doesn't. A directory being removed
//! is cleared by the working directory of its processes instead, which also covers runs from before this existed.
//! Only processes of the user running `upheap` are signalled, and never `upheap` itself.

use std::path::Path;

/// A process that was ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ended {
    pub pid: u32,
    pub name: String,
    /// It was still there after the grace and needed `SIGKILL`.
    pub killed: bool,
}

/// Ends every process whose environment has `UPHEAP_RUN=<run_id>`, and returns them. Blocks for up to the grace.
pub fn end_run(run_id: &str) -> Vec<Ended> {
    use sysinfo::{ProcessRefreshKind, UpdateKind};

    let entry = format!("UPHEAP_RUN={run_id}");
    // Compared whole: `UPHEAP_RUN=ab` is not run `a`'s.
    let ended = end(
        ProcessRefreshKind::nothing()
            .with_environ(UpdateKind::Always)
            .with_user(UpdateKind::Always),
        |process| {
            process
                .environ()
                .iter()
                .any(|var| var.as_encoded_bytes() == entry.as_bytes())
        },
    );
    for process in &ended {
        tracing::info!(run_id, pid = process.pid, name = %process.name, killed = process.killed, "ended a process the run left behind");
    }
    ended
}

/// Ends every process whose working directory is `dir` or inside it, and returns them. Blocks for up to the grace.
pub fn end_inside(dir: &Path) -> Vec<Ended> {
    use sysinfo::{ProcessRefreshKind, UpdateKind};

    // The system may report another spelling of the same place, such as `/private/var` for `/var` on macOS.
    let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_owned());
    let ended = end(
        ProcessRefreshKind::nothing()
            .with_cwd(UpdateKind::Always)
            .with_user(UpdateKind::Always),
        |process| process.cwd().is_some_and(|cwd| cwd.starts_with(&dir)),
    );
    for process in &ended {
        tracing::info!(dir = %dir.display(), pid = process.pid, name = %process.name, killed = process.killed, "ended a process working in a directory being removed");
    }
    ended
}

/// How often the processes are looked for again while they end.
const RESCAN_EVERY: std::time::Duration = std::time::Duration::from_millis(75);

/// Sends `TERM` to every process of this user, other than this one, that `matches`; scans again until none is left or
/// the grace is over, and sends `KILL` to what the last scan found. The scan is repeated rather than polling the pids,
/// so a pid reused meanwhile doesn't match, and a process respawned during the grace is found.
fn end(refresh: sysinfo::ProcessRefreshKind, matches: impl Fn(&sysinfo::Process) -> bool) -> Vec<Ended> {
    use rustix::process::{Pid, Signal, kill_process};
    use sysinfo::{ProcessesToUpdate, System};

    // Nothing can be read, so nothing is ended: a scan never fails the run.
    let mut system = match System::new() {
        Ok(system) => system,
        Err(err) => {
            tracing::warn!(error = %err, "couldn't read the process table, so nothing left running was ended");
            return Vec::new();
        }
    };
    let me = rustix::process::getuid().as_raw();
    let own_pid = std::process::id();
    // On Linux each thread is listed as a process too, sharing the environment and directory of its own: one leftover
    // would be reported once per thread.
    let refresh = refresh.without_tasks();
    let mut scan = || -> Vec<Ended> {
        system.refresh_processes_specifics(ProcessesToUpdate::All, true, refresh);
        system
            .processes()
            .values()
            .filter(|process| process.pid().as_u32() != own_pid)
            .filter(|process| process.user_id().is_some_and(|user| **user == me))
            .filter(|process| matches(process))
            .map(|process| Ended {
                pid: process.pid().as_u32(),
                name: process.name().to_string_lossy().into_owned(),
                killed: false,
            })
            .collect()
    };
    // A process that is gone already is what was wanted, so a failed signal is ignored.
    let signal = |found: &[Ended], signal: Signal| {
        for process in found {
            if let Some(pid) = i32::try_from(process.pid).ok().and_then(Pid::from_raw) {
                let _ = kill_process(pid, signal);
            }
        }
    };

    let mut ended = scan();
    if ended.is_empty() {
        return ended;
    }
    signal(&ended, Signal::TERM);
    let deadline = std::time::Instant::now() + super::process::STOP_GRACE;
    let last = loop {
        std::thread::sleep(RESCAN_EVERY);
        let found = scan();
        if found.is_empty() || std::time::Instant::now() >= deadline {
            break found;
        }
    };
    signal(&last, Signal::KILL);
    for process in last {
        match ended.iter_mut().find(|known| known.pid == process.pid) {
            Some(known) => known.killed = true,
            None => ended.push(Ended {
                killed: true,
                ..process
            }),
        }
    }
    ended
}

#[cfg(all(test, unix))]
mod tests {
    use googletest::prelude::*;
    use grove_testing::{Leftover, is_alive, is_gone_soon, stay_if_leftover};

    use super::*;

    /// Not a test: the body of a leftover.
    #[gtest]
    fn stays_for_a_leftover() {
        stay_if_leftover();
    }

    /// Starts a leftover with `UPHEAP_RUN=<run_id>`. `first` is run in its shell before, and its settings are kept.
    fn start_leftover(first: &str, run_id: &str) -> Leftover {
        Leftover::start("agent::leftovers::tests::stays_for_a_leftover", first, |shell| {
            shell.env("UPHEAP_RUN", run_id);
        })
    }

    /// A run id of this test process's own, so that two test processes at once don't end each other's leftovers.
    fn run_id(name: &str) -> String {
        format!("leftovers-test-{}-{name}", std::process::id())
    }

    #[gtest]
    fn a_process_of_the_run_is_ended_and_one_of_another_run_is_not() -> googletest::Result<()> {
        // Arrange
        let ours = start_leftover("", &run_id("a"));
        let other = start_leftover("", &run_id("ab"));

        // Act
        let ended = end_run(&run_id("a"));

        // Assert
        verify_that!(is_gone_soon(ours.0), eq(true))?;
        verify_that!(
            ended.iter().map(|process| process.pid).collect::<Vec<_>>(),
            elements_are![eq(&ours.0)]
        )?;
        verify_that!(ended[0].killed, eq(false))?;
        verify_that!(is_alive(other.0), eq(true))
    }

    #[gtest]
    fn a_process_that_ignores_term_is_killed_after_the_grace() -> googletest::Result<()> {
        // Arrange
        let stubborn = start_leftover("trap \'\' TERM;", &run_id("stubborn"));

        // Act
        let ended = end_run(&run_id("stubborn"));

        // Assert
        verify_that!(is_gone_soon(stubborn.0), eq(true))?;
        verify_that!(
            ended.iter().any(|process| process.pid == stubborn.0 && process.killed),
            eq(true)
        )
    }
}
