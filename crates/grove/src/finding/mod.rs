//! `grove search`: by the words of the records and of what their files hold, documents among them, and by meaning.
//!
//! What was read out of a file, and what a model made of it, is kept in the service's folder ([`store`]), by the hash of
//! the file, so it is worked out once, and again only when the file is another. The service does that in the background
//! ([`reader`]) as files change. A `grove` that has no service to ask reads what isn't kept yet itself, but for the
//! vectors, which take a model minutes.

mod meaning;
mod passages;
mod reader;
mod store;

pub use meaning::Meant;
pub use reader::read_text;
pub use store::sweep;

use crate::Failure;
use crate::cli::By;
use meaning::Vectors;
use reader::{Body, Known, Unit, Unread, Work};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;
use store::Store;
use typed_graph_contents::Kind;
use typed_graph_core::{Graph, Hit, SearchOptions, WordIndex, Words};
use typed_graph_files::Loaded;

/// How long a search waits for the files that are being read: long enough for one that was just added.
const PATIENCE: Duration = Duration::from_secs(4);
/// The most records that are found by meaning: alone, and beside those found by their words.
const MOST_ALONE: usize = 20;
const MOST_BESIDE: usize = 10;

/// What finds the records of one graph.
pub struct Finder {
    store: Store,
    known: Arc<Known>,
    /// `None` when nothing works in the background.
    reader: Option<Sender<Work>>,
    /// The words of the texts the graph holds itself, by their hash.
    own: HashMap<String, Arc<Words>>,
    /// What stands for each record, as of this reading of the graph.
    records: Vec<Keys>,
    reading: Option<u64>,
    /// With the state of the texts it was made from.
    index: Option<(u64, WordIndex)>,
}

/// Under what the parts of a record are known.
struct Keys {
    text: Held,
    /// Of its vectors: those of its name and fields, and those of its text.
    vectors: [Option<String>; 2],
}

/// Where the words of a record's text are.
enum Held {
    Nowhere,
    /// Among the graph's own, by this hash.
    Own(String),
    /// Read out of its file, by this key.
    Read(String),
}

/// What a search found.
pub struct Found {
    /// The records, best first, and whether one was found by its meaning alone.
    pub records: Vec<(usize, bool)>,
    /// What the answer lacks, for the person to know.
    pub lacks: Option<String>,
}

impl Finder {
    /// One that reads on in the background, for as long as it is there.
    pub fn at_work(home: &Path, root: &Path) -> Finder {
        let mut finder = Finder::new(home, root);
        finder.reader = Some(reader::start(
            home,
            root,
            finder.store.clone(),
            Arc::clone(&finder.known),
        ));
        finder
    }

    /// One for a single search.
    pub fn new(home: &Path, root: &Path) -> Finder {
        Finder {
            store: Store::of(home, root),
            known: Arc::default(),
            reader: None,
            own: HashMap::new(),
            records: Vec::new(),
            reading: None,
            index: None,
        }
    }

    /// Takes in the graph as it was read, so that what is new in it is read before somebody searches.
    pub fn follow(&mut self, loaded: &Loaded) {
        if self.reading == Some(loaded.reading) {
            return;
        }
        self.reading = Some(loaded.reading);
        self.index = None;
        let graph = &loaded.graph;
        let (mut work, mut own) = (Work::default(), HashMap::new());
        self.records = (0..graph.len())
            .map(|idx| {
                let head = graph.summary(idx);
                let head_key = key(&["head", &head]);
                work.units.push(Unit::new(&head_key, "", Body::Here(head), 1));
                let text = self.take_text(loaded, idx, &mut own, &mut work);
                let body = match &text {
                    Held::Nowhere => None,
                    Held::Own(hash) => Some((hash, Body::Here(graph.text(idx).unwrap_or_default().to_owned()))),
                    Held::Read(name) => Some((name, Body::Read(name.clone()))),
                };
                let body_key = body.map(|(name, body)| {
                    let heading = graph.heading(idx);
                    let body_key = key(&["body", &heading, name]);
                    let extension = graph.blob(idx).map_or("", |blob| &blob.extension);
                    let most = passages::most(extension);
                    work.units.push(Unit::new(&body_key, &heading, body, most));
                    body_key
                });
                Keys {
                    text,
                    vectors: [Some(head_key), body_key],
                }
            })
            .collect();
        self.own = own;
        match &self.reader {
            // It ends only with this.
            Some(reader) => drop(reader.send(work)),
            None => reader::read_all(&self.store, &self.known, &work.files),
        }
    }

