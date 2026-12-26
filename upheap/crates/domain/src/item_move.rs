//! Moving an item to another heap of its team: which of its tags the target heap has too.
//!
//! A heap's tags belong to that heap, so an item that moves keeps only those that the target heap has under the same
//! name, ignoring case (a team's tag is in both heaps' tags and carries over as itself). The rest is dropped, and the
//! caller records what was dropped (product.md, Items).

use std::collections::BTreeSet;

use crate::TagId;
use crate::tag::Tag;

/// What an item carries to the heap it moves to, and how many tags it leaves behind.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CarriedOver {
    /// The target heap's tags that match the item's tags by name.
    pub tags: BTreeSet<TagId>,
    /// How many of the item's tags the target heap has no tag of the same name for.
    pub tags_dropped: usize,
}

/// What an item with `tags` takes from a heap with the tags `source` to one with the tags `target`.
pub fn carry_over(tags: &BTreeSet<TagId>, source: &[Tag], target: &[Tag]) -> CarriedOver {
    let mut carried = CarriedOver::default();
    for tag_id in tags {
        let matching = source
            .iter()
            .find(|tag| tag.id == *tag_id)
            .and_then(|tag| target.iter().find(|other| other.name.to_key() == tag.name.to_key()));
        match matching {
            Some(target) => {
                carried.tags.insert(target.id);
            }
            None => carried.tags_dropped += 1,
        }
    }
    carried
}

#[cfg(test)]
mod tests {
    use googletest::prelude::*;
    use uuid::Uuid;

    use super::*;
    use crate::tag::{NewTag, TagColor, TagName, TagOwner};
    use crate::{HeapId, Timestamp};

    fn tag(n: u128, name: &str) -> Tag {
        Tag::new(
            TagId::from_uuid(Uuid::from_u128(n)),
            TagOwner::Heap(HeapId::from_uuid(Uuid::nil())),
            NewTag {
                name: TagName::parse(name).expect("valid"),
                description: None,
                color: None,
            },
            TagColor::Blue,
            Timestamp::EPOCH,
        )
    }

    fn tag_id(n: u128) -> TagId {
        TagId::from_uuid(Uuid::from_u128(n))
    }

    #[gtest]
    fn tags_match_by_name_ignoring_case_and_the_rest_are_dropped() {
        let source = [tag(1, "Infra"), tag(2, "later")];
        let target = [tag(11, "infra"), tag(12, "other")];

        let carried = carry_over(&BTreeSet::from([tag_id(1), tag_id(2)]), &source, &target);

        expect_that!(carried.tags, elements_are![eq(&tag_id(11))]);
        expect_that!(carried.tags_dropped, eq(1));
    }
}
