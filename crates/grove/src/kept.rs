//! The graphs the service keeps, and how another `grove` asks it.
//!
//! Reading a graph takes most of a second when it holds many large files, as each is hashed. The service reads it once,
//! keeps it, and answers the commands that read in its stead; those that write take the hashes from it. A `grove` asks
//! over a socket in the service's folder, which only the person's own programs can open, one question to a connection:
//! a line of JSON each way. Whatever goes wrong with that, it reads the folder itself, so the service only ever saves
//! time.
//!
//! Who may use a graph, and an `apply` that was interrupted, are the asking `grove`'s to see to, before it asks.

use crate::cli::Command;
use crate::finding::{Finder, Meant};
use crate::reading;
use crate::state::folder;
use crate::watch::watch;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use typed_graph_files::{Hashes, KeptGraph, SETTLES_WITHIN};

/// How long a graph is kept that nobody asks for and the configuration didn't name when the service started.
const IDLE: Duration = Duration::from_secs(3600);

/// How long the service may take to answer: longer than the first reading of a large graph.
const PATIENCE: Duration = Duration::from_secs(30);

fn socket(home: &Path) -> PathBuf {
    folder(home).join("ask.sock")
}

/// The file a `grove` runs from. The service answers only its own, as another version may read a graph otherwise.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Build {
    device: u64,
    inode: u64,
    size: u64,
    modified: (i64, i64),
}

impl Build {
    fn own() -> Option<Build> {
        let found = fs::metadata(std::env::current_exe().ok()?).ok()?;
        Some(Build {
            device: found.dev(),
            inode: found.ino(),
            size: found.size(),
            modified: (found.mtime(), found.mtime_nsec()),
        })
    }
}

#[derive(Serialize, Deserialize)]
struct Question {
    build: Build,
    /// The graph's root, its real path.
    root: PathBuf,
    ask: Ask,
}

#[derive(Serialize, Deserialize)]
enum Ask {
    /// What the command prints. `now` is the asking `grove`'s, in its own time zone.
    Read { command: Command, now: String },
    /// The hashes that are known.
    Hashes,
}

#[derive(Serialize, Deserialize)]
enum Answer {
    Printed(Printed),
    Hashes(Hashes),
    /// The one who asks has to read the graph itself.
    Unable,
}

/// What a command printed, and its exit code.
#[derive(Serialize, Deserialize)]
pub struct Printed {
    pub code: u8,
    pub out: String,
    pub err: String,
}

/// What the command prints, by the service. `None` when it can't be asked.
pub fn read(home: &Path, root: &Path, command: &Command, now: &jiff::ZonedDateTime) -> Option<Printed> {
    let stream = connect(home)?;
    let ask = Ask::Read {
        command: command.clone(),
        now: now.to_string(),
    };
    match question(stream, root, ask)? {
        Answer::Printed(printed) => Some(printed),
        _ => None,
    }
}

/// The hashes the service knows of the graph's blobs, none when it can't be asked.
pub fn hashes(home: &Path, root: &Path) -> Hashes {
    let answer = connect(home).and_then(|stream| question(stream, root, Ask::Hashes));
    match answer {
        Some(Answer::Hashes(hashes)) => hashes,
        _ => Hashes::default(),
    }
}

fn connect(home: &Path) -> Option<UnixStream> {
    let stream = UnixStream::connect(socket(home)).ok()?;
    stream.set_read_timeout(Some(PATIENCE)).ok()?;
    stream.set_write_timeout(Some(PATIENCE)).ok()?;
    Some(stream)
}

fn question(stream: UnixStream, root: &Path, ask: Ask) -> Option<Answer> {
    let question = Question {
        build: Build::own()?,
        root: root.canonicalize().ok()?,
        ask,
    };
    send(&stream, &question).ok()?;
    receive(&stream)
}

fn send(stream: &UnixStream, what: &impl Serialize) -> io::Result<()> {
    let mut writer = BufWriter::new(stream);
    serde_json::to_writer(&mut writer, what)?;
    writer.write_all(b"\n")?;
    writer.flush()
}

fn receive<T: serde::de::DeserializeOwned>(stream: &UnixStream) -> Option<T> {
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).ok()?;
    serde_json::from_str(&line).ok()
}

/// What a graph's thread is told.
enum Told {
    Asked(Ask, Meant, Sender<Answer>),
    Changed,
    /// To read it now, and to keep it for good.
    Keep,
}

/// The graphs that are kept, each by a thread of its own.
struct Graphs {
    home: PathBuf,
    threads: Mutex<HashMap<PathBuf, Sender<Told>>>,
}

