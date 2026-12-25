//! Record names from titles, as the files take them (model-spec.md, Names, keys and paths).

/// Bytes a name may take, under the model's 200 so that an extension and a metadata file's suffix fit.
const MAX_BYTES: usize = 190;

const WINDOWS_RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2",
    "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// A name a graph takes from `raw`: what a file name can't hold is replaced by `-` (the model refuses `/ \ : * ? " < >
/// |` and control characters), leading dots and spaces and trailing ones are dropped, and it is cut to fit.
pub(crate) fn sanitize(raw: &str) -> String {
    sanitize_within(raw, MAX_BYTES)
}

/// Whether a record can be named `raw` as it is.
pub fn is_name(raw: &str) -> bool {
    sanitize(raw) == raw
}

/// `raw` as a name that clashed with a sibling's: its sanitized form with ` (suffix)` added, within the length.
pub(crate) fn with_suffix(raw: &str, suffix: &str) -> String {
    let suffix = sanitize_within(suffix, MAX_BYTES / 2);
    let base = sanitize_within(raw, MAX_BYTES - suffix.len() - 3);
    format!("{base} ({suffix})")
}

fn sanitize_within(raw: &str, limit: usize) -> String {
    let replaced: String = raw
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                '-'
            } else {
                c
            }
        })
        .collect();
    let mut name = replaced.trim_start_matches(['.', ' ']);
    if name.len() > limit {
        let mut end = limit;
        while !name.is_char_boundary(end) {
            end -= 1;
        }
        name = &name[..end];
    }
    let name = name.trim_end_matches(['.', ' ']);
    if name.is_empty() {
        return "untitled".to_owned();
    }
    if WINDOWS_RESERVED
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(name))
    {
        return format!("{name}_");
    }
    name.to_owned()
}

/// What the model compares names by: lower case, with everything that isn't a letter or a number replaced by `_`.
/// The model folds with Unicode's NFKC_Casefold, which this leaves out: two names it folds together and this doesn't
/// are refused by `grove` when written, not mixed up.
pub(crate) fn key(name: &str) -> String {
    name.chars()
        .flat_map(char::to_lowercase)
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn a_title_loses_what_a_file_name_cant_hold() {
        expect_that!(sanitize("Fix: a/b?"), eq("Fix- a-b-"));
        expect_that!(sanitize("..  .hidden"), eq("hidden"));
        expect_that!(sanitize("Done. "), eq("Done"));
        expect_that!(sanitize("line\nbreak"), eq("line-break"));
        expect_that!(sanitize(" . "), eq("untitled"));
        expect_that!(sanitize("con"), eq("con_"));
    }

    #[gtest]
    fn a_long_title_is_cut_on_a_character_boundary() {
        let name = sanitize(&"é".repeat(300));

        expect_that!(name.len(), le(MAX_BYTES));
        expect_that!(name.chars().all(|c| c == 'é'), eq(true));
    }

    #[gtest]
    fn a_clash_adds_the_key_within_the_length() {
        expect_that!(with_suffix("Same title", "PROJ-7"), eq("Same title (PROJ-7)"));
        expect_that!(with_suffix(&"x".repeat(300), "PROJ-7").len(), le(MAX_BYTES + 3));
    }

    #[gtest]
    fn keys_ignore_case_and_punctuation() {
        expect_that!(key("A,b"), eq(&key("a=B")));
        expect_that!(key("Sofa from Ikea"), eq("sofa_from_ikea"));
    }
}
