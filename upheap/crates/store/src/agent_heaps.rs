//! The heaps a person's agent takes work from. A heap taken out keeps its row with `removed_at` set, and adding it
//! again clears that; rows are never deleted and outlive a team membership.

use domain::{HeapId, Timestamp, UserId};
use sea_orm::{ActiveValue::Set, ColumnTrait, Condition, ConnectionTrait, EntityTrait, QueryFilter};

use crate::StoreError;
use crate::codes::{RowReader, id_to_db};
use crate::entities::agent_heaps::{self, Column};
use crate::queries::{SetColumns, put_in_set, take_out_of_set};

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
    let row = agent_heaps::ActiveModel {
        user_id: Set(id_to_db(user_id)),
        heap_id: Set(id_to_db(heap_id)),
        added_at: Set(now.as_millis()),
        removed_at: Set(None),
    };
    let columns = SetColumns {
        added_at: Column::AddedAt,
        removed_at: Column::RemovedAt,
    };
    put_in_set(db, member(user_id, heap_id), columns, row, now).await
}

/// Takes `heap_id` out of `user_id`'s set at `now`. Returns whether it changed: false when it wasn't in.
pub async fn remove_agent_heap(
    db: &impl ConnectionTrait,
    user_id: UserId,
    heap_id: HeapId,
    now: Timestamp,
) -> Result<bool, StoreError> {
    take_out_of_set::<agent_heaps::Entity>(db, member(user_id, heap_id), Column::RemovedAt, now).await
}

/// The row of `heap_id` in `user_id`'s set.
fn member(user_id: UserId, heap_id: HeapId) -> Condition {
    Condition::all()
        .add(Column::UserId.eq(id_to_db(user_id)))
        .add(Column::HeapId.eq(id_to_db(heap_id)))
}
