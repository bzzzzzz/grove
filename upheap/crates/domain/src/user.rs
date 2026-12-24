//! Users and their credentials rules.

use crate::handle::Handle;
use crate::ids::coded_enum;
use crate::text::parse_name;
use crate::validation::{Field, ValidationError};
use crate::{Timestamp, UserId, Version};

/// A normalised email address: trimmed and lowercased, with one `@` and something on both sides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Email(String);

impl Email {
    /// RFC 5321 limits a forward path to 254 characters.
    pub const MAX_CHARS: usize = 254;

    pub fn parse(raw: &str) -> Result<Self, ValidationError> {
        let normalised = raw.trim().to_lowercase();
        let Some((local, domain)) = normalised.split_once('@') else {
            return Err(ValidationError::EmailInvalid);
        };
        let well_formed = !local.is_empty()
            && !domain.is_empty()
            && !domain.contains('@')
            && !normalised.chars().any(|c| c.is_whitespace() || c.is_control())
            && normalised.chars().count() <= Self::MAX_CHARS;
        if !well_formed {
            return Err(ValidationError::EmailInvalid);
        }
        Ok(Self(normalised))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The name shown for a user: trimmed, 1 to 100 characters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayName(String);

impl DisplayName {
    pub const MAX_CHARS: usize = 100;

    pub fn parse(raw: &str) -> Result<Self, ValidationError> {
        parse_name(raw, Field::DisplayName, Self::MAX_CHARS).map(Self)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User {
    pub id: UserId,
    /// The slug of the user's personal team, so no team can take it. Never changes.
    pub username: Handle,
    pub email: Email,
    pub display_name: DisplayName,
    pub created_at: Timestamp,
    pub version: Version,
}

coded_enum! {
    /// How an item opens from a list on a tablet or a wide screen: in the pane beside the list, or full screen.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum ItemOpening {
        #[default]
        Pane = "pane",
        FullScreen = "full_screen",
    }
}

impl ItemOpening {
    /// The words the audit log shows the way in.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pane => "Beside the list",
            Self::FullScreen => "Full screen",
        }
    }
}

#[cfg(test)]
mod tests {
    use googletest::prelude::*;

    use super::*;

    #[gtest]
    fn email_is_normalised() {
        let email = Email::parse("  Ada@Example.COM ").expect("valid");
        expect_that!(email.as_str(), eq("ada@example.com"));
    }

    #[gtest]
    fn email_without_at_is_rejected() {
        expect_that!(Email::parse("ada.example.com"), err(eq(&ValidationError::EmailInvalid)));
        expect_that!(Email::parse("a@b@c"), err(eq(&ValidationError::EmailInvalid)));
        expect_that!(Email::parse("@b"), err(eq(&ValidationError::EmailInvalid)));
    }

    #[gtest]
    fn email_with_a_control_character_is_rejected() {
        for raw in [
            "a\u{1b}b@x.io",
            "a\0b@x.io",
            "a\u{7}b@x.io",
            "ab@x.io\u{7f}",
            "a\u{85}b@x.io",
        ] {
            expect_that!(Email::parse(raw), err(eq(&ValidationError::EmailInvalid)), "{raw:?}");
        }
    }
}