    /// Finds out where the words of the record's text are, and has its file read when they are in there.
    fn take_text(&self, loaded: &Loaded, idx: usize, own: &mut HashMap<String, Arc<Words>>, work: &mut Work) -> Held {
        let Some(blob) = loaded.graph.blob(idx) else {
            return Held::Nowhere;
        };
        let kind = Kind::of(&blob.extension);
        match (loaded.graph.text(idx), kind, &loaded.blobs[idx]) {
            // Of a web page, only what it shows.
            (Some(text), kind, _) if kind != Some(Kind::Html) => {
                let words = self.own.get(&blob.hash).cloned();
                own.entry(blob.hash.clone())
                    .or_insert_with(|| words.unwrap_or_else(|| Arc::new(Words::of([text]))));
                Held::Own(blob.hash.clone())
            }
            (_, Some(kind), Some(file)) => {
                let hash = blob.hash.trim_start_matches("sha256:");
                let name = format!("{hash}-{}", kind.name());
                work.files.push(Unread {
                    key: name.clone(),
                    file: file.clone(),
                });
                Held::Read(name)
            }
            _ => Held::Nowhere,
        }
    }

    /// The records that match, best first. `meant` is what the text means, when that is asked for and a model said it.
    pub fn search(
        &mut self,
        loaded: &Loaded,
        text: &str,
        options: &SearchOptions,
        by: Option<By>,
        meant: Meant,
    ) -> Result<Found, Failure> {
        self.follow(loaded);
        let mut lacks = Vec::new();
        let (mut records, mut near) = (Vec::new(), Vec::new());
        if by != Some(By::Meaning) {
            let unread = self.wait();
            if unread > 0 {
                lacks.push(format!(
                    "{unread} files are still being read, and what is in them isn't searched yet"
                ));
            }
            let index = self.index(&loaded.graph);
            records = loaded.graph.search_in(index, text, options);
        }
        let meant = match (meant, by) {
            (Meant::Unasked, _) => None,
            (Meant::Said(meant), _) => Some(meant),
            // What was asked for can't be done; what is done by itself can be left.
            (Meant::Failed(why) | Meant::NoModel(why), Some(_)) => return Err(no_index(why)),
            (Meant::Failed(why), None) => {
                lacks.push(format!("searched by words only: {why}"));
                None
            }
            (Meant::NoModel(_), None) => None,
        };
        if let Some(meant) = meant {
            let vectors = self.vectors(&meant.model);
            let known = vectors.iter().filter(|each| !each.is_empty()).count();
            if known == 0 && by == Some(By::Meaning) {
                let why = "nothing was read for its meaning yet; the service does that, which grove serve on turns on";
                return Err(no_index(why.to_owned()));
            }
            let left = vectors.iter().zip(&self.records).filter(|(each, keys)| {
                let wanted = keys.vectors.iter().flatten().count();
                each.len() < wanted
            });
            let left = left.count();
            if left > 0 {
                lacks.push(format!("{left} records aren't read for their meaning yet"));
            }
            near = meant.rank(&vectors, &loaded.graph.searched(options));
            near.truncate(if by == Some(By::Meaning) {
                MOST_ALONE
            } else {
                MOST_BESIDE
            });
        }
        let lacks = (!lacks.is_empty()).then(|| lacks.join("; "));
        Ok(Found {
            records: merge(&records, &near),
            lacks,
        })
    }

