//! A task's steps. Each is its own row with its own version, so writing one never touches the item's version.
//! Steps are never deleted: a dropped step keeps its row.

use std::collections::HashMap;

use domain::item::{ItemSummary, Title};
use domain::step::{Step, StepNumber, StepProgress, StepState};
use domain::text::Context;
use domain::{ItemId, StepId, Version};
use sea_orm::{
    ActiveValue::Set,
    ColumnTrait, Condition, ConnectionTrait, EntityTrait, FromQueryResult, QueryFilter, QueryOrder, QuerySelect,
    sea_query::{Expr, ExprTrait},
};

use crate::StoreError;
use crate::codes::{RowReader, id_to_db, number_to_db, version_to_db};
use crate::entities::item_steps;
use crate::queries::{read_all, read_in, write_where};

const TABLE: &str = "item_steps";

/// Inserts a new step. The caller has made room for its position with [`shift_positions_after`].
pub async fn insert_step(db: &impl ConnectionTrait, step: &Step) -> Result<(), StoreError> {
    item_steps::Entity::insert(to_row(step)?)
        .exec_without_returning(db)
        .await?;
    Ok(())
}

/// Moves every step of `item_id` placed after `position` one place down, to make room right after `position`.
pub async fn shift_positions_after(
    db: &impl ConnectionTrait,
    item_id: ItemId,
    position: u32,
) -> Result<(), StoreError> {
    item_steps::Entity::update_many()
        .col_expr(
            item_steps::Column::Position,
            Expr::col(item_steps::Column::Position).add(1),
        )
        .filter(item_steps::Column::ItemId.eq(id_to_db(item_id)))
        .filter(item_steps::Column::Position.gt(position_to_db(position, item_id)?))
        .exec(db)
        .await?;
    Ok(())
}

/// Sets the position of step `id`, leaving its version: like [`shift_positions_after`], it moves a step that
/// another step's move displaced, and nothing about the step itself changed.
pub async fn set_position(
    db: &impl ConnectionTrait,
    item_id: ItemId,
    id: StepId,
    position: u32,
) -> Result<(), StoreError> {
    let row = item_steps::ActiveModel {
        position: Set(position_to_db(position, item_id)?),
        ..Default::default()
    };
    write_where(db, row, Condition::all().add(item_steps::Column::Id.eq(id_to_db(id)))).await?;
    Ok(())
}

/// The steps of `item_id` in position order.
pub async fn list_steps(db: &impl ConnectionTrait, item_id: ItemId) -> Result<Vec<Step>, StoreError> {
    let query = item_steps::Entity::find()
        .filter(item_steps::Column::ItemId.eq(id_to_db(item_id)))
        .order_by_asc(item_steps::Column::Position)
        .order_by_asc(item_steps::Column::Number);
    read_all(db, query, to_step).await
}

/// The steps made from any of `origins` (their `origin_id` is one of them) with the task each is a step of, in
/// whichever heap that task is now, oldest first.
///
/// Size assumption: a note becomes a step once, and the callers pass one note or one page of closed items (at most
/// 200), so the result is small.
pub async fn list_steps_made_from(
    db: &impl ConnectionTrait,
    origins: &[ItemId],
) -> Result<Vec<(Step, ItemSummary)>, StoreError> {
    let mut steps = read_in(
        db,
        item_steps::Entity::find(),
        item_steps::Column::OriginId,
        origins,
        to_step,
    )
    .await?;
    steps.sort_by_key(|step| (step.created_at, step.id));
    let tasks: HashMap<ItemId, ItemSummary> = crate::items::list_blockers(db, steps.iter().map(|step| step.item_id))
        .await?
        .into_iter()
        .map(|task| (task.id, task))
        .collect();
    steps
        .into_iter()
        .map(|step| {
            let task = tasks
                .get(&step.item_id)
                .cloned()
                .ok_or_else(|| StoreError::corrupt(TABLE, &id_to_db(step.id), "its item is missing"))?;
            Ok((step, task))
        })
        .collect()
}

/// A step row with its title only.
#[derive(FromQueryResult)]
struct StepTitle {
    id: String,
    item_id: String,
    number: i32,
    title: String,
}

/// The title of each step of `item_ids`, by item and step number, in one query per [`IN_LIST_CHUNK`] items. Only the
/// titles are read, since a step's context can be long.
pub async fn list_step_titles(
    db: &impl ConnectionTrait,
    item_ids: &[ItemId],
) -> Result<HashMap<(ItemId, StepNumber), Title>, StoreError> {
    let query = item_steps::Entity::find().select_only().columns([
        item_steps::Column::Id,
        item_steps::Column::ItemId,
        item_steps::Column::Number,
        item_steps::Column::Title,
    ]);
    let titles = read_in(db, query, item_steps::Column::ItemId, item_ids, |row: StepTitle| {
        let read = RowReader::new(TABLE, &row.id);
        let number = read.positive("number", row.number, StepNumber::new)?;
        let title = read.parsed(Title::parse(&row.title))?;
        Ok(((read.id(&row.item_id)?, number), title))
    });
    Ok(titles.await?.into_iter().collect())
}

