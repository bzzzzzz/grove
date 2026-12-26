//! What an agent suggests to change in a heap's context and links, which only the person changes: a context steers every
//! later run in the heap.
//!
//! A suggestion is a difference and not a text: it keeps the context as the run saw it, so what the person changed
//! elsewhere since stays when they accept it.

use std::ops::Range;
use std::time::Instant;

use similar::{Algorithm, DiffTag, capture_diff_slices_deadline};

use crate::heap::HeapLink;
use crate::ids::coded_enum;
use crate::text::{Context, parse_required};
use crate::text_diff::{DiffPiece, DiffPieceKind};
use crate::validation::Field;
use crate::{HeapId, RunId, SuggestionId, Timestamp, UserId, ValidationError};

/// Why the change is suggested, or why it was dismissed: 1 to 2,000 characters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SuggestionReason(String);

impl SuggestionReason {
    pub const MAX_CHARS: usize = 2_000;

    pub fn parse(raw: &str, field: Field) -> Result<Self, ValidationError> {
        parse_required(raw, field, Self::MAX_CHARS).map(Self)
    }

    /// A reason read back from storage, which was checked when it was written.
    pub const fn from_stored(text: String) -> Self {
        Self(text)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A whole new context, with the one it was written against.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SuggestedContext {
    pub base: Option<Context>,
    pub text: Context,
}

/// A link to add, or a new address for the one of its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SuggestedLink {
    pub link: HeapLink,
    /// The address that the link of this name had then; `None` when there was none.
    pub was: Option<String>,
}

coded_enum! {
    /// What the person did with a suggestion.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum SuggestionOutcome {
        Accepted = "accepted",
        Dismissed = "dismissed",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SuggestionEnded {
    pub at: Timestamp,
    pub outcome: SuggestionOutcome,
    /// Why it was dismissed, when the person said.
    pub because: Option<SuggestionReason>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeapSuggestion {
    pub id: SuggestionId,
    pub heap_id: HeapId,
    /// The run that suggests it, or whose review does.
    pub run_id: RunId,
    pub in_review: bool,
    /// The person whose agent it is.
    pub created_by: UserId,
    pub created_at: Timestamp,
    pub why: SuggestionReason,
    pub context: Option<SuggestedContext>,
    pub links: Vec<SuggestedLink>,
    /// `None` while it waits for the person.
    pub ended: Option<SuggestionEnded>,
}

/// A heap's context and links as they would be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeapMaterial {
    pub context: Option<Context>,
    pub links: Vec<HeapLink>,
}

/// What a suggestion makes of a heap as it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    /// With a conflict it is the suggestion's side: its own context, and its address for a link.
    pub to: HeapMaterial,
    /// Whether the person has changed the same part since, so that only they can say what it becomes.
    pub conflict: bool,
}

impl HeapSuggestion {
    /// Puts the change into `now`, the heap's context and links. A merge not found by `deadline` counts as a conflict.
    pub fn apply(&self, now: &HeapMaterial, deadline: Option<Instant>) -> Applied {
        let mut conflict = false;
        let context = match &self.context {
            None => now.context.clone(),
            Some(suggested) => {
                let text = |context: &Option<Context>| context.as_ref().map_or("", Context::as_str).to_owned();
                let merged = merge_lines(
                    &text(&suggested.base),
                    &text(&now.context),
                    suggested.text.as_str(),
                    deadline,
                );
                match merged.map(|merged| Context::parse(&merged)) {
                    Some(Ok(merged)) => merged,
                    // Also when the two together are longer than a context may be.
                    Some(Err(_)) | None => {
                        conflict = true;
                        Some(suggested.text.clone())
                    }
                }
            }
        };
        let mut links = now.links.clone();
        for SuggestedLink { link, was } in &self.links {
            let held = links.iter_mut().find(|held| held.name() == link.name());
            let is = held.as_ref().map(|held| held.url().to_owned());
            conflict |= is != *was && is.as_deref() != Some(link.url());
            match held {
                Some(held) => *held = link.clone(),
                None => links.push(link.clone()),
            }
        }
        Applied {
            to: HeapMaterial { context, links },
            conflict,
        }
    }
}

/// A stretch of the old lines, and what stands in its place.
struct Hunk<'a> {
    old: Range<usize>,
    new: Vec<&'a str>,
}

