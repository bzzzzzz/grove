//! An item's comments. Each is its own row, written once and never changed, so adding one never touches the item's
//! version. Comments are never deleted.

use domain::comment::{Comment, CommentBody, CommentNumber};
use domain::{ItemId, RunId};
use sea_orm::{ActiveValue::Set, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder};

use crate::StoreError;
use crate::codes::{RowReader, id_to_db, number_to_db};
use crate::entities::item_comments;
use crate::queries::read_all;

const TABLE: &str = "item_comments";

/// Inserts a new comment.
pub async fn insert_comment(db: &impl ConnectionTrait, comment: &Comment) -> Result<(), StoreError> {
    item_comments::Entity::insert(to_row(comment)?)
        .exec_without_returning(db)
        .await?;
    Ok(())
}

/// The comments of `item_id` in number order.
pub async fn list_comments(db: &impl ConnectionTrait, item_id: ItemId) -> Result<Vec<Comment>, StoreError> {
    let query = item_comments::Entity::find()
        .filter(item_comments::Column::ItemId.eq(id_to_db(item_id)))
        .order_by_asc(item_comments::Column::Number);
    read_all(db, query, to_comment).await
}

/// The items that `run_id` has commented on, each once.
pub async fn list_items_commented_in_run(db: &impl ConnectionTrait, run_id: RunId) -> Result<Vec<ItemId>, StoreError> {
    let query = item_comments::Entity::find()
        .filter(item_comments::Column::RunId.eq(id_to_db(run_id)))
        .order_by_asc(item_comments::Column::ItemId);
    let mut items: Vec<ItemId> = read_all(db, query, to_comment)
        .await?
        .into_iter()
        .map(|comment| comment.item_id)
        .collect();
    items.dedup();
    Ok(items)
}

fn to_row(comment: &Comment) -> Result<item_comments::ActiveModel, StoreError> {
    let id = id_to_db(comment.id);
    let number = number_to_db(comment.number.get(), "number", TABLE, &id)?;
    Ok(item_comments::ActiveModel {
        id: Set(id),
        item_id: Set(id_to_db(comment.item_id)),
        number: Set(number),
        body: Set(comment.body.as_str().to_owned()),
        created_by: Set(id_to_db(comment.created_by)),
        created_at: Set(comment.created_at.as_millis()),
        run_id: Set(comment.run_id.map(id_to_db)),
    })
}

fn to_comment(row: item_comments::Model) -> Result<Comment, StoreError> {
    let read = RowReader::new(TABLE, &row.id);
    let number = read.positive("number", row.number, CommentNumber::new)?;
    Ok(Comment {
        id: read.id(&row.id)?,
        item_id: read.id(&row.item_id)?,
        number,
        body: CommentBody::from_stored(row.body),
        created_by: read.id(&row.created_by)?,
        created_at: read.timestamp(row.created_at)?,
        run_id: read.optional_id(row.run_id.as_deref())?,
    })
}
