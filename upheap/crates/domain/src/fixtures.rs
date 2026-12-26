//! What the tests of this crate start from.

use std::collections::BTreeSet;

use uuid::Uuid;

use crate::handle::ItemKey;
use crate::item::{Item, Kind, Need, NewItem, Title};
use crate::{HeapId, ItemId, Timestamp, UserId};

/// The fields of a note with a title alone.
pub fn new_note(title: &str) -> NewItem {
    NewItem {
        kind: Kind::Note,
        title: Title::parse(title).expect("valid"),
        description: None,
        need: Need::Expected,
        effort: None,
        impact: None,
        due: None,
        arrives_at: None,
        tags: BTreeSet::new(),
        origin: None,
        blocked_by: None,
    }
}

/// Item 3 of `fields`, in heap 2, added by user 10.
pub fn item_of(fields: NewItem) -> Item {
    Item::new(
        ItemId::from_uuid(Uuid::from_u128(3)),
        HeapId::from_uuid(Uuid::from_u128(2)),
        ItemKey::parse("k3x9a").expect("valid"),
        fields,
        UserId::from_uuid(Uuid::from_u128(10)),
        Timestamp::EPOCH,
    )
}