fn hunks<'a>(old: &[&'a str], new: &[&'a str], deadline: Option<Instant>) -> Vec<Hunk<'a>> {
    let mut hunks: Vec<Hunk<'a>> = Vec::new();
    for op in capture_diff_slices_deadline(Algorithm::Myers, old, new, deadline) {
        let (tag, from, to) = op.as_tag_tuple();
        if tag == DiffTag::Equal {
            continue;
        }
        match hunks.last_mut() {
            Some(last) if last.old.end == from.start => {
                last.old.end = from.end;
                last.new.extend(&new[to]);
            }
            _ => hunks.push(Hunk {
                old: from,
                new: new[to].to_vec(),
            }),
        }
    }
    hunks
}

/// `base` with the changes of both `ours` and `theirs`, line by line; `None` when both changed the same lines, or lines
/// next to each other, in different ways.
fn merge_lines(base: &str, ours: &str, theirs: &str, deadline: Option<Instant>) -> Option<String> {
    if ours == theirs || theirs == base {
        return Some(ours.to_owned());
    }
    if ours == base {
        return Some(theirs.to_owned());
    }
    let base: Vec<&str> = base.lines().collect();
    let ours: Vec<&str> = ours.lines().collect();
    let theirs: Vec<&str> = theirs.lines().collect();
    let mut left = hunks(&base, &ours, deadline).into_iter().peekable();
    let mut right = hunks(&base, &theirs, deadline).into_iter().peekable();
    let mut merged: Vec<&str> = Vec::new();
    let mut at = 0;
    loop {
        let next = match (left.peek(), right.peek()) {
            (None, None) => break,
            (Some(a), Some(b)) if a.old.start <= b.old.end && b.old.start <= a.old.end => {
                if a.old != b.old || a.new != b.new {
                    return None;
                }
                left.next();
                right.next()
            }
            (Some(a), Some(b)) if a.old.start < b.old.start => left.next(),
            (Some(_), None) => left.next(),
            (_, Some(_)) => right.next(),
        }?;
        merged.extend(&base[at..next.old.start]);
        merged.extend(&next.new);
        at = next.old.end;
    }
    merged.extend(&base[at..]);
    Some(merged.join("\n"))
}

/// The lines of `before` and `after`, each marked as in both, removed or added, in order.
pub fn diff_lines(before: &str, after: &str, deadline: Option<Instant>) -> Vec<DiffPiece> {
    let old: Vec<&str> = before.lines().collect();
    let new: Vec<&str> = after.lines().collect();
    let mut pieces = Vec::new();
    let mut push = |kind, lines: &[&str]| {
        pieces.extend(lines.iter().map(|line| DiffPiece {
            kind,
            text: (*line).to_owned(),
        }));
    };
    for op in capture_diff_slices_deadline(Algorithm::Myers, &old, &new, deadline) {
        let (tag, from, to) = op.as_tag_tuple();
        if tag == DiffTag::Equal {
            push(DiffPieceKind::Same, &new[to]);
        } else {
            push(DiffPieceKind::Removed, &old[from]);
            push(DiffPieceKind::Added, &new[to]);
        }
    }
    pieces
}

#[cfg(test)]
mod tests {
    use googletest::prelude::*;

    use super::*;

    const BASE: &str = "# Build\nRun make.\n\n# Review\nIn a pull request.\n\n# Release\nOn Fridays.";

    fn merge(ours: &str, theirs: &str) -> Option<String> {
        merge_lines(BASE, ours, theirs, None)
    }

    #[gtest]
    fn changes_to_different_parts_are_both_kept() {
        let ours = BASE.replace("On Fridays.", "On Mondays.\nNever before a holiday.");
        let theirs = BASE.replace("Run make.", "Run bazel test.");

        let merged = merge(&ours, &theirs);

        let both = ours.replace("Run make.", "Run bazel test.");
        expect_that!(merged, some(eq(&both)));
        expect_that!(merge(&theirs, &ours), some(eq(&both)));
    }

    #[gtest]
    fn a_change_to_the_same_or_the_next_line_conflicts_unless_it_is_the_same() {
        let theirs = BASE.replace("Run make.", "Run bazel test.");
        expect_that!(merge(&BASE.replace("Run make.", "Run just."), &theirs), none());
        expect_that!(merge(&BASE.replace("# Build", "# Building"), &theirs), none());
        expect_that!(merge(&BASE.replace("Run make.\n", ""), &theirs), none());
        expect_that!(
            merge(&format!("{theirs}\nMore."), &theirs),
            some(eq(&format!("{theirs}\nMore.")))
        );
    }

    #[gtest]
    fn lines_added_at_the_end_by_both_conflict_and_by_one_do_not() {
        let theirs = format!("{BASE}\nTheirs.");
        expect_that!(merge(BASE, &theirs), some(eq(&theirs)));
        expect_that!(merge(&format!("{BASE}\nOurs."), &theirs), none());
        expect_that!(
            merge(&BASE.replace("# Build", "# Building"), &theirs),
            some(eq(&theirs.replace("# Build", "# Building")))
        );
    }

    #[gtest]
    fn a_text_written_where_there_was_none_conflicts_with_another() {
        expect_that!(merge_lines("", "", "New.", None), some(eq("New.")));
        expect_that!(merge_lines("", "Ours.", "New.", None), none());
    }

    #[gtest]
    fn a_diff_has_every_line_once_with_the_removed_before_the_added() {
        let diff = diff_lines("a\nb\nc", "a\nB\nc\nd", None);

        let shown: Vec<_> = diff.iter().map(|piece| (piece.kind, piece.text.as_str())).collect();
        expect_that!(
            shown,
            elements_are![
                eq(&(DiffPieceKind::Same, "a")),
                eq(&(DiffPieceKind::Removed, "b")),
                eq(&(DiffPieceKind::Added, "B")),
                eq(&(DiffPieceKind::Same, "c")),
                eq(&(DiffPieceKind::Added, "d")),
            ]
        );
    }

    fn link(url: &str) -> HeapLink {
        HeapLink::parse("Docs", url).expect("valid")
    }

    fn suggestion(links: Vec<SuggestedLink>) -> HeapSuggestion {
        let id = uuid::Uuid::from_u128(1);
        HeapSuggestion {
            id: SuggestionId::from_uuid(id),
            heap_id: HeapId::from_uuid(id),
            run_id: RunId::from_uuid(id),
            in_review: false,
            created_by: UserId::from_uuid(id),
            created_at: Timestamp::from_millis(0).expect("valid"),
            why: SuggestionReason::from_stored("Moved".to_owned()),
            context: None,
            links,
            ended: None,
        }
    }

    #[gtest]
    fn a_link_conflicts_when_its_address_has_changed_since() {
        let (old, new, other) = ("https://a.example/", "https://b.example/", "https://c.example/");
        let now = |url: Option<&str>| HeapMaterial {
            context: None,
            links: url.map(link).into_iter().collect(),
        };
        let conflicts = |was: Option<&str>, is: Option<&str>| {
            let suggestion = suggestion(vec![SuggestedLink {
                link: link(new),
                was: was.map(str::to_owned),
            }]);
            let applied = suggestion.apply(&now(is), None);
            expect_that!(applied.to, eq(&now(Some(new))));
            applied.conflict
        };

        expect_false!(conflicts(None, None));
        expect_false!(conflicts(Some(old), Some(old)));
        expect_false!(conflicts(Some(old), Some(new)));
        expect_true!(conflicts(Some(old), Some(other)));
        expect_true!(conflicts(Some(old), None));
        expect_true!(conflicts(None, Some(other)));
    }
}
