//! The service: watches the person's graphs, runs their extensions when one changes, and keeps the extensions that
//! serve running.
//!
//! An extension is told that something changed, not what: it looks for what there is to do, does it and ends. So nothing
//! depends on having seen each change, and what came while the service was off is found by the first run. The service
//! itself writes nothing to a graph.
//!
//! It watches the configuration too, and starts and stops only what a change to it is about.

use crate::Failure;
use crate::config::{self, Config};
use crate::extension::Description;
use crate::notices::{self, Notice};
use crate::plan::{Kept, Plan, Watched, name_of};
use crate::state::{Board, Running};
use notify::{RecursiveMode, Watcher};
use rustix::process::{Pid, Signal, kill_process};
use signal_hook::consts::{SIGINT, SIGTERM};
use signal_hook::iterator::Signals;
use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use typed_graph_core::SERVICE;
use typed_graph_files::Ignored;

/// How long a change waits for others to come with it, as one copy is many of them.
const GATHER: Duration = Duration::from_secs(1);

/// How long an extension that is kept running waits to be started again after it ended, and how long a run must last for
/// the next wait to be this short again. Also how long the service waits to look again at what it couldn't run.
const KEPT_WAIT: Duration = Duration::from_secs(60);

/// The longest of both waits, after they were in vain each time.
const KEPT_WAIT_MOST: Duration = Duration::from_secs(3600);

/// After how many failures in a row the person is told.
const TELL_AFTER: u32 = 3;

/// How long an extension that is asked to end may take, before it is made to.
const ENDS_WITHIN: Duration = Duration::from_secs(10);

/// The same when the service itself ends, for which launchd and `grove serve stop` wait only so long.
const ENDS_WITH_SERVICE_WITHIN: Duration = Duration::from_secs(3);

/// What the service's lines about itself are labelled with.
const ITSELF: &str = "service";

/// Says what can't be served. An error when there is nothing to serve.
pub fn check(home: &Path) -> Result<(), Failure> {
    let plan = Plan::make(&Config::read(home)?, &BTreeMap::new());
    for (label, line) in &plan.notes {
        say(label, line);
    }
    plan.check(home)
}

/// Serves the graphs and the extensions until the process is stopped. Returns only when there is nothing to serve.
pub fn serve(home: &Path) -> Result<(), Failure> {
    let first = Plan::make(&Config::read(home)?, &BTreeMap::new());
    if let Err(failure) = first.check(home) {
        for (label, line) in &first.notes {
            say(label, line);
        }
        return Err(failure);
    }
    let bin = std::env::current_exe().map_err(Failure::OwnPath)?;
    let board = Board::take(home, || {
        say(ITSELF, "another grove serve runs; waiting for it to end");
    })
    .map_err(|source| Failure::Io {
        path: home.join(".local/state/typed-graph"),
        source,
    })?;
    let service = Arc::new(Service {
        home: home.to_path_buf(),
        bin,
        board,
        children: Mutex::default(),
    });
    let mut signals = Signals::new([SIGTERM, SIGINT]).map_err(|source| Failure::Io {
        path: PathBuf::from("the signals"),
        source,
    })?;
    let ending = Arc::clone(&service);
    thread::spawn(move || {
        if signals.forever().next().is_some() {
            ending.end();
            std::process::exit(0);
        }
    });
    follow_configuration(home, &service)
}

