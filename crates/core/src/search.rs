//! Search by words: the records where every word of a text appears, best first.

use crate::graph::Graph;
use crate::input::{FieldValue, Number};
use crate::key::key_of;
use crate::query::Reach;
use crate::values::REPLACED_BY;
use std::collections::HashSet;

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

// What a word scores for the best part it appears in. These weights are a first guess, to be tuned on real use.
const NAME_OR_TITLE: u32 = 4;
const ALIAS: u32 = 3;
const FIELD: u32 = 2;
const TEXT: u32 = 1;

/// The words of a text: runs of letters, marks and numbers, folded as keys are.
pub(crate) fn words(text: &str) -> Vec<String> {
    key_of(text)
        .split('_')
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

impl Graph {
    /// The records where every word of `text` appears, in some part, best first and then by path. A text with no
    /// word matches nothing.
    pub fn search(&self, text: &str, options: &SearchOptions) -> Vec<usize> {
        let wanted = words(text);
        if wanted.is_empty() {
            return Vec::new();
        }
        let types: HashSet<String> = options.types.iter().map(|name| key_of(name)).collect();
        let reach = Reach::new(self);
        let mut found: Vec<(u32, usize)> = reach
            .covered(self, &[], options.scope, options.service)
            .into_iter()
            .filter(|&idx| types.is_empty() || types.contains(&key_of(&self.nodes[idx].resolved.name)))
            .filter(|&idx| options.replaced || !self.nodes[idx].inverses.contains_key(REPLACED_BY))
            .filter_map(|idx| self.score(idx, &wanted).map(|score| (score, idx)))
            .collect();
        found.sort_by(|(score_a, a), (score_b, b)| {
            score_b
                .cmp(score_a)
                .then_with(|| self.nodes[*a].path.cmp(&self.nodes[*b].path))
        });
        found.into_iter().map(|(_, idx)| idx).collect()
    }

    /// The sum over the words of the best score of a part holding it; `None` when a word is in no part.
    fn score(&self, idx: usize, wanted: &[String]) -> Option<u32> {
        let node = &self.nodes[idx];
        let mut parts: Vec<(u32, HashSet<String>)> = vec![
            (NAME_OR_TITLE, words_of([node.input.name.as_str(), &self.title_of(idx)])),
            (ALIAS, words_of(node.input.aliases.iter().flatten())),
            (FIELD, field_words(node.input.fields.values())),
        ];
        if let Some(text) = &node.input.text {
            parts.push((TEXT, words_of([text])));
        }
        wanted
            .iter()
            .map(|word| {
                parts
                    .iter()
                    .filter(|(_, held)| held.contains(word))
                    .map(|(score, _)| *score)
                    .max()
            })
            .sum()
    }
}

fn words_of<S: AsRef<str>>(texts: impl IntoIterator<Item = S>) -> HashSet<String> {
    texts.into_iter().flat_map(|text| words(text.as_ref())).collect()
}

/// The words of every value in the fields, in lists and groups too.
fn field_words<'a>(values: impl Iterator<Item = &'a FieldValue>) -> HashSet<String> {
    let mut held = HashSet::new();
    let mut pending: Vec<&FieldValue> = values.collect();
    while let Some(value) = pending.pop() {
        let text = match value {
            FieldValue::Text(text)
            | FieldValue::Date(text)
            | FieldValue::Datetime(text)
            | FieldValue::LocalDatetime(text)
            | FieldValue::Time(text) => text.clone(),
            FieldValue::Number(Number::Integer(number)) => number.to_string(),
            FieldValue::Number(Number::Float(number)) => number.to_string(),
            FieldValue::Boolean(flag) => flag.to_string(),
            FieldValue::Many(items) => {
                pending.extend(items);
                continue;
            }
            FieldValue::Group(entries) => {
                pending.extend(entries.values());
                continue;
            }
        };
        held.extend(words(&text));
    }
    held
}
