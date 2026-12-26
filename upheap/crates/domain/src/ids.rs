//! Typed IDs, so arguments of different kinds can't be swapped, coded enums, whose values have stable codes, and
//! numbers counted from 1. Generating new IDs is the caller's job.

use std::fmt;

use uuid::Uuid;

macro_rules! id_type {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(Uuid);

        impl $name {
            pub const fn from_uuid(uuid: Uuid) -> Self {
                Self(uuid)
            }

            pub const fn as_uuid(&self) -> &Uuid {
                &self.0
            }
        }

        impl From<Uuid> for $name {
            fn from(uuid: Uuid) -> Self {
                Self(uuid)
            }
        }

        impl From<$name> for Uuid {
            fn from(id: $name) -> Self {
                id.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
    };
}

/// Declares an enum whose values have a stable code, with `ALL`, `code` and `from_code`.
///
/// Each variant is written once, beside its code, so `ALL` can't leave one out: a `match` can't check a list, and a
/// variant missing from a hand-written `ALL` compiles, then `from_code` answers `None` for a code that is stored.
/// Codes are written out, never derived from the variant names, because they are stored for good and renaming a
/// variant must not change one. The caller writes the derives, which the macro leaves as they are.
macro_rules! coded_enum {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $( $(#[$vmeta:meta])* $variant:ident = $code:literal ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        $vis enum $name {
            $( $(#[$vmeta])* $variant, )+
        }

        impl $name {
            /// Every value, in the order they are declared.
            pub const ALL: [Self; [$(Self::$variant),+].len()] = [$(Self::$variant),+];

            /// The value's stable code, as it is stored or sent. Never renamed.
            pub const fn code(self) -> &'static str {
                match self {
                    $( Self::$variant => $code, )+
                }
            }

            /// The value whose code is `code`, or `None` for a code no version of the application wrote.
            pub fn from_code(code: &str) -> Option<Self> {
                Self::ALL.into_iter().find(|value| value.code() == code)
            }
        }
    };
}
pub(crate) use coded_enum;

/// Declares a number that is given when a row is added, never changes or repeats, and starts at 1.
macro_rules! number_type {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(u32);

        impl $name {
            pub const FIRST: Self = Self(1);

            /// `None` for zero.
            pub const fn new(value: u32) -> Option<Self> {
                if value == 0 { None } else { Some(Self(value)) }
            }

            /// A positive integer written in digits, as in a path or on a command line. `None` for anything else, a
            /// sign and a leading zero included.
            pub fn parse(raw: &str) -> Option<Self> {
                crate::text::parse_positive(raw).and_then(Self::new)
            }

            pub const fn get(self) -> u32 {
                self.0
            }

            /// The number after the highest of `existing`, or the first when there are none, so numbers are never
            /// reused. Saturates instead of wrapping, which nothing real reaches.
            pub fn after(existing: impl IntoIterator<Item = Self>) -> Self {
                existing
                    .into_iter()
                    .max()
                    .map_or(Self::FIRST, |highest| Self(highest.0.saturating_add(1)))
            }
        }

        impl From<std::num::NonZeroU32> for $name {
            fn from(value: std::num::NonZeroU32) -> Self {
                Self(value.get())
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(f)
            }
        }
    };
}
pub(crate) use number_type;

id_type!(UserId);
id_type!(TeamId);
id_type!(HeapId);
id_type!(ItemId);
id_type!(StepId);
id_type!(QuestionId);
id_type!(CommentId);
id_type!(DocumentId);
id_type!(DocumentVersionId);
id_type!(DocumentCommentId);
id_type!(TurnId);
id_type!(RunId);
id_type!(AgentId);
id_type!(TagId);
id_type!(
    /// A change to a heap that an agent suggests (`domain::suggestion`).
    SuggestionId
);
id_type!(
    /// A personal token (`domain::personal_token`).
    PersonalTokenId
);

#[cfg(test)]
mod tests {
    use googletest::prelude::*;

    use crate::audit::{AuditAction, AuditField, EntityType};
    use crate::item::{Kind, Need, Size, Stage, StateKind};
    use crate::list_view::{BlockedLayout, ChildrenMode, RemindersMode, StateMode};
    use crate::question::{QuestionKind, QuestionState};
    use crate::run::{RunEnd, RunReached};
    use crate::step::StepState;
    use crate::tag::TagColor;
    use crate::turn::{Goal, Reach, TakeBackWhy, TurnEnd, TurnSource};
    use crate::user::ItemOpening;

    /// Pins an enum's codes, written out here, in order: a new variant, a changed code or a reorder fails. Every
    /// value must also read back from its code.
    macro_rules! pinned {
        ($enum:ident, [$($code:literal),+ $(,)?]) => {
            expect_that!($enum::ALL.map($enum::code), eq([$($code),+]));
            for value in $enum::ALL {
                expect_that!($enum::from_code(value.code()), some(eq(value)));
            }
        };
    }

    #[gtest]
    fn every_code_is_pinned() {
        pinned!(
            AuditAction,
            [
                "user_registered",
                "user_updated",
                "team_created",
                "team_updated",
                "heap_created",
                "heap_updated",
                "heap_context_updated",
                "heap_archived",
                "heap_unarchived",
                "heap_parent_changed",
                "heap_change_suggested",
                "heap_suggestion_dismissed",
                "heap_priority_changed",
                "default_heap_changed",
                "item_opening_changed",
                "agent_heap_added",
                "agent_heap_removed",
                "agent_removed",
                "item_created",
                "item_updated",
                "item_moved",
                "item_placed",
                "step_added",
                "step_updated",
                "question_asked",
                "question_answered",
                "reply_changed",
                "question_withdrawn",
                "comment_added",
                "document_published",
                "document_comment_added",
                "turn_opened",
                "turn_taken_back",
                "turn_reached",
                "turn_handed_back",
                "turn_watching",
                "turn_retried",
                "turn_redone",
                "tag_created",
                "tag_updated",
                "tag_merged",
            ]
        );
        pinned!(
            AuditField,
            [
                "step",
                "step_title",
                "step_context",
                "step_state",
                "step_place",
                "question",
                "question_kind",
                "question_text",
                "question_details",
                "question_choices",
                "question_many",
                "question_step",
                "comment",
                "comment_text",
                "document",
                "document_version",
                "reply",
                "reply_comment",
                "reach",
                "goal",
                "line",
                "source",
                "why",
                "how",
                "reason",
                "blocker_done",
                "title",
                "heap",
                "item_title",
                "key",
                "placement",
                "kind",
                "stage",
                "name",
                "display_name",
                "description",
                "color",
                "context",
                "links",
                "state",
                "blocked_by",
                "origin",
                "blocked_reason",
                "need",
                "effort",
                "impact",
                "due",
                "tags",
                "need_weight",
                "age_weight",
                "deadline_weight",
                "value_weight",
                "tags_weight",
                "tag_order",
                "agents_prepare",
                "heap_id",
                "priority",
                "question_link",
                "question_piece",
                "question_round",
                "slug",
                "username",
                "archived_at",
                "merged",
                "url",
                "parent",
                "archived_with",
                "agent",
                "item_opening"
            ]
        );
        pinned!(EntityType, ["user", "team", "heap", "item", "tag"]);
        pinned!(Size, ["s", "m", "l", "xl"]);
        pinned!(Need, ["idea", "nice_to_have", "expected", "critical"]);
        pinned!(Kind, ["note", "task", "reminder"]);
        pinned!(Stage, ["as_written", "with_context", "defined"]);
        pinned!(
            StateKind,
            ["open", "in_progress", "blocked", "done", "wont_do", "became"]
        );
        pinned!(
            QuestionKind,
            ["question", "request", "review", "document_review", "done_proposal"]
        );
        pinned!(QuestionState, ["open", "answered", "withdrawn"]);
        pinned!(StateMode, ["pinned", "shown", "hidden"]);
        pinned!(BlockedLayout, ["grouped", "mixed"]);
        pinned!(RemindersMode, ["hidden", "shown"]);
        pinned!(ChildrenMode, ["off", "direct"]);
        pinned!(
            RunEnd,
            [
                "reached",
                "asked",
                "failed",
                "taken_back",
                "handed_back",
                "limited",
                "watching"
            ]
        );
        pinned!(RunReached, ["with_context", "defined", "became"]);
        pinned!(Reach, ["one", "all_the_way"]);
        pinned!(Goal, ["with_context", "defined", "done"]);
        pinned!(TurnSource, ["go_ahead", "prepare"]);
        pinned!(TurnEnd, ["taken_back", "reached", "handed_back"]);
        pinned!(
            TakeBackWhy,
            [
                "take_back",
                "started",
                "closed",
                "heap_archived",
                "moved",
                "agent_heap_removed",
                "goal_met",
                "handed_back"
            ]
        );
        pinned!(StepState, ["open", "ticked", "dropped"]);
        pinned!(ItemOpening, ["pane", "full_screen"]);
        pinned!(
            TagColor,
            ["blue", "sky", "teal", "green", "lime", "rose", "pink", "grey"]
        );

        expect_that!(Size::from_code("unknown"), none());
    }
}