/// Runs what the configuration says, and again whenever it says something else.
fn follow_configuration(home: &Path, service: &Arc<Service>) -> Result<(), Failure> {
    let (sender, changes) = mpsc::channel();
    // Kept, so that waiting for a change doesn't end when nothing can be watched.
    let _watcher = watch_configuration(home, sender.clone())
        .inspect_err(|why| say(ITSELF, &format!("the configuration isn't watched for changes: {why}")));
    let mut workers = Workers::default();
    // After the watching began, so no change is missed.
    let mut text = None;
    let mut wait = KEPT_WAIT;
    loop {
        match config::read_file(home) {
            Ok(Some(now)) => {
                if text.as_ref() != Some(&now) {
                    wait = KEPT_WAIT;
                }
                match Config::parse(&now, home) {
                    Ok(config) => workers.follow(Plan::make(&config, &workers.running), service),
                    Err(why) if text.as_ref() != Some(&now) => say_unused(&why),
                    Err(_) => {}
                }
                text = Some(now);
            }
            // It was there when the service started.
            Ok(None) => {
                text = None;
                say_unused(&format!("{} is gone", config::path(home).display()));
            }
            Err(why) => {
                text = None;
                say_unused(&why);
            }
        }
        loop {
            let is_changed = if workers.is_waiting {
                match changes.recv_timeout(wait) {
                    Ok(()) => true,
                    Err(RecvTimeoutError::Timeout) => {
                        wait = (wait * 2).min(KEPT_WAIT_MOST);
                        false
                    }
                    Err(RecvTimeoutError::Disconnected) => return Ok(()),
                }
            } else if changes.recv().is_ok() {
                true
            } else {
                return Ok(());
            };
            if !is_changed {
                break;
            }
            thread::sleep(GATHER);
            while changes.try_recv().is_ok() {}
            // Something else in the folder may have changed.
            if config::read_file(home).ok().flatten() != text {
                break;
            }
        }
    }
}

fn say_unused(why: &impl std::fmt::Display) {
    say(
        ITSELF,
        &format!("the configuration can't be used, and what it said before holds: {why}"),
    );
}

/// Watches the folder the configuration is in, as an editor may replace the file; and the one it is linked to.
fn watch_configuration(home: &Path, sender: Sender<()>) -> notify::Result<notify::RecommendedWatcher> {
    let path = config::path(home);
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if !event.is_ok_and(|event| event.kind.is_access()) {
            // Nobody is left to tell when the process is ending.
            let _ = sender.send(());
        }
    })?;
    let real = path.canonicalize().unwrap_or_else(|_| path.clone());
    let mut folders: Vec<_> = [path.parent(), real.parent()].into_iter().flatten().collect();
    folders.dedup();
    for folder in folders {
        watcher.watch(folder, RecursiveMode::NonRecursive)?;
    }
    Ok(watcher)
}

/// What all the threads share.
struct Service {
    home: PathBuf,
    bin: PathBuf,
    board: Board,
    children: Mutex<Children>,
}

