//! Comment use cases: adding a comment to an item.
//!
//! A comment write never changes the item's version, and an item write never changes a comment, so adding one
//! doesn't conflict with someone editing the item (architecture.md, Data model). It answers with the whole item, so
//! a client re-renders from one response.

use domain::audit::AuditAction;
use domain::comment::{Comment, CommentBody, number_comment};
use domain::heap::Heap;
use domain::item::Item;
use domain::{CommentId, ItemId, Timestamp};
use store::ConnectionTrait;

use crate::audit::describe_new_comment;
use crate::item_writes::commit_item_view;
use crate::items::ItemView;
use crate::{Principal, ServiceError, Services};

impl Services {
    /// Adds a comment to an item, open or closed, in a run also to another than its own. The new comment is the one with the highest number in the
    /// returned item. The item's version and `updated_at` don't change.
    ///
    /// Fails with [`CommentError::TooMany`](domain::comment::CommentError::TooMany) when the item has
    /// [`MAX_COMMENTS`](domain::comment::MAX_COMMENTS) already.
    pub async fn add_comment(
        &self,
        principal: Principal,
        item_id: ItemId,
        body: CommentBody,
    ) -> Result<ItemView, ServiceError> {
        let (txn, item, heap) = self.begin_item_write_in_run(principal, item_id).await?;
        self.check_run_comment(&txn, principal, item_id, self.now()).await?;
        let now = self.now();
        let comment = self.write_comment(&txn, &heap, principal, &item, body, now).await?;
        let view = commit_item_view(txn, &heap, principal, item, now).await?;

        tracing::info!(
            heap_id = %heap.id,
            item_id = %item_id,
            comment = comment.number.get(),
            user_id = %principal.user_id,
            "comment added"
        );
        Ok(view)
    }

    /// Numbers and inserts a comment on `item` by the caller, with its audit entry.
    pub(crate) async fn write_comment(
        &self,
        txn: &impl ConnectionTrait,
        heap: &Heap,
        principal: Principal,
        item: &Item,
        body: CommentBody,
        now: Timestamp,
    ) -> Result<Comment, ServiceError> {
        let comments = store::comments::list_comments(txn, item.id).await?;
        let number = number_comment(&comments)?;
        let comment = Comment::new(
            CommentId::from_uuid(self.new_id(now)),
            item.id,
            number,
            body,
            principal.user_id,
            now,
        )
        .written_in(principal.run);
        store::comments::insert_comment(txn, &comment).await?;
        self.record_item(
            txn,
            heap,
            principal,
            AuditAction::CommentAdded,
            item.id,
            describe_new_comment(&comment),
            now,
        )
        .await?;
        Ok(comment)
    }
}
