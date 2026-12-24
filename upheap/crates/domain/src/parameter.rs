//! Custom parameters: per-heap fields such as "Customer" or "Area", each with an ordered list of options. The order
//! of the options is their priority within the parameter, and the parameter's weight is its influence on the
//! ranking next to age, deadline and value (product.md, Custom parameters).
//!
//! Nothing writes parameters any more: they are read from the store and ranked with, and an item keeps the value it
//! has for each. An archived option names the option that replaced it, so a value can always be followed to an
//! option in use.

use std::collections::BTreeSet;

use crate::text::parse_name;
use crate::validation::{Field, ValidationError};
use crate::{HeapId, OptionId, ParameterId, TagId, TeamId, Timestamp, Version};

/// A parameter name: trimmed, 1 to 50 characters. Unique among the parameters in use of a heap and its team,
/// ignoring case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParameterName(String);

impl ParameterName {
    pub const MAX_CHARS: usize = 50;

    pub fn parse(raw: &str) -> Result<Self, ValidationError> {
        parse_name(raw, Field::Name, Self::MAX_CHARS).map(Self)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The form uniqueness is checked on: lowercase, so "Customer" and "customer" are the same parameter.
    pub fn to_key(&self) -> String {
        self.0.to_lowercase()
    }
}

/// An option label: trimmed, 1 to 50 characters. Unique among a parameter's options in use, ignoring case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionLabel(String);

impl OptionLabel {
    pub const MAX_CHARS: usize = 50;

    pub fn parse(raw: &str) -> Result<Self, ValidationError> {
        parse_name(raw, Field::Label, Self::MAX_CHARS).map(Self)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The form labels are compared on: lowercase, so "High" and "high" are the same option.
    pub fn to_key(&self) -> String {
        self.0.to_lowercase()
    }
}

/// A ranking factor's weight: a parameter's or one of the heap's own. It is the factor's influence on the ranking,
/// relative to the other weights. `0` turns it off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weight(u16);

impl Weight {
    pub const MAX: u16 = 100;
    /// The weight of a new parameter, the same as the heap's default weights.
    pub const DEFAULT: Self = Self(10);
    /// A weight that turns its factor off.
    pub const OFF: Self = Self(0);

    /// Takes any integer, so a negative or huge weight from a request is refused as out of range.
    pub fn parse(raw: i64) -> Result<Self, ValidationError> {
        u16::try_from(raw)
            .ok()
            .filter(|w| *w <= Self::MAX)
            .map(Self)
            .ok_or(ValidationError::WeightOutOfRange { max: Self::MAX })
    }

    pub const fn get(self) -> u16 {
        self.0
    }
}

/// An option in use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParameterOption {
    pub id: OptionId,
    pub label: OptionLabel,
}

/// An archived option. Open items that had it now have `replaced_by`; closed items keep it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchivedOption {
    pub id: OptionId,
    pub label: OptionLabel,
    pub archived_at: Timestamp,
    /// The option open items switched to. It may have been archived since, with a replacement of its own.
    pub replaced_by: OptionId,
}

/// Who owns a parameter: one heap, or a whole team, whose heaps each choose whether to use it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParameterOwner {
    Heap(HeapId),
    Team(TeamId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parameter {
    pub id: ParameterId,
    pub owner: ParameterOwner,
    pub name: ParameterName,
    /// A heap parameter's weight. A team parameter read for a heap carries that heap's weight for it.
    pub weight: Weight,
    /// The options in use, highest priority first.
    pub options: Vec<ParameterOption>,
    /// Archived options, in the order they were archived.
    pub archived_options: Vec<ArchivedOption>,
    /// The tags whose items the parameter is suggested for: the owner's links. A team parameter's are its team links.
    pub tags: BTreeSet<TagId>,
    /// For a team parameter as a heap sees it, the heap's own links; empty otherwise.
    pub heap_tags: BTreeSet<TagId>,
    pub created_at: Timestamp,
    /// `None` while the parameter is in use.
    pub archived_at: Option<Timestamp>,
    pub version: Version,
}

/// An item's value for a parameter, resolved to an option in use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedValue<'a> {
    pub option: &'a ParameterOption,
    /// 0 for the highest-priority option.
    pub rank: usize,
}

