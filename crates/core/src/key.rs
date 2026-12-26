//! Keys, and the rules a name must meet.

use crate::SERVICE;
use unicode_general_category::{GeneralCategory, get_general_category};
use unicode_normalization::UnicodeNormalization;

/// The key of a name: what two names must differ in to be told apart.
///
/// NFKC, then full case folding, then NFKC again, with every `Cf` character dropped, then every character that
/// isn't a letter, mark or number replaced by `_`, one for one. Dropping `Cf` approximates NFKC_Casefold's removal
/// of default-ignorable characters; exact handling waits until a real name needs it.
pub fn key_of(name: &str) -> String {
    let normalised: String = name.nfkc().collect();
    let folded = caseless::default_case_fold_str(&normalised);
    folded
        .nfkc()
        .filter(|c| get_general_category(*c) != GeneralCategory::Format)
        .map(|c| if is_letter_mark_or_number(c) { c } else { '_' })
        .collect()
}

fn is_letter_mark_or_number(c: char) -> bool {
    use GeneralCategory::*;
    matches!(
        get_general_category(c),
        UppercaseLetter
            | LowercaseLetter
            | TitlecaseLetter
            | ModifierLetter
            | OtherLetter
            | NonspacingMark
            | SpacingMark
            | EnclosingMark
            | DecimalNumber
            | LetterNumber
            | OtherNumber
    )
}

const DEVICES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2",
    "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];
/// The characters a name can't hold, besides the control characters.
pub const FORBIDDEN: [char; 10] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|', '\0'];
const MAX_NAME_BYTES: usize = 200;

/// Whether Windows keeps the name for a device.
pub fn is_device(name: &str) -> bool {
    DEVICES.iter().any(|device| device.eq_ignore_ascii_case(name))
}

/// Why a name breaks the naming rules, or `None` when it keeps them.
pub fn name_defect(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        return Some("is empty");
    }
    if name.starts_with('.') && name != SERVICE {
        return Some("starts with a dot");
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Some("ends with a dot or a space");
    }
    if name
        .chars()
        .any(|c| get_general_category(c) == GeneralCategory::Control)
    {
        return Some("holds a control character");
    }
    if name.chars().any(|c| FORBIDDEN.contains(&c)) {
        return Some("holds a character a file name can't");
    }
    if is_device(name) {
        return Some("is reserved on Windows");
    }
    if name.len() > MAX_NAME_BYTES {
        return Some("is longer than 200 bytes");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn keys_fold_and_replace() {
        expect_eq!(key_of("Sofa from Ikea"), "sofa_from_ikea");
        expect_eq!(key_of("C++"), "c__");
        expect_eq!(key_of("C#"), "c_");
        expect_eq!(key_of("Straße"), key_of("STRASSE"));
    }

    #[gtest]
    fn key_drops_a_soft_hyphen() {
        expect_eq!(key_of("co\u{AD}op"), "coop");
    }

    #[gtest]
    fn names_break_each_rule() {
        let long = "a".repeat(201);
        let broken = [
            "",
            ".hidden",
            "trail.",
            "trail ",
            "tab\there",
            "a:b",
            "a|b",
            "con",
            "Lpt9",
            long.as_str(),
        ];
        for name in broken {
            expect_that!(name_defect(name), some(anything()), "{name:?}");
        }
    }

    #[gtest]
    fn names_keep_the_rules() {
        for name in ["Sofa from Ikea", "Node.js", ".service", "0034_I.1v.4+I.2r.1"] {
            expect_that!(name_defect(name), none(), "{name:?}");
        }
    }
}
