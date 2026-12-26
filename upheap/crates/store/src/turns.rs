//! An item's turns. Each is its own row, so sending an item or taking it back never touches the item's version. Turns
//! are never deleted: a taken-back one keeps its row. An item has at most one open turn (`ended_at` is `NULL`), which
//! the service keeps.

use domain::run::PullRequestLink;
use domain::turn::{Ended, Goal, Reach, Redone, Turn, TurnEnd, TurnLine, TurnSource, Watch};
use domain::{HeapId, ItemId, TeamId, TurnId, UserId};
use sea_orm::{
    ActiveValue::Set, ColumnTrait, Condition, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
    QueryTrait, Select,
};
use std::collections::HashMap;

use crate::StoreError;
use crate::codes::{RowReader, id_to_db};
use crate::entities::{heaps, item_turns, items};
use crate::queries::{join, read_all, read_in, read_one, write_where};

const TABLE: &str = "item_turns";

/// Inserts a new turn.
pub async fn insert_turn(db: &impl ConnectionTrait, turn: &Turn) -> Result<(), StoreError> {
    item_turns::Entity::insert(to_row(turn))
        .exec_without_returning(db)
        .await?;
    Ok(())
}

/// The turn `id`, open or ended.
pub async fn find_turn(db: &impl ConnectionTrait, id: TurnId) -> Result<Option<Turn>, StoreError> {
    read_one(db, item_turns::Entity::find_by_id(id_to_db(id)), to_turn).await
}

/// The open turn of `item_id`, if it has one.
pub async fn find_open_turn(db: &impl ConnectionTrait, item_id: ItemId) -> Result<Option<Turn>, StoreError> {
    let query = item_turns::Entity::find()
        .filter(item_turns::Column::ItemId.eq(id_to_db(item_id)))
        .filter(item_turns::Column::EndedAt.is_null());
    read_one(db, query, to_turn).await
}

/// The latest turn of `item_id`, open or ended: the one opened last, ties broken by ID.
pub async fn find_latest_turn(db: &impl ConnectionTrait, item_id: ItemId) -> Result<Option<Turn>, StoreError> {
    let query = item_turns::Entity::find()
        .filter(item_turns::Column::ItemId.eq(id_to_db(item_id)))
        .order_by_desc(item_turns::Column::OpenedAt)
        .order_by_desc(item_turns::Column::Id);
    read_one(db, query, to_turn).await
}

/// Every turn of `item_id`, open or ended, newest first: by when it opened, ties broken by ID.
pub async fn list_turns_for_item(db: &impl ConnectionTrait, item_id: ItemId) -> Result<Vec<Turn>, StoreError> {
    let query = item_turns::Entity::find()
        .filter(item_turns::Column::ItemId.eq(id_to_db(item_id)))
        .order_by_desc(item_turns::Column::OpenedAt)
        .order_by_desc(item_turns::Column::Id);
    read_all(db, query, to_turn).await
}

/// Writes that `turn` was redone, if it ended as reached and isn't redone in the store. Returns whether it was:
/// `false` means someone redid it first, and nothing is written.
pub async fn mark_turn_redone(db: &impl ConnectionTrait, turn: &Turn) -> Result<bool, StoreError> {
    let Some(redone) = turn.redone else {
        return Ok(false);
    };
    let row = item_turns::ActiveModel {
        redone_at: Set(Some(redone.at.as_millis())),
        redone_by: Set(redone.by.map(id_to_db)),
        ..Default::default()
    };
    let not_redone = Condition::all()
        .add(item_turns::Column::Id.eq(id_to_db(turn.id)))
        .add(item_turns::Column::EndKind.eq(TurnEnd::Reached.code()))
        .add(item_turns::Column::RedoneAt.is_null());
    write_where(db, row, not_redone).await
}

/// The turns that have not ended.
fn open() -> Select<item_turns::Entity> {
    item_turns::Entity::find().filter(item_turns::Column::EndedAt.is_null())
}

fn on_items(turns: Select<item_turns::Entity>) -> Select<item_turns::Entity> {
    join(turns, items::Entity, item_turns::Column::ItemId, items::Column::Id)
}