/// The progress of each of `item_ids`, counted in one grouped query per [`IN_LIST_CHUNK`] items, without loading
/// the steps. Items with no open or ticked step are left out.
pub async fn count_step_progress(
    db: &impl ConnectionTrait,
    item_ids: &[ItemId],
) -> Result<HashMap<ItemId, StepProgress>, StoreError> {
    let query = item_steps::Entity::find()
        .select_only()
        .column_as(item_steps::Column::ItemId, "group_key")
        .column_as(item_steps::Column::State, "state")
        .column_as(item_steps::Column::Id.count(), "count")
        .filter(item_steps::Column::State.ne(StepState::Dropped.code()))
        .group_by(item_steps::Column::ItemId)
        .group_by(item_steps::Column::State);
    let groups = read_in(db, query, item_steps::Column::ItemId, item_ids, |row: StateCount| {
        let read = RowReader::new(TABLE, &row.group_key);
        let state = read.code("state", &row.state, StepState::from_code)?;
        let count = usize::try_from(row.count).unwrap_or(usize::MAX);
        Ok((read.id(&row.group_key)?, state, count))
    });
    let mut counts: HashMap<ItemId, (usize, usize)> = HashMap::new();
    for (item_id, state, count) in groups.await? {
        let entry = counts.entry(item_id).or_default();
        entry.1 = entry.1.saturating_add(count);
        if state == StepState::Ticked {
            entry.0 = entry.0.saturating_add(count);
        }
    }
    Ok(counts
        .into_iter()
        .filter_map(|(id, (ticked, total))| StepProgress::from_counts(ticked, total).map(|progress| (id, progress)))
        .collect())
}

/// One group of [`count_step_progress`]'s query: an item, a step state and how many of its steps are in it.
#[derive(FromQueryResult)]
struct StateCount {
    group_key: String,
    state: String,
    count: i64,
}

/// Writes `step` if the stored row still has version `expected`, and returns it with its new version.
///
/// Returns `None` when the stored version differs, meaning someone else wrote first; nothing is written then. The
/// item, number and creation time never change, so they aren't written.
pub async fn update_step(
    db: &impl ConnectionTrait,
    step: &Step,
    expected: Version,
) -> Result<Option<Step>, StoreError> {
    let saved = Step {
        version: expected.next(),
        ..step.clone()
    };
    let id = id_to_db(step.id);
    let unchanged = Condition::all()
        .add(item_steps::Column::Id.eq(id.as_str()))
        .add(item_steps::Column::Version.eq(version_to_db(expected, TABLE, &id)?));
    let written = write_where(db, changing_to_row(&saved)?, unchanged).await?;
    Ok(written.then_some(saved))
}

fn position_to_db(position: u32, item_id: ItemId) -> Result<i32, StoreError> {
    number_to_db(position, "position", TABLE, &id_to_db(item_id))
}

/// The columns that change after a step is added.
fn changing_to_row(step: &Step) -> Result<item_steps::ActiveModel, StoreError> {
    Ok(item_steps::ActiveModel {
        position: Set(position_to_db(step.position, step.item_id)?),
        title: Set(step.title.as_str().to_owned()),
        context: Set(step.context.as_ref().map(|context| context.as_str().to_owned())),
        state: Set(step.state.code().to_owned()),
        edited_by: Set(step.edited_by.map(id_to_db)),
        edited_run_id: Set(step.edited_run_id.map(id_to_db)),
        version: Set(version_to_db(step.version, TABLE, &id_to_db(step.id))?),
        ..Default::default()
    })
}

fn to_row(step: &Step) -> Result<item_steps::ActiveModel, StoreError> {
    let id = id_to_db(step.id);
    Ok(item_steps::ActiveModel {
        number: Set(number_to_db(step.number.get(), "number", TABLE, &id)?),
        id: Set(id),
        item_id: Set(id_to_db(step.item_id)),
        origin_id: Set(step.origin_id.map(id_to_db)),
        created_by: Set(step.created_by.map(id_to_db)),
        run_id: Set(step.run_id.map(id_to_db)),
        created_at: Set(step.created_at.as_millis()),
        ..changing_to_row(step)?
    })
}

fn to_step(row: item_steps::Model) -> Result<Step, StoreError> {
    let read = RowReader::new(TABLE, &row.id);
    let number = read.positive("number", row.number, StepNumber::new)?;
    let position = read.not_negative("position", row.position)?;
    let state = read.code("state", &row.state, StepState::from_code)?;
    let context = read.optional_text(row.context.as_deref(), Context::parse)?;
    Ok(Step {
        id: read.id(&row.id)?,
        item_id: read.id(&row.item_id)?,
        number,
        position,
        title: read.parsed(Title::parse(&row.title))?,
        context,
        state,
        origin_id: read.optional_id(row.origin_id.as_deref())?,
        created_by: read.optional_id(row.created_by.as_deref())?,
        run_id: read.optional_id(row.run_id.as_deref())?,
        edited_by: read.optional_id(row.edited_by.as_deref())?,
        edited_run_id: read.optional_id(row.edited_run_id.as_deref())?,
        created_at: read.timestamp(row.created_at)?,
        version: read.version(row.version)?,
    })
}
