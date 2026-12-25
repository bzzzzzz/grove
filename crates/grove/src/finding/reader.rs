//! Reading the files of a graph for what they say, and having a model say what that means.

use super::meaning::Vectors;
use super::passages;
use super::store::Store;
use crate::config::Config;
use crate::plan::name_of;
use crate::serve::say;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use typed_graph_ask::Embedder;
use typed_graph_contents::Kind;
use typed_graph_core::Words;

/// How many files are read at a time.
const AT_ONCE: usize = 4;
/// How long the reading of one file may take. The longest books take half a second.
const LONGEST: Duration = Duration::from_secs(60);
/// How many passages the model is given at a time: a tenth of a second's work, which a search waits for. More at a time
/// aren't read any faster.
const PASSAGES: usize = 8;
/// How long the model may take over them, when it has to be loaded first.
const PATIENCE: Duration = Duration::from_secs(300);
/// When what couldn't be done is tried again, and a change of the configuration is followed.
const AGAIN: Duration = Duration::from_secs(60);

/// What there is to read in a graph.
#[derive(Default)]
pub struct Work {
    pub files: Vec<Unread>,
    pub units: Vec<Unit>,
}

pub struct Unread {
    pub key: String,
    pub file: PathBuf,
}

/// A text whose vectors are wanted.
pub struct Unit {
    key: String,
    heading: String,
    body: Body,
    /// How many of its passages.
    most: usize,
}

pub enum Body {
    Here(String),
    /// What was read out of a file, by its key.
    Read(String),
}

impl Unit {
    pub fn new(key: &str, heading: &str, body: Body, most: usize) -> Unit {
        Unit {
            key: key.to_owned(),
            heading: heading.to_owned(),
            body,
            most,
        }
    }
}

/// What is known of the graph so far.
#[derive(Default)]
pub struct Known {
    state: Mutex<State>,
    /// Told when a file was read.
    read: Condvar,
}

/// The words of each file's text, by its key; `None` for one that has none.
type Texts = HashMap<String, Option<Arc<Words>>>;

#[derive(Default)]
struct State {
    texts: Arc<Texts>,
    /// Another for each change to the texts.
    texts_state: u64,
    model: String,
    vectors: HashMap<String, Arc<Vectors>>,
}

impl Known {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn texts(&self) -> (u64, Arc<Texts>) {
        let state = self.lock();
        (state.texts_state, Arc::clone(&state.texts))
    }

