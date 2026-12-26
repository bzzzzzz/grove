//! The heaps a person's agent takes work from. A heap taken out keeps its row with `removed_at` set, and adding it
//! again clears that; rows are never deleted and outlive a team membership.

use domain::{HeapId, Timestamp, UserId};
use sea_orm::{ActiveValue::Set, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter};

use crate::StoreError;
use crate::codes::{RowReader, id_to_db};
use crate::entities::agent_heaps::{self, Column};

const TABLE: &str = "agent_heaps";

/// The heaps in `user_id`'s set, of any team, the person's current teams or not. The order is not defined.
///
/// Reads them all at once: bounded by the heaps a person can see, tens at most.
pub async fn list_agent_heaps(db: &impl ConnectionTrait, user_id: UserId) -> Result<Vec<HeapId>, StoreError> {
    let query = agent_heaps::Entity::find()
        .filter(Column::UserId.eq(id_to_db(user_id)))
        .filter(Column::RemovedAt.is_null());
    query
        .all(db)
        .await?
        .into_iter()
        .map(|row| RowReader::new(TABLE, &row.heap_id).id(&row.heap_id))
        .collect()
}

/// Puts `heap_id` in `user_id`'s set at `now`. Returns whether it changed: false when it was already in.
pub async fn add_agent_heap(
    db: &impl ConnectionTrait,
    user_id: UserId,
    heap_id: HeapId,
    now: Timestamp,
) -> Result<bool, StoreError> {
    let (user, heap) = (id_to_db(user_id), id_to_db(heap_id));
    let stored = agent_heaps::Entity::find_by_id((user.clone(), heap.clone()))
        .one(db)
        .await?;
    match stored {
        Some(row) if row.removed_at.is_none() => Ok(false),
        Some(_) => {
            agent_heaps::Entity::update_many()
                .col_expr(Column::AddedAt, now.as_millis().into())
                .col_expr(Column::RemovedAt, sea_orm::sea_query::Expr::value(None::<i64>))
                .filter(Column::UserId.eq(user))
                .filter(Column::HeapId.eq(heap))
                .exec(db)
                .await?;
            Ok(true)
        }
        None => {
            let row = agent_heaps::ActiveModel {
                user_id: Set(user),
                heap_id: Set(heap),
                added_at: Set(now.as_millis()),
                removed_at: Set(None),
            };
            agent_heaps::Entity::insert(row).exec_without_returning(db).await?;
            Ok(true)
        }
    }
}

/// Takes `heap_id` out of `user_id`'s set at `now`. Returns whether it changed: false when it wasn't in.
pub async fn remove_agent_heap(
    db: &impl ConnectionTrait,
    user_id: UserId,
    heap_id: HeapId,
    now: Timestamp,
) -> Result<bool, StoreError> {
    let result = agent_heaps::Entity::update_many()
        .col_expr(Column::RemovedAt, now.as_millis().into())
        .filter(Column::UserId.eq(id_to_db(user_id)))
        .filter(Column::HeapId.eq(id_to_db(heap_id)))
        .filter(Column::RemovedAt.is_null())
        .exec(db)
        .await?;
    Ok(result.rows_affected == 1)
}
