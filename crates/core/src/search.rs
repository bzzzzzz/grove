//! Search by words: the records where every word of a text appears, whole or inside another word, best first.
//!
//! The words of the records are gathered once, in a [`WordIndex`], and each search only looks through those. They are
//! kept as lines of one string, which is read far faster than words one by one.

use crate::graph::Graph;
use crate::input::{BlobInfo, FieldValue, Number};
use crate::key::key_of;
use crate::query::Reach;
use crate::sounds::{is_cyrillic, rough};
use crate::values::REPLACED_BY;
use std::collections::HashSet;
use std::sync::Arc;

/// What `search` keeps and from where.
#[derive(Debug, Clone, Default)]
pub struct SearchOptions {
    /// Only the records below this one, as `from` does.
    pub scope: Option<usize>,
    /// Only records whose resolved type is one of these, compared by key. Any type, when empty.
    pub types: Vec<String>,
    /// Include the service tree.
    pub service: bool,
    /// Include records that something replaces.
    pub replaced: bool,
}

// How a part holds a word, and what a word scores for each, in that order. What a record is called says what it is about,
// so the start of a word there beats a whole one in a text, which a long book has nearly every short word of.
const INSIDE: usize = 0;
const START: usize = 1;
const WHOLE: usize = 2;
const NAME_OR_TITLE: [u32; 3] = [5, 9, 12];
const ALIAS: [u32; 3] = [4, 8, 11];
const FIELD: [u32; 3] = [2, 4, 7];
const TEXT: [u32; 3] = [1, 3, 6];

/// The words of a text: runs of letters, marks and numbers, folded as keys are.
pub(crate) fn words(text: &str) -> Vec<String> {
    key_of(text)
        .split('_')
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Each word of some texts once, to be searched.
#[derive(Debug, Default)]
pub struct Words {
    /// Those with a Cyrillic letter.
    cyrillic: Lines,
    /// All others.
    other: Lines,
}

/// Words, each on a line, with a line's end before the first and after the last.
#[derive(Debug, Default)]
struct Lines {
    written: String,
    /// The same words in their rough spelling.
    rough: String,
}

impl Words {
    pub fn of<S: AsRef<str>>(texts: impl IntoIterator<Item = S>) -> Words {
        let mut words = Words::default();
        for text in texts {
            let folded = key_of(text.as_ref());
            let each: HashSet<&str> = folded.split('_').filter(|word| !word.is_empty()).collect();
            for word in each {
                let lines = if is_cyrillic(word) {
                    &mut words.cyrillic
                } else {
                    &mut words.other
                };
                push_line(&mut lines.written, word);
                push_line(&mut lines.rough, &rough(word));
            }
        }
        words
    }

    /// How the word is held, or `None` when it isn't.
    fn closeness(&self, wanted: &Wanted) -> Option<usize> {
        let (same, across) = if wanted.is_cyrillic {
            (&self.cyrillic, &self.other)
        } else {
            (&self.other, &self.cyrillic)
        };
        let written = closeness(&wanted.word, &same.written);
        // Some words come down to a letter or nothing, such as a lone soft sign, and that is in nearly every word.
        let is_worn =
            wanted.rough.len() < 2 && wanted.rough.len() < wanted.word.chars().count() || wanted.rough.is_empty();
        if written == Some(WHOLE) || is_worn {
            return written;
        }
        written.max(closeness(&wanted.rough, &across.rough))
    }
}

fn push_line(lines: &mut String, word: &str) {
    if lines.is_empty() {
        lines.push('\n');
    }
    lines.push_str(word);
    lines.push('\n');
}

/// A word to find, with its rough spelling for the words written in other letters.
struct Wanted {
    word: String,
    rough: String,
    is_cyrillic: bool,
}

impl Wanted {
    fn new(word: String) -> Wanted {
        Wanted {
            rough: rough(&word),
            is_cyrillic: is_cyrillic(&word),
            word,
        }
    }
}

/// How one of the lines has the word, at its best.
fn closeness(word: &str, lines: &str) -> Option<usize> {
    let mut best = None;
    for (at, _) in lines.match_indices(word) {
        let is_start = lines[..at].ends_with('\n');
        let is_end = lines[at + word.len()..].starts_with('\n');
        best = best.max(Some(match (is_start, is_end) {
            (true, true) => return Some(WHOLE),
            (true, false) => START,
            _ => INSIDE,
        }));
    }
    best
}

/// The words of every record of one graph, as it was loaded.
#[derive(Debug, Default)]
pub struct WordIndex(Vec<Parts>);

/// The words of a record's parts.
#[derive(Debug)]
struct Parts {
    name: Words,
    aliases: Words,
    fields: Words,
    text: Option<Arc<Words>>,
}

/// A record that a search found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub record: usize,
    /// Whether one of the words is only in its text, and not in what the record is called or its fields.
    pub is_by_text: bool,
}

impl Graph {
    /// Gathers the words of every record. `text` gives those of what the record at an index holds, which may be read
    /// from a document that isn't text itself.
    pub fn index_words(&self, mut text: impl FnMut(usize) -> Option<Arc<Words>>) -> WordIndex {
        let parts = self.nodes.iter().enumerate().map(|(idx, node)| Parts {
            name: Words::of([node.input.name.as_str(), &self.title_of(idx)]),
            aliases: Words::of(node.input.aliases.iter().flatten()),
            fields: Words::of(field_texts(node.input.fields.values())),
            text: text(idx),
        });
        WordIndex(parts.collect())
    }