/// The extensions that run now, each under a number of its own.
#[derive(Default)]
struct Children {
    running: BTreeMap<u64, Child>,
    last: u64,
    /// Whether the service is ending, and starts no more.
    is_ending: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Asks the child to end. It hasn't been waited for while the caller holds the children, so the number is still its own.
fn ask_to_end(child: &Child) {
    let _ = kill_process(Pid::from_child(child), Signal::TERM);
}

impl Service {
    /// Ends all that runs, and lets nothing start any more.
    fn end(&self) {
        self.board.close();
        let mut children = lock(&self.children);
        children.is_ending = true;
        for child in children.running.values() {
            ask_to_end(child);
        }
        drop(children);
        let start = Instant::now();
        let has_ended = |child: &mut Child| child.try_wait().is_ok_and(|status| status.is_some());
        loop {
            let mut children = lock(&self.children);
            if children.running.values_mut().all(has_ended) {
                return;
            }
            if start.elapsed() >= ENDS_WITH_SERVICE_WITHIN {
                for child in children.running.values_mut() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                return;
            }
            drop(children);
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Runs `grove` with these arguments to its end and prints what it says as it comes, with the label. `on_start` is
    /// told the child's number, or stops it from starting by returning false. `None` when it didn't start for that, or
    /// the service is ending.
    fn run(
        &self,
        label: &str,
        arguments: impl FnOnce(&mut Command),
        on_start: impl FnOnce(u64) -> bool,
    ) -> Option<Result<ExitStatus, String>> {
        let (said, says) = match io::pipe() {
            Ok(pipe) => pipe,
            Err(e) => return Some(Err(e.to_string())),
        };
        let number = {
            let mut children = lock(&self.children);
            let number = children.last + 1;
            // Also when it doesn't start, so a number is never of two.
            children.last = number;
            if children.is_ending || !on_start(number) {
                return None;
            }
            let mut command = Command::new(&self.bin);
            arguments(&mut command);
            let spawned = says.try_clone().and_then(|errors| {
                command.stdin(Stdio::null()).stdout(says).stderr(errors);
                command.spawn()
            });
            // The command holds the writing ends, and is dropped with this block for the reading to end with the child.
            match spawned {
                Ok(child) => children.running.insert(number, child),
                Err(e) => return Some(Err(e.to_string())),
            };
            number
        };
        for line in BufReader::new(said).split(b'\n').map_while(Result::ok) {
            say(label, &String::from_utf8_lossy(&line));
        }
        // Not waited for with the children held, as it may go on with its output closed.
        loop {
            let mut children = lock(&self.children);
            let ended = match children.running.get_mut(&number).map(Child::try_wait) {
                Some(Ok(None)) => None,
                Some(Ok(Some(status))) => Some(Ok(status)),
                Some(Err(e)) => Some(Err(e.to_string())),
                None => Some(Err("it is gone".to_owned())),
            };
            if ended.is_some() {
                children.running.remove(&number);
                // How one ended that the service stops with itself is no news.
                return ended.filter(|_| !children.is_ending);
            }
            drop(children);
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// Has the child of this number end, if it still runs: asks, and after a while makes it.
    fn stop(self: &Arc<Self>, number: u64) {
        let children = lock(&self.children);
        let Some(child) = children.running.get(&number) else {
            return;
        };
        ask_to_end(child);
        drop(children);
        let service = Arc::clone(self);
        thread::spawn(move || {
            thread::sleep(ENDS_WITHIN);
            if let Some(child) = lock(&service.children).running.get_mut(&number) {
                let _ = child.kill();
            }
        });
    }
}

/// A thread for each extension that is or was kept, and for each graph that is or was served.
#[derive(Default)]
struct Workers {
    kept: BTreeMap<String, Arc<Keeper>>,
    graphs: BTreeMap<PathBuf, Server>,
    /// What was said last of what isn't run, so it isn't said again.
    notes: Vec<(String, String)>,
    /// What each that is to run said of itself.
    running: BTreeMap<String, Description>,
    is_waiting: bool,
}

impl Workers {
    /// Starts and stops what is different in the plan.
    fn follow(&mut self, mut plan: Plan, service: &Arc<Service>) {
        for (label, line) in &plan.notes {
            if !self.notes.iter().any(|(at, said)| at == label && said == line) {
                say(label, line);
            }
        }
        self.notes = std::mem::take(&mut plan.notes);
        self.is_waiting = plan.is_waiting;
        self.running = std::mem::take(&mut plan.running);

        for (name, keeper) in &self.kept {
            if !plan.kept.contains_key(name) {
                keeper.want(None, service);
            }
        }
        for (name, kept) in plan.kept {
            let keeper = self.kept.entry(name).or_insert_with_key(|name| {
                let keeper = Arc::new(Keeper::new(name));
                let (own, service) = (Arc::clone(&keeper), Arc::clone(service));
                thread::spawn(move || own.keep_running(&service));
                keeper
            });
            keeper.want(Some(kept), service);
        }

        for (real, server) in &mut self.graphs {
            if !plan.graphs.contains_key(real) {
                server.stop(service);
            }
        }
        for (real, watched) in plan.graphs {
            if let Err(why) = self.graphs.entry(real).or_default().serve(watched.clone(), service) {
                say(&name_of(&watched.root), &format!("not served: {why}"));
                self.is_waiting = true;
            }
        }
    }
}

/// Keeps `grove <name> serve` running while it is wanted.
struct Keeper {
    name: String,
    wanted: Mutex<Wanted>,
    changed: Condvar,
}

#[derive(Default)]
struct Wanted {
    kept: Option<Kept>,
    /// Goes up with each change of what is wanted.
    version: u64,
    /// The number of the child that runs, or ran last.
    child: u64,
}

impl Keeper {
    fn new(name: &str) -> Keeper {
        Keeper {
            name: name.to_owned(),
            wanted: Mutex::default(),
            changed: Condvar::new(),
        }
    }

    /// Has it run as this says, or not at all. One that runs otherwise is stopped, and started again if it is wanted.
    fn want(&self, kept: Option<Kept>, service: &Arc<Service>) {
        let mut wanted = lock(&self.wanted);
        if wanted.kept == kept {
            return;
        }
        let line = match (&wanted.kept, &kept) {
            (None, Some(kept)) => format!("serving {}", kept.title),
            (Some(_), Some(_)) => "its settings changed; starting it again".to_owned(),
            (_, None) => "turned off".to_owned(),
        };
        say(&self.name, &line);
        if kept.is_none() {
            service.board.remove(&self.name, None);
        }
        wanted.kept = kept;
        wanted.version += 1;
        let child = wanted.child;
        self.changed.notify_all();
        // Before the children are held: a run that starts holds them, and asks what is wanted.
        drop(wanted);
        service.stop(child);
    }

    /// Runs it, and again after it ends: a minute later, and when it ended within a minute of starting, after twice the
    /// wait before, up to an hour. A change of what is wanted is followed at once.
    fn keep_running(&self, service: &Service) {
        let mut wait = KEPT_WAIT;
        let mut version = 0;
        // In a row: a run that lasted, or other settings, begin a new one.
        let mut failures = 0;
        loop {
            {
                let wanted = lock(&self.wanted);
                let wanted = self
                    .changed
                    .wait_while(wanted, |wanted| wanted.kept.is_none())
                    .unwrap_or_else(PoisonError::into_inner);
                if wanted.version != version {
                    version = wanted.version;
                    wait = KEPT_WAIT;
                    failures = 0;
                }
                self.tell(service, None, None);
            }
            let start = Instant::now();
            let ended = service.run(
                &self.name,
                |command| {
                    command.args([&self.name, "serve"]);
                },
                |number| {
                    let mut wanted = lock(&self.wanted);
                    wanted.child = number;
                    wanted.version == version
                },
            );
            let Some(ended) = ended else {
                // What is wanted changed, or the service is ending.
                thread::sleep(Duration::from_millis(50));
                continue;
            };
            let how = ended.map_or_else(|why| why, |status| format!("ended with {status}"));
            let wanted = lock(&self.wanted);
            if wanted.version != version {
                continue;
            }
            say(&self.name, &how);
            let lasted = start.elapsed();
            if lasted >= KEPT_WAIT {
                wait = KEPT_WAIT;
                failures = 0;
            }
            failures += 1;
            if failures == TELL_AFTER
                && let Some(kept) = &wanted.kept
            {
                tell_of_failures(&service.home, &self.name, &kept.title);
            }
            let minutes = wait.as_secs() / 60;
            let unit = if minutes == 1 { "minute" } else { "minutes" };
            say(&self.name, &format!("starting again in {minutes} {unit}"));
            self.tell(service, Some(how), Some(wait));
            let _ = self
                .changed
                .wait_timeout_while(wanted, wait, |wanted| wanted.version == version);
            if lasted < KEPT_WAIT {
                wait = (wait * 2).min(KEPT_WAIT_MOST);
            }
        }
    }

    fn tell(&self, service: &Service, failure: Option<String>, retry_in: Option<Duration>) {
        let retry_at = retry_in.map(|wait| {
            let at =
                jiff::ZonedDateTime::now().saturating_add(jiff::SignedDuration::try_from(wait).unwrap_or_default());
            at.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string()
        });
        service.board.set(Running {
            extension: self.name.clone(),
            graph: None,
            failure,
            retry_at,
        });
    }
}

/// Tells the person of an extension that failed again and again. Its output isn't told.
fn tell_of_failures(home: &Path, name: &str, title: &str) {
    let notice = Notice {
        title: format!("{title} isn't running"),
        body: Some(format!(
            "It failed {TELL_AFTER} times in a row. Settings say how it ended."
        )),
        key: Some(name.to_owned()),
        ..Notice::default()
    };
    if notices::leave(home, notices::SERVICE, notice).is_err() {
        say(ITSELF, &format!("no notice can be left of {name}"));
    }
}

/// Serves one graph while it is wanted: a thread that runs its extensions, and the watching that wakes it.
#[derive(Default)]
struct Server {
    watched: Arc<Mutex<Option<Watched>>>,
    /// Dropping it ends the watching.
    watcher: Option<notify::RecommendedWatcher>,
    /// Wakes the thread, once there is one.
    changes: Option<Sender<()>>,
}

impl Server {
    /// Runs the extensions now and at each change. A run that is going on ends first.
    fn serve(&mut self, watched: Watched, service: &Arc<Service>) -> Result<(), String> {
        if lock(&self.watched).as_ref() == Some(&watched) {
            return Ok(());
        }
        let is_new = self.changes.is_none();
        let (sender, changes) = match &self.changes {
            Some(sender) => (sender.clone(), None),
            None => {
                let (sender, changes) = mpsc::channel();
                (sender, Some(changes))
            }
        };
        if self.watcher.is_none() {
            self.watcher = Some(watch(&watched.root, sender.clone())?);
        }
        say(
            &name_of(&watched.root),
            &format!("serving {}: {}", watched.root.display(), watched.extensions.join(", ")),
        );
        self.put(Some(watched), service);
        self.changes = Some(sender.clone());
        if let Some(changes) = changes {
            let (watched, service) = (Arc::clone(&self.watched), Arc::clone(service));
            thread::spawn(move || run_at_each_change(&watched, &changes, &service));
        }
        if !is_new {
            // The thread lives as long as the process.
            let _ = sender.send(());
        }
        Ok(())
    }

    /// Runs nothing on the graph any more, once a run that is going on has ended.
    fn stop(&mut self, service: &Service) {
        self.watcher = None;
        if let Some(old) = self.put(None, service) {
            say(&name_of(&old.root), "not served any more");
        }
    }

    /// Sets what is wanted, and tells of it. Returns what was.
    fn put(&self, new: Option<Watched>, service: &Service) -> Option<Watched> {
        let mut watched = lock(&self.watched);
        for old in watched.iter() {
            for name in &old.extensions {
                service.board.remove(name, Some(&old.root));
            }
        }
        for new in new.iter() {
            for name in &new.extensions {
                tell_run(service, &new.root, name, None);
            }
        }
        std::mem::replace(&mut *watched, new)
    }
}

fn tell_run(service: &Service, root: &Path, name: &str, failure: Option<String>) {
    service.board.set(Running {
        extension: name.to_owned(),
        graph: Some(root.to_path_buf()),
        failure,
        retry_at: None,
    });
}

/// Watches a graph's folder: one message for each change.
fn watch(root: &Path, sender: Sender<()>) -> Result<notify::RecommendedWatcher, String> {
    // Changes are told by their real paths.
    let real = root.canonicalize().map_err(|e| e.to_string())?;
    let watched = real.clone();
    // When the settings can't be read, every change counts: a run too many does no harm.
    let mut ignored = Ignored::read(&real).unwrap_or_default();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        // An error may mean that changes were missed, of the settings too.
        let may_change_settings = event.as_ref().map_or(true, |event| touches_settings(event, &watched));
        if may_change_settings {
            ignored = Ignored::read(&watched).unwrap_or_default();
        }
        if event.is_ok_and(|event| !is_of_interest(&event, &watched, &ignored)) {
            return;
        }
        // Nobody is left to tell when the process is ending.
        let _ = sender.send(());
    })
    .map_err(|e| e.to_string())?;
    watcher
        .watch(&real, RecursiveMode::Recursive)
        .map_err(|e| e.to_string())?;
    Ok(watcher)
}

/// Whether an event is a change to the graph: not a file being read, nor one in what isn't part of it. The folders
/// `grove` and git work in aren't: a run writes there too, and would lead to the next.
fn is_of_interest(event: &notify::Event, root: &Path, ignored: &Ignored) -> bool {
    let is_outside = |path: &PathBuf| path.strip_prefix(root).is_ok_and(|below| ignored.is_outside(below));
    let is_aside = !event.paths.is_empty() && event.paths.iter().all(is_outside);
    !event.kind.is_access() && !is_aside
}

/// Whether an event may have changed the settings: it is in the service tree, or says only that something in the root
/// or nowhere in particular did.
fn touches_settings(event: &notify::Event, root: &Path) -> bool {
    let is_there = |path: &PathBuf| path.starts_with(root.join(SERVICE)) || path == root;
    !event.kind.is_access() && (event.paths.is_empty() || event.paths.iter().any(is_there))
}

/// Runs the graph's extensions, one after another, now and after each change. What changes during a run is seen after
/// it, as one change.
fn run_at_each_change(watched: &Mutex<Option<Watched>>, changes: &Receiver<()>, service: &Service) {
    let wants = |name: &String| {
        lock(watched)
            .as_ref()
            .filter(|watched| watched.extensions.contains(name))
            .map(|watched| watched.root.clone())
    };
    loop {
        let names = lock(watched)
            .as_ref()
            .map(|watched| watched.extensions.clone())
            .unwrap_or_default();
        for name in &names {
            // It may have been turned off during the run before.
            let Some(root) = wants(name) else { continue };
            let ended = service.run(
                &name_of(&root),
                |command| {
                    command.arg("--graph").arg(&root).args([name, "changed"]);
                },
                |_| true,
            );
            let failure = match ended {
                Some(Ok(status)) if status.success() => None,
                Some(Ok(status)) => Some(format!("ended with {status}")),
                Some(Err(why)) => Some(why),
                // The service is ending.
                None => return,
            };
            if let Some(why) = &failure {
                say(&name_of(&root), &format!("{name}: {why}"));
            }
            let still = lock(watched);
            if still.as_ref().is_some_and(|still| still.extensions.contains(name)) {
                tell_run(service, &root, name, failure);
            }
        }
        if changes.recv().is_err() {
            return;
        }
        thread::sleep(GATHER);
        while changes.try_recv().is_ok() {}
    }
}

/// Prints a line with the time and a label: a graph's name, or an extension's.
fn say(label: &str, line: &str) {
    let now = jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S");
    // The work goes on when nobody reads what is said.
    let _ = writeln!(io::stdout(), "{now}  {label}  {line}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn a_number_is_never_given_twice_also_when_nothing_started() {
        let home = tempfile::TempDir::new().expect("a temp dir");
        let run = |service: &Service, starts: bool| {
            let mut given = 0;
            let ended = service.run(
                "test",
                |_| {},
                |number| {
                    given = number;
                    starts
                },
            );
            (given, ended.is_some())
        };
        let service = Service {
            home: home.path().to_path_buf(),
            bin: PathBuf::from("/no/such/grove"),
            board: Board::take(home.path(), || {}).expect("the lock"),
            children: Mutex::default(),
        };

        expect_eq!(run(&service, false), (1, false));
        expect_eq!(run(&service, true), (2, true));
        expect_eq!(run(&service, true), (3, true));
    }

    #[gtest]
    fn failures_are_told_with_the_title_and_no_more() {
        let home = tempfile::TempDir::new().expect("a temp dir");

        tell_of_failures(home.path(), "telegram", "Telegram bot");

        let folder = home.path().join(".local/state/typed-graph/notices");
        let told: Vec<_> = std::fs::read_dir(folder)
            .expect("the folder")
            .map(|file| std::fs::read_to_string(file.expect("an entry").path()).expect("a file"))
            .collect();
        expect_that!(
            told,
            elements_are![eq(concat!(
                r#"{"extension":"service","title":"Telegram bot isn't running","#,
                r#""body":"It failed 3 times in a row. Settings say how it ended.","key":"telegram"}"#
            ))]
        );
    }
}
