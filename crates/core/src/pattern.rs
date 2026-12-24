//! Match patterns and media types.

use crate::key::key_of;
use unicode_normalization::UnicodeNormalization;

/// Whether a media type fits an entry: `type/sub`, `type/*` or `*/*`.
pub fn media_matches(entry: &str, media_type: &str) -> bool {
    specificity(entry, media_type).is_some()
}

/// How closely an entry fits a media type: 2 for an exact one, 1 for `type/*`, 0 for `*/*`.
pub fn specificity(entry: &str, media_type: &str) -> Option<u8> {
    if entry == media_type {
        return Some(2);
    }
    if entry == "*/*" {
        return Some(0);
    }
    let family = entry.strip_suffix("/*")?;
    media_type.split('/').next().filter(|first| *first == family).map(|_| 1)
}

/// Whether a pattern matches the path from a node to a record, compared by key.
///
/// `segments` holds, for each record on the path, the keys it may be named by: its name's, and for a blob its
/// name's with the extension. `*` matches any run within one segment. `**` as a whole segment matches zero or more
/// segments, but at least one when it ends the pattern, so `Fighting/**` doesn't match `Fighting`.
pub fn pattern_matches(pattern: &str, segments: &[Vec<String>]) -> bool {
    let parts: Vec<Part> = pattern
        .trim_matches('/')
        .split('/')
        .map(|part| Part::new(part, key_of))
        .collect();
    matches_from(&parts, segments)
}

/// Whether a pattern matches a path of names as they are on disk: as `pattern_matches`, but only case and the way a
/// letter is encoded don't count. The dot of `*.log` is a dot.
pub fn path_matches(pattern: &str, names: &[String]) -> bool {
    let parts: Vec<Part> = pattern
        .trim_matches('/')
        .split('/')
        .map(|part| Part::new(part, fold_case))
        .collect();
    let segments: Vec<Vec<String>> = names.iter().map(|name| vec![fold_case(name)]).collect();
    matches_from(&parts, &segments)
}

fn fold_case(name: &str) -> String {
    let composed: String = name.nfc().collect();
    caseless::default_case_fold_str(&composed).nfc().collect()
}

enum Part {
    Deep,
    /// A segment with each literal chunk folded as the names are, `*` kept between them.
    Glob(Vec<char>),
}

impl Part {
    fn new(segment: &str, fold: fn(&str) -> String) -> Part {
        if segment == "**" {
            return Part::Deep;
        }
        let folded: Vec<String> = segment.split('*').map(fold).collect();
        Part::Glob(folded.join("*").chars().collect())
    }
}

fn matches_from(parts: &[Part], segments: &[Vec<String>]) -> bool {
    match parts.split_first() {
        None => segments.is_empty(),
        Some((Part::Deep, rest)) => {
            let at_least = usize::from(rest.is_empty());
            (at_least..=segments.len()).any(|taken| matches_from(rest, &segments[taken..]))
        }
        Some((Part::Glob(glob), rest)) => match segments.split_first() {
            Some((keys, others)) => {
                keys.iter()
                    .any(|key| glob_matches(glob, &key.chars().collect::<Vec<_>>()))
                    && matches_from(rest, others)
            }
            None => false,
        },
    }
}

fn glob_matches(pattern: &[char], text: &[char]) -> bool {
    match pattern.split_first() {
        None => text.is_empty(),
        Some(('*', rest)) => (0..=text.len()).any(|skipped| glob_matches(rest, &text[skipped..])),
        Some((c, rest)) => text.first() == Some(c) && glob_matches(rest, &text[1..]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    fn path(names: &[&str]) -> Vec<Vec<String>> {
        names.iter().map(|name| vec![key_of(name)]).collect()
    }

    #[gtest]
    fn star_stays_within_a_segment() {
        expect_eq!(
            pattern_matches("Wiktenauer Version/*", &path(&["wiktenauer version", "0034"])),
            true
        );
        expect_eq!(
            pattern_matches("Wiktenauer Version/*", &path(&["wiktenauer version", "a", "b"])),
            false
        );
        expect_eq!(pattern_matches("Fight*", &path(&["Fight Timeline"])), true);
    }

    #[gtest]
    fn double_star_crosses_levels_and_a_trailing_one_needs_a_segment() {
        expect_eq!(pattern_matches("Fighting/**", &path(&["Fighting", "a", "b"])), true);
        expect_eq!(pattern_matches("Fighting/**", &path(&["Fighting"])), false);
        expect_eq!(pattern_matches("A/**/z", &path(&["A", "z"])), true);
        expect_eq!(pattern_matches("A/**/z", &path(&["A", "b", "c", "z"])), true);
    }

    #[gtest]
    fn a_segment_may_carry_the_extension() {
        let segments = vec![vec![key_of("Fight Timeline"), key_of("Fight Timeline.md")]];
        expect_eq!(pattern_matches("*.md", &segments), true);
        expect_eq!(pattern_matches("*.pdf", &segments), false);
    }

    #[gtest]
    fn media_entries_by_specificity() {
        expect_eq!(specificity("text/markdown", "text/markdown"), Some(2));
        expect_eq!(specificity("text/*", "text/markdown"), Some(1));
        expect_eq!(specificity("*/*", "text/markdown"), Some(0));
        expect_eq!(specificity("image/*", "text/markdown"), None);
    }
}