impl Graphs {
    fn tell(&self, root: &Path, told: Told) {
        let mut all = self.threads.lock().unwrap_or_else(PoisonError::into_inner);
        let told = match all.get(root) {
            None => told,
            Some(sender) => match sender.send(told) {
                Ok(()) => return,
                // It ended, idle.
                Err(mpsc::SendError(told)) => told,
            },
        };
        let (sender, receiver) = mpsc::channel();
        // The receiver is here, so it is sent.
        let _ = sender.send(told);
        let (home, own, changed) = (self.home.clone(), root.to_path_buf(), sender.clone());
        thread::spawn(move || keep(&home, &own, &receiver, changed));
        all.insert(root.to_path_buf(), sender);
    }
}

/// Answers for one graph until nobody asks any more.
fn keep(home: &Path, root: &Path, told: &Receiver<Told>, changed: Sender<Told>) {
    let mut graph = KeptGraph::new(root);
    let mut finder = Finder::at_work(home, root);
    let read = |graph: &mut KeptGraph, finder: &mut Finder| {
        if let Ok(loaded) = graph.read() {
            finder.prepare(loaded);
        }
    };
    // Only so that the graph is read again before somebody asks: each answer looks at the files anyway.
    let _watcher = watch(root, move || {
        let _ = changed.send(Told::Changed);
    });
    let (mut is_for_good, mut is_changed, mut asked) = (false, false, Instant::now());
    loop {
        // Once the files are settled, so that this reading lasts.
        let wait = if is_changed {
            SETTLES_WITHIN + Duration::from_millis(100)
        } else {
            IDLE
        };
        match told.recv_timeout(wait) {
            Ok(Told::Asked(ask, meant, sender)) => {
                asked = Instant::now();
                // Whoever asked may have gone.
                let _ = sender.send(answer(&mut graph, &mut finder, ask, meant));
            }
            Ok(Told::Changed) => is_changed = true,
            Ok(Told::Keep) => {
                is_for_good = true;
                read(&mut graph, &mut finder);
            }
            Err(RecvTimeoutError::Timeout) if is_changed => {
                is_changed = false;
                read(&mut graph, &mut finder);
            }
            Err(RecvTimeoutError::Timeout) if is_for_good || asked.elapsed() < IDLE => {}
            Err(_) => return,
        }
    }
}

fn answer(graph: &mut KeptGraph, finder: &mut Finder, ask: Ask, meant: Meant) -> Answer {
    match ask {
        Ask::Hashes => {
            // So that they are known. What is wrong with it is told by the one who asks.
            let _ = graph.read();
            Answer::Hashes(graph.hashes().clone())
        }
        Ask::Read { command, now } => {
            let Ok(now) = now.parse() else {
                return Answer::Unable;
            };
            if !reading::is_reading(&command) {
                return Answer::Unable;
            }
            // What is wrong with it is found, and told, by the one who asks.
            let Ok(loaded) = graph.read() else {
                return Answer::Unable;
            };
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let code = match reading::answer(loaded, finder, command, meant, now, &mut out, &mut err) {
                Ok(()) => 0,
                Err(failure) => crate::report(failure, &mut err),
            };
            match (String::from_utf8(out), String::from_utf8(err)) {
                (Ok(out), Ok(err)) => Answer::Printed(Printed { code, out, err }),
                _ => Answer::Unable,
            }
        }
    }
}

/// Answers those who ask, from threads of its own, and reads the graphs at `roots` before anybody does. The caller holds
/// the service's lock, so a socket that is there is one that was left.
pub fn serve(home: &Path, roots: impl Iterator<Item = PathBuf>) -> io::Result<()> {
    let path = socket(home);
    match fs::remove_file(&path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let build = Build::own().ok_or_else(|| io::Error::other("the running grove can't be found"))?;
    let listener = UnixListener::bind(&path)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    let graphs = Arc::new(Graphs {
        home: home.to_path_buf(),
        threads: Mutex::default(),
    });
    for root in roots.filter_map(|root| root.canonicalize().ok()) {
        graphs.tell(&root, Told::Keep);
    }
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else {
                // Such as too many files open: not to spin until some are closed.
                thread::sleep(Duration::from_millis(100));
                continue;
            };
            let (graphs, build) = (Arc::clone(&graphs), build.clone());
            thread::spawn(move || {
                let _ = stream.set_read_timeout(Some(PATIENCE));
                let _ = stream.set_write_timeout(Some(PATIENCE));
                let Some(question) = receive::<Question>(&stream) else {
                    return;
                };
                let answer = if question.build == build {
                    // Here, so that a model that takes its time holds up nobody else.
                    let meant = match &question.ask {
                        Ask::Read { command, .. } => reading::ask_meaning(&graphs.home, command),
                        Ask::Hashes => Meant::Unasked,
                    };
                    let (sender, receiver) = mpsc::channel();
                    graphs.tell(&question.root, Told::Asked(question.ask, meant, sender));
                    receiver.recv().unwrap_or(Answer::Unable)
                } else {
                    Answer::Unable
                };
                // Whoever asked may have gone.
                let _ = send(&stream, &answer);
            });
        }
    });
    Ok(())
}

/// Takes the socket away, as the service ends.
pub fn close(home: &Path) {
    let _ = fs::remove_file(socket(home));
}