/// The open turn of each of `item_ids` that has one, in one query per [`IN_LIST_CHUNK`] items. Items with none are
/// left out.
pub async fn list_open_turns(
    db: &impl ConnectionTrait,
    item_ids: &[ItemId],
) -> Result<HashMap<ItemId, Turn>, StoreError> {
    let turns = read_in(db, open(), item_turns::Column::ItemId, item_ids, to_turn).await?;
    Ok(turns.into_iter().map(|turn| (turn.item_id, turn)).collect())
}

/// Every open turn of the items of `heap_id`, ordered by when they opened. For archiving, which ends them all.
pub async fn list_open_turns_in_heap(db: &impl ConnectionTrait, heap_id: HeapId) -> Result<Vec<Turn>, StoreError> {
    let query = on_items(open()).filter(items::Column::HeapId.eq(id_to_db(heap_id)));
    let mut turns = read_all(db, query, to_turn).await?;
    turns.sort_by_key(|turn| (turn.opened_at, turn.id));
    Ok(turns)
}

/// Every open turn of the items of `heap_ids`, each with the heap of its item, in one query per [`IN_LIST_CHUNK`]
/// heaps. The order is the database's.
pub async fn list_open_turns_in_heaps(
    db: &impl ConnectionTrait,
    heap_ids: &[HeapId],
) -> Result<Vec<(HeapId, Turn)>, StoreError> {
    let query = on_items(open()).column_as(items::Column::HeapId, "heap_id");
    read_in(db, query, items::Column::HeapId, heap_ids, to_turn_in_heap).await
}

/// Every open turn `user_id` opened, each with the heap of its item, in the heaps of `team_id` or in any heap with
/// `None`. The order is the database's.
pub async fn list_open_turns_opened_by(
    db: &impl ConnectionTrait,
    user_id: UserId,
    team_id: Option<TeamId>,
) -> Result<Vec<(HeapId, Turn)>, StoreError> {
    let mut query = on_items(open())
        .filter(item_turns::Column::OpenedBy.eq(id_to_db(user_id)))
        .column_as(items::Column::HeapId, "heap_id");
    if let Some(team_id) = team_id {
        let in_team = heaps::Entity::find()
            .select_only()
            .column(heaps::Column::Id)
            .filter(heaps::Column::TeamId.eq(id_to_db(team_id)));
        query = query.filter(items::Column::HeapId.in_subquery(in_team.into_query()));
    }
    let rows = query.into_model::<TurnInHeap>().all(db).await?;
    rows.into_iter().map(to_turn_in_heap).collect()
}

/// A turn row with the heap of its item.
#[derive(sea_orm::FromQueryResult)]
struct TurnInHeap {
    #[sea_orm(nested)]
    turn: item_turns::Model,
    heap_id: String,
}

fn to_turn_in_heap(row: TurnInHeap) -> Result<(HeapId, Turn), StoreError> {
    let heap_id = RowReader::new(TABLE, &row.turn.id).id(&row.heap_id)?;
    Ok((heap_id, to_turn(row.turn)?))
}

/// Writes `row` to the turn `id` if it has not ended. Returns whether it had not.
async fn write_open(db: &impl ConnectionTrait, id: TurnId, row: item_turns::ActiveModel) -> Result<bool, StoreError> {
    let open = Condition::all()
        .add(item_turns::Column::Id.eq(id_to_db(id)))
        .add(item_turns::Column::EndedAt.is_null());
    write_where(db, row, open).await
}

/// Sets how many runs in a row the open turn `id` has failed. Returns whether the turn was open: `false` means it
/// ended first, and nothing is written.
pub async fn set_failed_runs(db: &impl ConnectionTrait, id: TurnId, failed_runs: u32) -> Result<bool, StoreError> {
    let row = item_turns::ActiveModel {
        failed_runs: Set(i32::try_from(failed_runs).unwrap_or(i32::MAX)),
        ..Default::default()
    };
    write_open(db, id, row).await
}

/// Sets, or with `None` clears, the watch of the open turn `id`. Returns whether the turn was open: `false` means it
/// ended first, and nothing is written.
pub async fn set_turn_watch(db: &impl ConnectionTrait, id: TurnId, watch: Option<&Watch>) -> Result<bool, StoreError> {
    let row = item_turns::ActiveModel {
        watch_url: Set(watch.map(|watch| watch.url.as_str().to_owned())),
        watch_since: Set(watch.map(|watch| watch.since.as_millis())),
        ..Default::default()
    };
    write_open(db, id, row).await
}

