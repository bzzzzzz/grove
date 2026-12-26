//! Placing an item by hand in its heap's list, and undoing it (`domain::ranking`, Placement).

use domain::audit::AuditAction;
use domain::heap::Heap;
use domain::item::{Item, ItemError, StateKind};
use domain::ranking::{CURRENT_FORMULA, ItemForRanking, PlaceSide, placement_for};
use domain::{ItemId, Timestamp, Version};
use store::DatabaseTransaction;

use crate::audit::diff_placed;
use crate::error::check_version;
use crate::item_writes::{commit_item_view, refuse_run};
use crate::items::{ItemView, ordered_tags};
use crate::{Principal, ServiceError, Services};

impl Services {
    /// Begins a write of the item's placement, which only the person may make, on an open item still at version
    /// `expected`.
    async fn begin_placing(
        &self,
        principal: Principal,
        item_id: ItemId,
        expected: Version,
    ) -> Result<(DatabaseTransaction, Item, Heap), ServiceError> {
        refuse_run(principal)?;
        let (txn, item, heap) = self.begin_item_write(principal, item_id).await?;
        check_version(item.version, expected)?;
        if item.is_closed() {
            return Err(ItemError::Closed { item_id }.into());
        }
        Ok((txn, item, heap))
    }

    /// Places the item right above or below `anchor`, another item of its heap that ranks, if the item is still at
    /// version `expected`. Its fields don't change: it gets a multiplier on its own score that puts it between the
    /// anchor and the item next to it, and keeps it until it is placed again or reset. The heap is ranked once, at
    /// `requested_as_of` as a list's is, with the item's own placement left out.
    ///
    /// Fails with [`PlaceError::ItemNotRanked`](domain::ranking::PlaceError::ItemNotRanked) when the item doesn't
    /// rank (a reminder to come), and with
    /// [`PlaceError::AnchorNotRanked`](domain::ranking::PlaceError::AnchorNotRanked) when the anchor
    /// isn't an item of the heap that ranks (a missing item, the item itself, another heap's, a closed one and a
    /// reminder to come alike), with [`PlaceError::OutOfRange`](domain::ranking::PlaceError::OutOfRange) when the
    /// multiplier would leave the range placements keep to, and with [`ItemError::Closed`] for a closed item. A run may not place items.
    pub async fn place_item(
        &self,
        principal: Principal,
        item_id: ItemId,
        anchor: ItemId,
        side: PlaceSide,
        requested_as_of: Option<Timestamp>,
        expected: Version,
    ) -> Result<ItemView, ServiceError> {
        let (txn, item, heap) = self.begin_placing(principal, item_id, expected).await?;

        let now = self.now();
        let as_of = self.effective_as_of(requested_as_of, now);
        let ranked: Vec<Item> = store::items::list_items_in_states(&txn, heap.id, &StateKind::OPEN)
            .await?
            .into_iter()
            .filter(|open| !open.is_to_come(now))
            .collect();
        let tags = store::tags::list_tags(&txn, heap.id).await?;
        let inputs: Vec<ItemForRanking<'_>> = ranked.iter().map(ItemForRanking::from).collect();
        let placement = placement_for(
            CURRENT_FORMULA,
            &heap.policy,
            &ordered_tags(&heap.tag_order, &tags),
            &inputs,
            &ItemForRanking::from(&item),
            anchor,
            side,
            as_of,
        )?;

        let placed = Item {
            placement: Some(placement),
            ..item.clone()
        };
        let saved = self.save_placement(&txn, &heap, principal, &item, placed, now).await?;
        let view = commit_item_view(txn, &heap, principal, saved, now).await?;

        tracing::info!(
            heap_id = %heap.id,
            item_id = %item_id,
            anchor_id = %anchor,
            above = side == PlaceSide::Above,
            user_id = %principal.user_id,
            "item placed"
        );
        Ok(view)
    }

    /// Clears the item's placement, so it ranks by its fields again, if it is still at version `expected`.
    ///
    /// Resetting an item that isn't placed succeeds, after the version check, without an entry. Fails with
    /// [`ItemError::Closed`] for a closed item. A run may not reset placements.
    pub async fn reset_placement(
        &self,
        principal: Principal,
        item_id: ItemId,
        expected: Version,
    ) -> Result<ItemView, ServiceError> {
        let (txn, item, heap) = self.begin_placing(principal, item_id, expected).await?;

        let now = self.now();
        let saved = if item.placement.is_some() {
            let reset = Item {
                placement: None,
                ..item.clone()
            };
            self.save_placement(&txn, &heap, principal, &item, reset, now).await?
        } else {
            item
        };
        let view = commit_item_view(txn, &heap, principal, saved, now).await?;

        tracing::info!(
            heap_id = %heap.id,
            item_id = %item_id,
            user_id = %principal.user_id,
            "item placement reset"
        );
        Ok(view)
    }

    /// Writes `after`, which differs from `before`, the item as it was read at its version, in its placement, with its `item_placed` entry.
    async fn save_placement(
        &self,
        txn: &store::DatabaseTransaction,
        heap: &domain::heap::Heap,
        principal: Principal,
        before: &Item,
        after: Item,
        now: Timestamp,
    ) -> Result<Item, ServiceError> {
        let expected = before.version;
        let saved = store::items::update_item(txn, &after, expected, now)
            .await?
            .ok_or(ServiceError::written_since(expected))?;
        self.record_item(
            txn,
            heap,
            principal,
            AuditAction::ItemPlaced,
            saved.id,
            diff_placed(before.placement, saved.placement),
            now,
        )
        .await?;
        Ok(saved)
    }
}