    /// Waits until all of these are read, but no longer than that, and returns how many aren't.
    pub fn wait_for(&self, keys: &[&String], patience: Duration) -> usize {
        let end = Instant::now() + patience;
        let mut state = self.lock();
        loop {
            let left = keys.iter().filter(|key| !state.texts.contains_key(**key)).count();
            let wait = end.saturating_duration_since(Instant::now());
            if left == 0 || wait.is_zero() {
                return left;
            }
            state = self
                .read
                .wait_timeout(state, wait)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// The vectors of that key, when they are of that model.
    pub fn vectors(&self, model: &str, key: &str) -> Option<Arc<Vectors>> {
        let state = self.lock();
        (state.model == model)
            .then(|| state.vectors.get(key).cloned())
            .flatten()
    }

    fn change_texts(&self, change: impl FnOnce(&mut Texts)) {
        let mut state = self.lock();
        change(Arc::make_mut(&mut state.texts));
        state.texts_state += 1;
        drop(state);
        self.read.notify_all();
    }
}

/// Starts a thread that does the work it is sent, the last that came, until nobody can send any.
pub fn start(home: &Path, root: &Path, store: Store, known: Arc<Known>) -> Sender<Work> {
    let (sender, receiver) = mpsc::channel();
    let reader = Reader {
        home: home.to_path_buf(),
        label: name_of(root),
        store,
        known,
        said: String::new(),
    };
    thread::spawn(move || reader.run(&receiver));
    sender
}

struct Reader {
    home: PathBuf,
    /// What the log calls the graph.
    label: String,
    store: Store,
    known: Arc<Known>,
    /// What went wrong last, which is said once.
    said: String,
}

/// Why work was left before it was done.
enum Left {
    For(Work),
    /// Nobody wants it any more.
    ForGood,
}

impl Reader {
    fn run(mut self, told: &Receiver<Work>) {
        let Ok(mut work) = told.recv() else {
            return;
        };
        loop {
            work = match self.work(&work, told) {
                Err(Left::For(next)) => next,
                Err(Left::ForGood) => return,
                Ok(()) => match told.recv_timeout(AGAIN) {
                    Ok(next) => next,
                    Err(RecvTimeoutError::Timeout) => work,
                    Err(RecvTimeoutError::Disconnected) => return,
                },
            };
        }
    }

    fn work(&mut self, work: &Work, told: &Receiver<Work>) -> Result<(), Left> {
        read_all(&self.store, &self.known, &work.files);
        let keys: HashSet<&str> = work.files.iter().map(|file| file.key.as_str()).collect();
        let is_wanted = |key: &String| keys.contains(key.as_str());
        if !self.known.texts().1.keys().all(is_wanted) {
            self.known.change_texts(|texts| texts.retain(|key, _| is_wanted(key)));
        }
        let Ok(config) = Config::read(&self.home) else {
            return Ok(());
        };
        let model = config.search_model().unwrap_or_default();
        self.store
            .keep_only_texts(&keys, Some(model).filter(|model| !model.is_empty()));
        {
            let mut state = self.known.lock();
            if state.model != model {
                model.clone_into(&mut state.model);
                state.vectors = HashMap::new();
            }
        }
        if model.is_empty() {
            return Ok(());
        }
        let done = self.embed_all(model, &work.units, told)?;
        if let Err(why) = done {
            if why != self.said {
                say(
                    &self.label,
                    &format!("can't be read for its meaning, which is tried again: {why}"),
                );
            }
            self.said = why;
            return Ok(());
        }
        self.said.clear();
        let keys: HashSet<&str> = work.units.iter().map(|unit| unit.key.as_str()).collect();
        self.known.lock().vectors.retain(|key, _| keys.contains(key.as_str()));
        self.store.keep_only_vectors(model, &keys);
        Ok(())
    }

    /// Finds the vectors of all the texts: first those that are kept, then the short texts, and the books last.
    fn embed_all(&self, model: &str, units: &[Unit], told: &Receiver<Work>) -> Result<Result<(), String>, Left> {
        let mut new: Vec<(usize, &Unit)> = Vec::new();
        for unit in units {
            if self.known.vectors(model, &unit.key).is_some() {
                continue;
            }
            match self.store.vectors(model, &unit.key) {
                Some(vectors) => self.learn(unit, vectors),
                None => new.push((self.length(unit), unit)),
            }
        }
        if new.is_empty() {
            return Ok(Ok(()));
        }
        let embedder = match Embedder::find(model, PATIENCE) {
            Ok(embedder) => embedder,
            Err(why) => return Ok(Err(why.to_string())),
        };
        new.sort_by_key(|(length, _)| *length);
        for (_, unit) in new {
            let text = match &unit.body {
                Body::Here(text) => text.clone(),
                Body::Read(key) => self.store.text(key).unwrap_or_default(),
            };
            // A name says something however short it is.
            let passages = if unit.heading.is_empty() {
                vec![text]
            } else {
                passages::split(&text, unit.most)
            };
            let mut vectors = Vec::new();
            for some in passages.chunks(PASSAGES) {
                match told.try_recv() {
                    Ok(next) => return Err(Left::For(next)),
                    Err(TryRecvError::Disconnected) => return Err(Left::ForGood),
                    Err(TryRecvError::Empty) => {}
                }
                match embedder.embed_passages(&unit.heading, some) {
                    Ok(some) => vectors.extend(some),
                    Err(why) => return Ok(Err(why.to_string())),
                }
            }
            let vectors = Vectors::new(vectors);
            self.store.keep_vectors(model, &unit.key, &vectors);
            self.learn(unit, vectors);
        }
        Ok(Ok(()))
    }

    fn learn(&self, unit: &Unit, vectors: Vectors) {
        self.known.lock().vectors.insert(unit.key.clone(), Arc::new(vectors));
    }

    fn length(&self, unit: &Unit) -> usize {
        match &unit.body {
            Body::Here(text) => text.len(),
            Body::Read(key) => self.store.text(key).map_or(0, |text| text.len()),
        }
    }
}

/// Reads those of the files that aren't known yet, a few at a time.
pub fn read_all(store: &Store, known: &Known, files: &[Unread]) {
    let texts = known.texts().1;
    let mut seen = HashSet::new();
    let files: Vec<&Unread> = files
        .iter()
        .filter(|file| !texts.contains_key(&file.key) && seen.insert(&file.key))
        .collect();
    drop(texts);
    let next = AtomicUsize::new(0);
    thread::scope(|scope| {
        for _ in 0..AT_ONCE.min(files.len()) {
            scope.spawn(|| {
                while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let text = store.text(&file.key).or_else(|| {
                        let text = ask_for_text(&file.file)?;
                        store.keep_text(&file.key, &text);
                        Some(text)
                    });
                    let words = text
                        .filter(|text| !text.is_empty())
                        .map(|text| Arc::new(Words::of([text])));
                    known.change_texts(|texts| {
                        texts.insert(file.key.clone(), words);
                    });
                }
            });
        }
    });
}

/// The text of the file, empty when it has none, read by a `grove` of its own: a broken file may crash a reader, or keep
/// it busy for good. `None` when none could be started.
fn ask_for_text(file: &Path) -> Option<String> {
    let mut child = Command::new(std::env::current_exe().ok()?)
        .arg("read-text")
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut text = Vec::new();
        let _ = out.read_to_end(&mut text);
        let _ = sender.send(text);
    });
    let text = receiver.recv_timeout(LONGEST);
    if text.is_err() {
        let _ = child.kill();
    }
    let is_done = child.wait().is_ok_and(|status| status.success());
    let text = text.ok().filter(|_| is_done).unwrap_or_default();
    Some(String::from_utf8(text).unwrap_or_default())
}

/// The text of the file, for the `grove` that asks for it.
pub fn read_text(file: &Path) -> String {
    let extension = file.extension().unwrap_or_default().to_string_lossy();
    Kind::of(&extension)
        .and_then(|kind| typed_graph_contents::read(file, kind))
        .unwrap_or_default()
}