    /// The records where every word of `text` appears, in some part, best first and then by path. A word also matches
    /// inside a longer one, and across Latin and Cyrillic letters. A text with no word matches nothing. The index is
    /// this graph's.
    pub fn search_in(&self, index: &WordIndex, text: &str, options: &SearchOptions) -> Vec<Hit> {
        let wanted: Vec<Wanted> = words(text).into_iter().map(Wanted::new).collect();
        if wanted.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<(u32, Hit)> = self
            .searched(options)
            .into_iter()
            .filter_map(|record| {
                let (score, is_by_text) = score(&index.0[record], &wanted)?;
                Some((score, Hit { record, is_by_text }))
            })
            .collect();
        found.sort_by(|(score_a, a), (score_b, b)| {
            score_b
                .cmp(score_a)
                .then_with(|| self.nodes[a.record].path.cmp(&self.nodes[b.record].path))
        });
        found.into_iter().map(|(_, hit)| hit).collect()
    }

    /// The same, with an index made for this one search from the texts the graph itself holds.
    pub fn search(&self, text: &str, options: &SearchOptions) -> Vec<usize> {
        let index = self.index_words(|idx| Some(Arc::new(Words::of([self.text(idx)?]))));
        let found = self.search_in(&index, text, options);
        found.into_iter().map(|hit| hit.record).collect()
    }

    /// The records a search with these options looks at.
    pub fn searched(&self, options: &SearchOptions) -> Vec<usize> {
        let types: HashSet<String> = options.types.iter().map(|name| key_of(name)).collect();
        Reach::new(self)
            .covered(self, &[], options.scope, options.service)
            .into_iter()
            .filter(|&idx| types.is_empty() || types.contains(&key_of(&self.nodes[idx].resolved.name)))
            .filter(|&idx| options.replaced || !self.nodes[idx].inverses.contains_key(REPLACED_BY))
            .collect()
    }

    /// How many records there are.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// What the record's blob is, when it has one.
    pub fn blob(&self, idx: usize) -> Option<&BlobInfo> {
        self.nodes[idx].input.blob.as_ref()
    }

    /// The text of the record's blob, when that is text.
    pub fn text(&self, idx: usize) -> Option<&str> {
        self.nodes[idx].input.text.as_deref()
    }

    /// What says what the record is, but for its text: its name, title, aliases and fields, a line for each.
    pub fn summary(&self, idx: usize) -> String {
        let node = &self.nodes[idx];
        let mut lines = vec![self.title_of(idx)];
        if node.input.name != lines[0] {
            lines.push(node.input.name.clone());
        }
        lines.extend(node.input.aliases.iter().flatten().cloned());
        lines.extend(field_texts(node.input.fields.values()));
        lines.join("\n")
    }

    /// The titles of the record and of the one it is in, which say what a text is about.
    pub fn heading(&self, idx: usize) -> String {
        let title = self.title_of(idx);
        match self.nodes[idx].input.home.filter(|&home| home != 0) {
            Some(home) => format!("{} / {title}", self.title_of(home)),
            None => title,
        }
    }
}

/// The sum over the words of the best score of a part holding it, and whether one is only in the text; `None` when a word
/// is in no part.
fn score(parts: &Parts, wanted: &[Wanted]) -> Option<(u32, bool)> {
    let about = [
        (NAME_OR_TITLE, &parts.name),
        (ALIAS, &parts.aliases),
        (FIELD, &parts.fields),
    ];
    let (mut sum, mut is_by_text) = (0, false);
    for word in wanted {
        let in_part = |(scores, words): (&[u32; 3], &Words)| Some(scores[words.closeness(word)?]);
        let best = about
            .iter()
            .filter_map(|(scores, words)| in_part((scores, words)))
            .max();
        let in_text = parts.text.as_deref().and_then(|words| in_part((&TEXT, words)));
        is_by_text |= best.is_none();
        sum += best.max(in_text)?;
    }
    Some((sum, is_by_text))
}

/// Every value in the fields as text, in lists and groups too.
fn field_texts<'a>(values: impl Iterator<Item = &'a FieldValue>) -> Vec<String> {
    let mut texts = Vec::new();
    let mut pending: Vec<&FieldValue> = values.collect();
    pending.reverse();
    while let Some(value) = pending.pop() {
        match value {
            FieldValue::Text(text)
            | FieldValue::Date(text)
            | FieldValue::Datetime(text)
            | FieldValue::LocalDatetime(text)
            | FieldValue::Time(text) => texts.push(text.clone()),
            FieldValue::Number(Number::Integer(number)) => texts.push(number.to_string()),
            FieldValue::Number(Number::Float(number)) => texts.push(number.to_string()),
            FieldValue::Boolean(flag) => texts.push(flag.to_string()),
            FieldValue::Many(items) => pending.extend(items.iter().rev()),
            FieldValue::Group(entries) => pending.extend(entries.values().rev()),
        }
    }
    texts
}