/// Writes how `turn` ended, if it is still open in the store. Returns whether it was: `false` means someone ended
/// it first, and nothing is written. An ended turn never changes again.
pub async fn end_turn(db: &impl ConnectionTrait, turn: &Turn) -> Result<bool, StoreError> {
    let Some(ended) = turn.ended else {
        return Ok(false);
    };
    let row = item_turns::ActiveModel {
        ended_at: Set(Some(ended.at.as_millis())),
        ended_by: Set(ended.by.map(id_to_db)),
        end_kind: Set(Some(ended.end.code().to_owned())),
        // A watch lives only as long as its open turn.
        watch_url: Set(None),
        watch_since: Set(None),
        ..Default::default()
    };
    write_open(db, turn.id, row).await
}

fn to_row(turn: &Turn) -> item_turns::ActiveModel {
    let ended = turn.ended;
    item_turns::ActiveModel {
        id: Set(id_to_db(turn.id)),
        send_id: Set(id_to_db(turn.send_id)),
        item_id: Set(id_to_db(turn.item_id)),
        reach: Set(turn.reach.code().to_owned()),
        goal: Set(turn.goal.code().to_owned()),
        line: Set(turn.line.as_ref().map(|line| line.as_str().to_owned())),
        opened_by: Set(turn.opened_by.map(id_to_db)),
        source: Set(turn.source.code().to_owned()),
        opened_at: Set(turn.opened_at.as_millis()),
        ended_at: Set(ended.map(|ended| ended.at.as_millis())),
        ended_by: Set(ended.and_then(|ended| ended.by).map(id_to_db)),
        end_kind: Set(ended.map(|ended| ended.end.code().to_owned())),
        redone_at: Set(turn.redone.map(|redone| redone.at.as_millis())),
        redone_by: Set(turn.redone.and_then(|redone| redone.by).map(id_to_db)),
        failed_runs: Set(i32::try_from(turn.failed_runs).unwrap_or(i32::MAX)),
        watch_url: Set(turn.watch.as_ref().map(|watch| watch.url.as_str().to_owned())),
        watch_since: Set(turn.watch.as_ref().map(|watch| watch.since.as_millis())),
    }
}

fn to_turn(row: item_turns::Model) -> Result<Turn, StoreError> {
    let read = RowReader::new(TABLE, &row.id);
    let reach = read.code("reach", &row.reach, Reach::from_code)?;
    let goal = read.code("goal", &row.goal, Goal::from_code)?;
    let source = read.code("source", &row.source, TurnSource::from_code)?;
    let line = read.optional_text(row.line.as_deref(), TurnLine::parse)?;
    let ended = match (row.ended_at, row.end_kind.as_deref()) {
        (None, None) => None,
        (Some(at), Some(kind)) => Some(Ended {
            end: read.code("end", kind, TurnEnd::from_code)?,
            at: read.timestamp(at)?,
            by: read.optional_id(row.ended_by.as_deref())?,
        }),
        _ => return Err(read.corrupt("ended_at and end_kind disagree".to_owned())),
    };
    let redone = match row.redone_at {
        None => None,
        Some(at) => Some(Redone {
            at: read.timestamp(at)?,
            by: read.optional_id(row.redone_by.as_deref())?,
        }),
    };
    let watch = match (row.watch_url.as_deref(), row.watch_since) {
        (None, None) => None,
        (Some(url), Some(since)) => Some(Watch {
            url: read.parsed(PullRequestLink::from_stored(url))?,
            since: read.timestamp(since)?,
        }),
        _ => return Err(read.corrupt("watch_url and watch_since disagree".to_owned())),
    };
    Ok(Turn {
        id: read.id(&row.id)?,
        send_id: read.id(&row.send_id)?,
        item_id: read.id(&row.item_id)?,
        reach,
        goal,
        line,
        opened_by: read.optional_id(row.opened_by.as_deref())?,
        source,
        opened_at: read.timestamp(row.opened_at)?,
        ended,
        redone,
        failed_runs: read.not_negative("failed_runs", row.failed_runs)?,
        watch,
    })
}