    /// Waits until the files are read, but not for long, and says how many aren't.
    fn wait(&self) -> usize {
        let wanted: Vec<&String> = self
            .records
            .iter()
            .filter_map(|keys| match &keys.text {
                Held::Read(name) => Some(name),
                _ => None,
            })
            .collect();
        self.known.wait_for(&wanted, PATIENCE)
    }

    /// The index of the words that are known now.
    fn index(&mut self, graph: &Graph) -> &WordIndex {
        let (state, texts) = self.known.texts();
        if self.index.as_ref().is_none_or(|(made, _)| *made != state) {
            self.index = Some((
                state,
                graph.index_words(|idx| match &self.records[idx].text {
                    Held::Nowhere => None,
                    Held::Own(hash) => self.own.get(hash).cloned(),
                    Held::Read(name) => texts.get(name).cloned().flatten(),
                }),
            ));
        }
        match &self.index {
            Some((_, index)) => index,
            None => unreachable!("made just now"),
        }
    }

    /// Makes the index ahead of the first search.
    pub fn prepare(&mut self, loaded: &Loaded) {
        self.follow(loaded);
        self.index(&loaded.graph);
    }

    /// The vectors of each record that are known, by the model of that name.
    fn vectors(&self, model: &str) -> Vec<Vec<Arc<Vectors>>> {
        let find = |key: &String| {
            let known = self.known.vectors(model, key);
            // Nobody else reads them for a single search.
            known.or_else(|| match self.reader {
                Some(_) => None,
                None => self.store.vectors(model, key).map(Arc::new),
            })
        };
        let of = |keys: &Keys| keys.vectors.iter().flatten().filter_map(find).collect();
        self.records.iter().map(of).collect()
    }
}

/// One ranking of the records found by words and those near in meaning, and whether each is only the latter. Those that
/// are called what was searched for come first. In the rest the two take turns, and what is in both comes before: a long
/// book has the words of nearly any phrase somewhere, and says nothing of it.
fn merge(hits: &[Hit], near: &[usize]) -> Vec<(usize, bool)> {
    let (by_text, by_name): (Vec<&Hit>, Vec<&Hit>) = hits.iter().partition(|hit| hit.is_by_text);
    // The usual way to join two rankings, by the places in them; 60 is the usual number, too.
    let worth = |place: usize| 1.0 / (60.0 + place as f64);
    let places: HashMap<usize, usize> = near.iter().enumerate().map(|(place, idx)| (*idx, place)).collect();
    let mut rest: Vec<(f64, usize, bool)> = Vec::new();
    for (place, hit) in by_text.iter().enumerate() {
        let beside = places.get(&hit.record).map_or(0.0, |place| worth(*place));
        rest.push((worth(place) + beside, hit.record, false));
    }
    let held: HashSet<usize> = hits.iter().map(|hit| hit.record).collect();
    for (place, idx) in near.iter().enumerate().filter(|(_, idx)| !held.contains(idx)) {
        rest.push((worth(place), *idx, true));
    }
    // Stable, so of two of the same worth the one with the words is first.
    rest.sort_by(|(a, ..), (b, ..)| b.total_cmp(a));
    let rest = rest.into_iter().map(|(_, idx, is_only_near)| (idx, is_only_near));
    by_name.iter().map(|hit| (hit.record, false)).chain(rest).collect()
}

fn no_index(why: String) -> Failure {
    Failure::Denied {
        code: "no_meaning_index",
        message: why,
    }
}

/// A name for what these say, together.
fn key(parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part.len().to_le_bytes());
        hasher.update(part);
    }
    hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn names_come_first_then_what_is_in_both_and_then_the_two_take_turns() {
        let hit = |record, is_by_text| Hit { record, is_by_text };
        let hits = [hit(1, false), hit(2, true), hit(3, true), hit(4, true)];

        let merged = merge(&hits, &[7, 4, 8, 1]);

        let expected = [(1, false), (4, false), (2, false), (7, true), (3, false), (8, true)];
        expect_eq!(merged, expected);
        expect_eq!(merge(&hits[1..], &[]), [(2, false), (3, false), (4, false)]);
    }
}
