//! Bounded, trimmed text values used for titles and names.

use crate::validation::{Field, ValidationError};

/// A positive integer written in digits, as in a path or on a command line. `None` for anything else, a sign and a
/// leading zero included, and for one too big for a `u32`.
pub(crate) fn parse_positive(raw: &str) -> Option<u32> {
    if raw.is_empty() || raw.starts_with('0') || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    raw.parse().ok()
}

/// Trims `raw` and checks it is non-empty, at most `max` characters long and free of NUL.
pub(crate) fn parse_required(raw: &str, field: Field, max: usize) -> Result<String, ValidationError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ValidationError::Empty { field });
    }
    if trimmed.chars().count() > max {
        return Err(ValidationError::TooLong { field, max });
    }
    if trimmed.contains('\0') {
        return Err(ValidationError::FieldInvalid { field });
    }
    Ok(trimmed.to_owned())
}

/// [`parse_required`] for a one-line label: no control character at all, so a name can't carry an escape sequence or
/// a line break into a terminal or a log.
pub(crate) fn parse_name(raw: &str, field: Field, max: usize) -> Result<String, ValidationError> {
    let name = parse_required(raw, field, max)?;
    if name.chars().any(char::is_control) {
        return Err(ValidationError::FieldInvalid { field });
    }
    Ok(name)
}

/// Trims `raw` for a long text that may be left out: blank gives `None`, and more than `max` characters is too long.
pub(crate) fn parse_optional(raw: &str, field: Field, max: usize) -> Result<Option<String>, ValidationError> {
    match parse_required(raw, field, max) {
        Ok(text) => Ok(Some(text)),
        Err(ValidationError::Empty { .. }) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Declares a text that is trimmed and has at most so many characters, with its `parse` for the field it comes from.
///
/// `parse_required` and `parse_name` refuse a blank text; `parse_optional` makes it `None`.
macro_rules! text_type {
    ($(#[$meta:meta])* $name:ident = parse_optional($field:expr, $max:expr)) => {
        $crate::text::text_type!(@type $(#[$meta])* $name, $max);

        impl $name {
            /// A blank text means none and gives `None`. Surrounding whitespace is kept off.
            pub fn parse(raw: &str) -> Result<Option<Self>, $crate::validation::ValidationError> {
                $crate::text::parse_optional(raw, $field, Self::MAX_CHARS).map(|text| text.map(Self))
            }
        }
    };
    ($(#[$meta:meta])* $name:ident = $parse:ident($field:expr, $max:expr)) => {
        $crate::text::text_type!(@type $(#[$meta])* $name, $max);

        impl $name {
            pub fn parse(raw: &str) -> Result<Self, $crate::validation::ValidationError> {
                $crate::text::$parse(raw, $field, Self::MAX_CHARS).map(Self)
            }
        }
    };
    (@type $(#[$meta:meta])* $name:ident, $max:expr) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct $name(String);

        impl $name {
            pub const MAX_CHARS: usize = $max;

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
    };
}
pub(crate) use text_type;

text_type!(
    /// A team or heap name: trimmed, 1 to 100 characters.
    Name = parse_name(Field::Name, 100)
);

/// Background text for a heap or a step, plain for now: blank means none, at most 20,000 characters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Context(String);

impl Context {
    pub const MAX_CHARS: usize = 20_000;

    /// Blank input means "no context" and gives `None`. Surrounding whitespace is kept off.
    pub fn parse(raw: &str) -> Result<Option<Self>, ValidationError> {
        Self::parse_as(raw, Field::Context)
    }

    /// [`Self::parse`] for a text with the same rules that goes by another name, such as a question's details.
    pub fn parse_as(raw: &str, field: Field) -> Result<Option<Self>, ValidationError> {
        parse_optional(raw, field, Self::MAX_CHARS).map(|text| text.map(Self))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn context_is_trimmed_and_blank_means_none() {
        expect_that!(Context::parse("  \n "), ok(none()));
        expect_that!(
            Context::parse(" hi ").map(|context| context.map(|context| context.as_str().to_owned())),
            ok(some(eq("hi")))
        );
        expect_that!(Context::parse(&"x".repeat(20_000)), ok(some(anything())));
        expect_that!(
            Context::parse(&"x".repeat(20_001)),
            err(eq(&ValidationError::TooLong {
                field: Field::Context,
                max: 20_000
            }))
        );
    }

    #[gtest]
    fn nul_is_refused_in_every_text_but_tabs_and_newlines_stay() {
        expect_that!(
            parse_required("a\0b", Field::Title, 10),
            err(eq(&ValidationError::FieldInvalid { field: Field::Title }))
        );
        expect_that!(
            Context::parse("a\0b"),
            err(eq(&ValidationError::FieldInvalid { field: Field::Context }))
        );
        expect_that!(
            Context::parse("a\tb\nc").map(|context| context.map(|context| context.as_str().to_owned())),
            ok(some(eq("a\tb\nc")))
        );
    }

    #[gtest]
    fn a_name_refuses_every_control_character() {
        expect_that!(
            Name::parse("a\u{1b}b"),
            err(eq(&ValidationError::FieldInvalid { field: Field::Name }))
        );
        expect_that!(
            Name::parse("a\nb"),
            err(eq(&ValidationError::FieldInvalid { field: Field::Name }))
        );
        expect_that!(Name::parse(" Platform team "), ok(anything()));
    }
}
