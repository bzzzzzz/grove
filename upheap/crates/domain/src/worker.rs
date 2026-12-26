//! Workers: agent loops on other machines, each let in with a token of its own that does only what the loop does.

use crate::personal_token::TokenExpiry;
use crate::{Duration, Timestamp};

/// What a worker's token starts with.
pub const WORKER_TOKEN_PREFIX: &str = "upw_";
/// What a run's token starts with.
pub const RUN_TOKEN_PREFIX: &str = "upr_";

/// How long a worker that was let in stays so without a request: a machine that was wiped can't say it is gone.
pub const IDLE_FOR: Duration = Duration::from_days(7);

/// How many workers may wait to be let in at a time.
pub const MAX_WAITING: usize = 5;
/// How long a worker's code is good for.
pub const CODE_GOOD_FOR: Duration = Duration::from_minutes(10);

/// How long a token made for the environment of a worker may last. It always ends, as it lies there in the open.
pub const ENVIRONMENT_EXPIRIES: &[TokenExpiry] = &[TokenExpiry::Days30, TokenExpiry::Days90, TokenExpiry::Year1];

/// The code a worker shows and the person types or opens, such as `KTRW-4821`. It names who asks and lets nobody in by
/// itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerCode(String);

impl WorkerCode {
    /// No vowels, so no word comes out, and nothing that is read as another.
    const LETTERS: &[u8; 16] = b"BCDFGHJKMNPRTVWX";
    const DIGITS: &[u8; 8] = b"23456789";
    const HALF: usize = 4;

    /// The code that random bytes make. Both alphabets divide 256, so each character is as likely as any other.
    pub fn from_random(bytes: [u8; 2 * Self::HALF]) -> Self {
        let (letters, digits) = bytes.split_at(Self::HALF);
        let pick = |bytes: &[u8], from: &[u8]| -> String {
            bytes
                .iter()
                .map(|byte| char::from(from[usize::from(*byte) % from.len()]))
                .collect()
        };
        Self(format!(
            "{}-{}",
            pick(letters, Self::LETTERS),
            pick(digits, Self::DIGITS)
        ))
    }

    /// The code as a person types it: in any case, with or without the dash, and spaces are nothing. `None` for what is
    /// no code.
    pub fn parse(raw: &str) -> Option<Self> {
        let typed: String = raw
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .map(|c| c.to_ascii_uppercase())
            .collect();
        if typed.len() != 2 * Self::HALF || !typed.is_ascii() {
            return None;
        }
        let (letters, digits) = typed.split_at(Self::HALF);
        let is_code =
            letters.bytes().all(|b| Self::LETTERS.contains(&b)) && digits.bytes().all(|b| Self::DIGITS.contains(&b));
        is_code.then(|| Self(format!("{letters}-{digits}")))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What ends a worker's token by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkerEnd {
    /// It was let in by its code: it ends once nothing was heard from it for [`IDLE_FOR`].
    WhenIdle,
    /// It was made for the environment: it ends then, used or not.
    At(Timestamp),
}

impl WorkerEnd {
    /// Whether the token has ended by `now`, when the worker was last heard from at `heard_at`.
    pub fn has_come(self, heard_at: Timestamp, now: Timestamp) -> bool {
        match self {
            Self::WhenIdle => heard_at.checked_add(IDLE_FOR).is_some_and(|end| end <= now),
            Self::At(end) => end <= now,
        }
    }
}

crate::ids::coded_enum! {
    /// A sign-in of the worker's machine that is gone. The worker claims nothing until it is back.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum SignedOutOf {
        GitHub = "github",
        Claude = "claude",
        Copilot = "copilot",
    }
}

#[cfg(test)]
mod tests {
    use googletest::prelude::*;

    use super::*;

    #[gtest]
    fn a_code_is_read_however_it_is_typed() {
        let code = WorkerCode::from_random([0, 1, 2, 3, 4, 5, 6, 255]);

        expect_that!(code.as_str(), eq("BCDF-6789"));
        for typed in ["BCDF-6789", "bcdf6789", " bcdf 6789 ", "BC-DF-67-89"] {
            expect_that!(WorkerCode::parse(typed), some(eq(&code)), "{typed}");
        }
        for typed in [
            "",
            "BCDF-678",
            "BCDF-67890",
            "ABCD-6789",
            "BCDF-6780",
            "6789-BCDF",
            "BCDÉ-6789",
        ] {
            expect_that!(WorkerCode::parse(typed), none(), "{typed}");
        }
    }

    #[gtest]
    fn a_worker_let_in_ends_when_idle_and_one_of_the_environment_at_its_date() {
        let at = |millis| Timestamp::from_millis(millis).expect("in range");
        let week = at(0).checked_add(IDLE_FOR).expect("in range");

        expect_that!(WorkerEnd::WhenIdle.has_come(at(1), week), eq(false));
        expect_that!(WorkerEnd::WhenIdle.has_come(at(0), week), eq(true));
        expect_that!(WorkerEnd::At(at(5)).has_come(at(4), at(4)), eq(false));
        expect_that!(WorkerEnd::At(at(5)).has_come(at(4), at(5)), eq(true));
    }
}