impl Parameter {
    pub const fn is_archived(&self) -> bool {
        self.archived_at.is_some()
    }

    /// Whether the team owns the parameter.
    pub const fn is_team_owned(&self) -> bool {
        matches!(self.owner, ParameterOwner::Team(_))
    }

    /// The label of `option_id`, in use or archived, with whether it is archived.
    pub fn find_option(&self, option_id: OptionId) -> Option<(&OptionLabel, bool)> {
        if let Some(option) = self.options.iter().find(|o| o.id == option_id) {
            return Some((&option.label, false));
        }
        self.archived_options
            .iter()
            .find(|o| o.id == option_id)
            .map(|o| (&o.label, true))
    }

    /// `option_id` as an option in use: itself, or the replacement it was archived with, followed until one is in
    /// use. `None` when it isn't an option of this parameter.
    pub fn resolve(&self, option_id: OptionId) -> Option<ResolvedValue<'_>> {
        let mut current = option_id;
        // Each archived option is followed at most once, so a loop in stored data can't hang.
        for _ in 0..=self.archived_options.len() {
            if let Some(rank) = self.options.iter().position(|o| o.id == current) {
                return Some(ResolvedValue {
                    option: &self.options[rank],
                    rank,
                });
            }
            current = self.archived_options.iter().find(|o| o.id == current)?.replaced_by;
        }
        None
    }
}

#[cfg(test)]
impl Parameter {
    /// A parameter in use of the nil heap, with `options` in use, for tests.
    pub(crate) fn sample(id: ParameterId, name: &str, weight: Weight, options: Vec<ParameterOption>) -> Self {
        Self {
            id,
            owner: ParameterOwner::Heap(HeapId::from_uuid(uuid::Uuid::nil())),
            name: ParameterName::parse(name).expect("valid"),
            weight,
            options,
            archived_options: Vec::new(),
            tags: BTreeSet::new(),
            heap_tags: BTreeSet::new(),
            created_at: Timestamp::EPOCH,
            archived_at: None,
            version: Version::INITIAL,
        }
    }
}

#[cfg(test)]
mod tests {
    use googletest::prelude::*;
    use uuid::Uuid;

    use super::*;

    fn option(n: u128, label: &str) -> ParameterOption {
        ParameterOption {
            id: OptionId::from_uuid(Uuid::from_u128(n)),
            label: OptionLabel::parse(label).expect("valid"),
        }
    }

    #[gtest]
    fn weights_above_the_maximum_are_refused() {
        expect_that!(Weight::parse(101), err(anything()));
        expect_that!(Weight::parse(100), ok(anything()));
    }

    #[gtest]
    fn values_follow_replacements_to_an_option_in_use() {
        let mut parameter = Parameter::sample(
            ParameterId::from_uuid(Uuid::from_u128(1)),
            "Customer",
            Weight::DEFAULT,
            vec![option(11, "Pro"), option(12, "Free")],
        );
        parameter.archived_options.push(ArchivedOption {
            id: OptionId::from_uuid(Uuid::from_u128(13)),
            label: OptionLabel::parse("Trial").expect("valid"),
            archived_at: Timestamp::EPOCH,
            replaced_by: OptionId::from_uuid(Uuid::from_u128(12)),
        });

        let resolved = parameter.resolve(OptionId::from_uuid(Uuid::from_u128(13)));

        expect_that!(resolved.map(|value| value.rank), some(eq(1)));
        expect_that!(parameter.resolve(OptionId::from_uuid(Uuid::from_u128(99))), none());
    }
}
