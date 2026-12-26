//! An item's runs. Each is its own row, so claiming one, hearing from it and ending it never touch the item's
//! version. A run ends once (`ended_at` is set from `NULL`) and its cost is set once; neither changes again. Runs are
//! never deleted.
//!
//! A run that nobody has heard from for [`domain::run::CLAIM_LAPSE`] is still stored as not ended until something
//! touches it: whether it is lapsed is the caller's to say, from `heard_at` and the time (architecture.md, Data model,
//! Runs).

use std::collections::{HashMap, HashSet};

use domain::item::Stage;
use domain::run::{Run, RunEnd, RunEnded, RunLink, RunReached, RunResult, RunReview};
use domain::turn::Goal;
use domain::validation::Field;
use domain::{AgentId, HeapId, ItemId, RunId, Timestamp, TurnId, UserId};
use sea_orm::{
    ActiveValue::{NotSet, Set},
    ColumnTrait, Condition, ConnectionTrait, EntityTrait, FromQueryResult, QueryFilter, QueryOrder, QuerySelect,
    Select,
};

use crate::StoreError;
use crate::codes::{IN_LIST_CHUNK, RowReader, id_to_db, ids_to_db};
use crate::entities::{item_runs, item_turns, items};
use crate::queries::{self, count_in, join, read_all, read_in, read_one, write_where};

const TABLE: &str = "item_runs";

/// Inserts a new run.
pub async fn insert_run(db: &impl ConnectionTrait, run: &Run) -> Result<(), StoreError> {
    item_runs::Entity::insert(to_row(run))
        .exec_without_returning(db)
        .await?;
    Ok(())
}

/// The run `id`.
pub async fn find_run(db: &impl ConnectionTrait, id: RunId) -> Result<Option<Run>, StoreError> {
    read_one(db, item_runs::Entity::find_by_id(id_to_db(id)), to_run).await
}

/// Those of `ids` that are runs of another item than `item_id`.
pub async fn list_runs_of_other_items(
    db: &impl ConnectionTrait,
    item_id: ItemId,
    ids: &[RunId],
) -> Result<Vec<Run>, StoreError> {
    let query = item_runs::Entity::find().filter(item_runs::Column::ItemId.ne(id_to_db(item_id)));
    read_in(db, query, item_runs::Column::Id, ids, to_run).await
}

/// The first run of the turn `turn_id`, the one that started earliest.
pub async fn find_earliest_run_for_turn(db: &impl ConnectionTrait, turn_id: TurnId) -> Result<Option<Run>, StoreError> {
    let query = item_runs::Entity::find()
        .filter(item_runs::Column::TurnId.eq(id_to_db(turn_id)))
        .order_by_asc(item_runs::Column::StartedAt)
        .order_by_asc(item_runs::Column::Id);
    read_one(db, query, to_run).await
}

/// The runs of the turn `turn_id` that have not ended. A turn has at most one in practice: a claim skips an item with a
/// live run, and writes a lapsed one before choosing.
pub async fn list_unended_runs_for_turn(db: &impl ConnectionTrait, turn_id: TurnId) -> Result<Vec<Run>, StoreError> {
    let query = item_runs::Entity::find()
        .filter(item_runs::Column::TurnId.eq(id_to_db(turn_id)))
        .filter(item_runs::Column::EndedAt.is_null())
        .order_by_asc(item_runs::Column::StartedAt);
    read_all(db, query, to_run).await
}

/// The runs that have not ended, by when they started.
fn unended() -> Select<item_runs::Entity> {
    item_runs::Entity::find()
        .filter(item_runs::Column::EndedAt.is_null())
        .order_by_asc(item_runs::Column::StartedAt)
        .order_by_asc(item_runs::Column::Id)
}

fn on_items(runs: Select<item_runs::Entity>) -> Select<item_runs::Entity> {
    join(runs, items::Entity, item_runs::Column::ItemId, items::Column::Id)
}

fn on_turns(runs: Select<item_runs::Entity>) -> Select<item_runs::Entity> {
    join(
        runs,
        item_turns::Entity,
        item_runs::Column::TurnId,
        item_turns::Column::Id,
    )
}

/// The run `id` alone, for a write. A caller adds what must hold for it to be written.
fn only(id: RunId) -> Condition {
    Condition::all().add(item_runs::Column::Id.eq(id_to_db(id)))
}

/// The runs that have not ended among the turns `turn_ids`, in one query per [`IN_LIST_CHUNK`] turns. Live ones and
/// lapsed ones both: the caller tells them apart by time.
pub async fn list_unended_runs_for_turns(
    db: &impl ConnectionTrait,
    turn_ids: &[TurnId],
) -> Result<Vec<Run>, StoreError> {
    read_in(db, unended(), item_runs::Column::TurnId, turn_ids, to_run).await
}

/// The runs that have not ended on the items of `heap_ids`, in one query per [`IN_LIST_CHUNK`] heaps. Live ones and
/// lapsed ones both: the caller tells them apart by time.
pub async fn list_unended_runs_in_heaps(
    db: &impl ConnectionTrait,
    heap_ids: &[HeapId],
) -> Result<Vec<Run>, StoreError> {
    read_in(db, on_items(unended()), items::Column::HeapId, heap_ids, to_run).await
}

/// Writes how `run` ended, if it has not ended in the store. Returns whether it had not: `false` means someone ended
/// it first, and nothing is written.
pub async fn end_run(db: &impl ConnectionTrait, run: &Run) -> Result<bool, StoreError> {
    let Some(ended) = &run.ended else {
        return Ok(false);
    };
    let links = (!ended.links.is_empty()).then(|| links_to_db(&ended.links));
    let row = item_runs::ActiveModel {
        ended_at: Set(Some(ended.at.as_millis())),
        end_kind: Set(Some(ended.end.code().to_owned())),
        result: Set(ended.result.as_ref().map(|result| result.as_str().to_owned())),
        links: Set(links),
        reached: Set(ended.reached.map(|reached| reached.code().to_owned())),
        failure: Set(ended.failure.clone()),
        limit_resets_at: Set(ended.limit_resets_at.map(Timestamp::as_millis)),
        limit_window: Set(ended.limit_window.clone()),
        ..Default::default()
    };
    write_where(db, row, only(run.id).add(item_runs::Column::EndedAt.is_null())).await
}

/// Writes that the review of the run `id` started at `at`.
pub async fn start_review(db: &impl ConnectionTrait, id: RunId, at: Timestamp) -> Result<(), StoreError> {
    let row = item_runs::ActiveModel {
        review_started_at: Set(Some(at.as_millis())),
        ..Default::default()
    };
    write_where(db, row, only(id)).await?;
    Ok(())
}

/// Writes how the review of the run `id` finished: `review` has its end, cost, model, failure and links.
pub async fn finish_review(db: &impl ConnectionTrait, id: RunId, review: &RunReview) -> Result<(), StoreError> {
    let links = (!review.links.is_empty()).then(|| links_to_db(&review.links));
    let row = item_runs::ActiveModel {
        review_ended_at: Set(review.ended_at.map(Timestamp::as_millis)),
        review_cost_micro_usd: Set(review.cost_micro_usd),
        review_model: Set(review.model.clone()),
        review_failure: Set(review.failure.clone()),
        review_links: Set(links),
        ..Default::default()
    };
    write_where(db, row, only(id)).await?;
    Ok(())
}

/// Sets the cost of the run `id`, if it has none. Returns whether it set it: `false` means the cost was already set.
pub async fn set_run_cost(db: &impl ConnectionTrait, id: RunId, cost_micro_usd: i64) -> Result<bool, StoreError> {
    let row = item_runs::ActiveModel {
        cost_micro_usd: Set(Some(cost_micro_usd)),
        ..Default::default()
    };
    write_where(db, row, only(id).add(item_runs::Column::CostMicroUsd.is_null())).await
}

/// Sets the agent tool and model of the run `id`, replacing what was there; each only when given, so a call with
/// neither changes nothing.
pub async fn set_run_tool_and_model(
    db: &impl ConnectionTrait,
    id: RunId,
    tool: Option<&str>,
    model: Option<&str>,
) -> Result<(), StoreError> {
    if tool.is_none() && model.is_none() {
        return Ok(());
    }
    let mut set = item_runs::ActiveModel::default();
    if let Some(tool) = tool {
        set.agent_tool = Set(Some(tool.to_owned()));
    }
    if let Some(model) = model {
        set.agent_model = Set(Some(model.to_owned()));
    }
    write_where(db, set, only(id)).await?;
    Ok(())
}

/// Sets the tool start and exit times of the run `id`, each only where it is still unset: a run's times are never
/// changed once set, so a second call changes nothing.
pub async fn set_run_tool_times(
    db: &impl ConnectionTrait,
    id: RunId,
    started: Option<Timestamp>,
    ended: Option<Timestamp>,
) -> Result<(), StoreError> {
    if let Some(started) = started {
        let row = item_runs::ActiveModel {
            tool_started_at: Set(Some(started.as_millis())),
            ..Default::default()
        };
        write_where(db, row, only(id).add(item_runs::Column::ToolStartedAt.is_null())).await?;
    }
    if let Some(ended) = ended {
        let row = item_runs::ActiveModel {
            tool_ended_at: Set(Some(ended.as_millis())),
            ..Default::default()
        };
        write_where(db, row, only(id).add(item_runs::Column::ToolEndedAt.is_null())).await?;
    }
    Ok(())
}

/// The runs of the item `item_id`, newest first (by start, then id), each with the goal of its turn.
pub async fn list_runs_for_item(db: &impl ConnectionTrait, item_id: ItemId) -> Result<Vec<(Run, Goal)>, StoreError> {
    let query = item_runs::Entity::find()
        .filter(item_runs::Column::ItemId.eq(id_to_db(item_id)))
        .order_by_desc(item_runs::Column::StartedAt)
        .order_by_desc(item_runs::Column::Id);
    let rows = query.all(db).await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    // The item's turns are few, and no relation joins them to runs: read their goals and match by id.
    let turns = item_turns::Entity::find()
        .filter(item_turns::Column::ItemId.eq(id_to_db(item_id)))
        .all(db)
        .await?;
    let goals: HashMap<&str, &str> = turns
        .iter()
        .map(|turn| (turn.id.as_str(), turn.goal.as_str()))
        .collect();
    rows.into_iter()
        .map(|row| {
            let read = RowReader::new(TABLE, &row.id);
            let code = goals
                .get(row.turn_id.as_str())
                .ok_or_else(|| read.corrupt("run has no turn".to_owned()))?;
            let goal = read.code("goal", code, Goal::from_code)?;
            Ok((to_run(row)?, goal))
        })
        .collect()
}

/// Position after which a page of reached runs starts: the last run of the previous page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReachedCursor {
    pub ended_at: Timestamp,
    pub id: RunId,
}

/// A run row with the goal of its turn.
#[derive(FromQueryResult)]
struct RunWithGoal {
    #[sea_orm(nested)]
    run: item_runs::Model,
    goal: String,
}

/// Up to `limit` runs that ended as reached on or after `since`, on turns `holder` opened, on the items of `heap_ids`,
/// each with the goal of its turn, newest first (by end, then id), starting after `after`. Each comes with how it ended, which a run that
/// ended as reached always has. Runs of `heap_ids` are read in one query per [`IN_LIST_CHUNK`] heaps, each as far as
/// `limit`, and merged.
pub async fn list_reached_runs_in_heaps(
    db: &impl ConnectionTrait,
    heap_ids: &[HeapId],
    holder: UserId,
    since: Timestamp,
    after: Option<ReachedCursor>,
    limit: u64,
) -> Result<Vec<(Run, RunEnded, Goal)>, StoreError> {
    let mut query = on_turns(on_items(item_runs::Entity::find()))
        .column_as(item_turns::Column::Goal, "goal")
        .filter(item_turns::Column::OpenedBy.eq(id_to_db(holder)))
        .filter(item_runs::Column::EndKind.eq(RunEnd::Reached.code()))
        .filter(item_runs::Column::EndedAt.gte(since.as_millis()));
    if let Some(cursor) = after {
        let ended_at = cursor.ended_at.as_millis();
        query = query.filter(queries::after(
            item_runs::Column::EndedAt,
            ended_at,
            item_runs::Column::Id,
            cursor.id,
        ));
    }
    let query = query
        .order_by_desc(item_runs::Column::EndedAt)
        .order_by_desc(item_runs::Column::Id)
        .limit(limit);
    let mut found = read_in(db, query, items::Column::HeapId, heap_ids, |row: RunWithGoal| {
        let goal = RowReader::new(TABLE, &row.run.id).code("goal", &row.goal, Goal::from_code)?;
        let run_id = row.run.id.clone();
        let run = to_run(row.run)?;
        let ended = run
            .ended
            .clone()
            .ok_or_else(|| StoreError::corrupt(TABLE, &run_id, "a run that ended as reached has no end"))?;
        Ok((run, ended, goal))
    })
    .await?;
    found.sort_by_key(|(run, ended, _)| std::cmp::Reverse((ended.at, run.id)));
    found.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
    Ok(found)
}

/// Records that the run `id` was heard from at `heard_at`, if it has not ended and not been heard from later.
pub async fn touch_run(db: &impl ConnectionTrait, id: RunId, heard_at: domain::Timestamp) -> Result<(), StoreError> {
    let row = item_runs::ActiveModel {
        heard_at: Set(heard_at.as_millis()),
        ..Default::default()
    };
    let not_later = only(id)
        .add(item_runs::Column::EndedAt.is_null())
        .add(item_runs::Column::HeardAt.lt(heard_at.as_millis()));
    write_where(db, row, not_later).await?;
    Ok(())
}

/// Sets the highest comment number the run `id` has been shown.
pub async fn set_run_comments_shown(db: &impl ConnectionTrait, id: RunId, number: u32) -> Result<(), StoreError> {
    let row = item_runs::ActiveModel {
        comments_shown: Set(i32::try_from(number).unwrap_or(i32::MAX)),
        ..Default::default()
    };
    write_where(db, row, only(id)).await?;
    Ok(())
}

/// How many runs each of `turn_ids` has had, ended or not, in one grouped query per [`IN_LIST_CHUNK`] turns. Turns
/// with none are left out.
pub async fn count_runs_for_turns(
    db: &impl ConnectionTrait,
    turn_ids: &[TurnId],
) -> Result<HashMap<TurnId, u32>, StoreError> {
    use item_runs::Column;
    count_in(
        db,
        TABLE,
        item_runs::Entity::find(),
        Column::TurnId,
        Column::Id,
        turn_ids,
    )
    .await
}

/// Which of `send_ids` have had a run, ended or not, on any turn of that send (`item_turns.send_id`), in one query
/// per [`IN_LIST_CHUNK`] sends.
pub async fn sends_with_runs(db: &impl ConnectionTrait, send_ids: &[TurnId]) -> Result<HashSet<TurnId>, StoreError> {
    let mut started = HashSet::new();
    for chunk in send_ids.chunks(IN_LIST_CHUNK) {
        let rows = on_turns(item_runs::Entity::find().select_only())
            .column(item_turns::Column::SendId)
            .distinct()
            .filter(item_turns::Column::SendId.is_in(ids_to_db(chunk)))
            .into_tuple::<String>()
            .all(db)
            .await?;
        for send_id in rows {
            started.insert(RowReader::new("item_turns", &send_id).id(&send_id)?);
        }
    }
    Ok(started)
}

/// A run's row with the ID of its turn.
fn with_turn(row: item_runs::Model) -> Result<(TurnId, item_runs::Model), StoreError> {
    let turn = RowReader::new(TABLE, &row.id).id(&row.turn_id)?;
    Ok((turn, row))
}

/// The failure text of the latest failed run of each of `turn_ids` that has one, in one query per [`IN_LIST_CHUNK`]
/// turns. Turns with no failed run, and failed runs with no text, are left out.
pub async fn latest_failure_for_turns(
    db: &impl ConnectionTrait,
    turn_ids: &[TurnId],
) -> Result<HashMap<TurnId, String>, StoreError> {
    let query = item_runs::Entity::find()
        .filter(item_runs::Column::EndKind.eq(RunEnd::Failed.code()))
        .order_by_asc(item_runs::Column::EndedAt)
        .order_by_asc(item_runs::Column::StartedAt)
        .order_by_asc(item_runs::Column::Id);
    let mut latest = HashMap::new();
    // Ascending, so the last run of a turn wins.
    for (turn, run) in read_in(db, query, item_runs::Column::TurnId, turn_ids, with_turn).await? {
        match run.failure {
            Some(failure) => latest.insert(turn, failure),
            None => latest.remove(&turn),
        };
    }
    Ok(latest)
}

/// Which of `turn_ids` have a latest run (by `started_at`, ties by id) that ended `limited`, in one query per
/// [`IN_LIST_CHUNK`] turns.
pub async fn turns_last_limited(db: &impl ConnectionTrait, turn_ids: &[TurnId]) -> Result<HashSet<TurnId>, StoreError> {
    let query = item_runs::Entity::find()
        .order_by_asc(item_runs::Column::StartedAt)
        .order_by_asc(item_runs::Column::Id);
    let mut limited = HashSet::new();
    // Ascending, so the last run of a turn decides.
    for (turn, run) in read_in(db, query, item_runs::Column::TurnId, turn_ids, with_turn).await? {
        if run.end_kind.as_deref() == Some(RunEnd::Limited.code()) {
            limited.insert(turn);
        } else {
            limited.remove(&turn);
        }
    }
    Ok(limited)
}

/// The run of each of `agent_ids` that ended as limited last (by `ended_at`, ties by larger id), with how it ended.
/// Agents with none are left out. One query for all: a person has at most [`domain::agent::MAX_AGENTS`] agents, so the
/// list needs no chunking. It reads every limited run of those agents and keeps the last of each in memory: limited
/// runs are rare (one each time an account hits its limit), so that stays small; if it grows, move the choice into the
/// query.
pub async fn last_limited_runs(
    db: &impl ConnectionTrait,
    agent_ids: &[AgentId],
) -> Result<HashMap<AgentId, (Run, RunEnded)>, StoreError> {
    let ids = ids_to_db(agent_ids);
    let rows = item_runs::Entity::find()
        .filter(item_runs::Column::AgentId.is_in(ids.iter().map(String::as_str)))
        .filter(item_runs::Column::EndKind.eq(RunEnd::Limited.code()))
        .order_by_asc(item_runs::Column::EndedAt)
        .order_by_asc(item_runs::Column::Id)
        .all(db)
        .await?;
    // Ascending, so the last run of an agent wins.
    let mut last = HashMap::new();
    for row in rows {
        let run = to_run(row)?;
        if let (Some(agent), Some(ended)) = (run.agent_id, run.ended.clone()) {
            last.insert(agent, (run, ended));
        }
    }
    Ok(last)
}

fn links_to_db(links: &[RunLink]) -> String {
    let links: Vec<&str> = links.iter().map(RunLink::as_str).collect();
    serde_json::to_string(&links).unwrap_or_else(|_| "[]".to_owned())
}

fn links_from_db(read: &RowReader<'_>, raw: Option<&str>) -> Result<Vec<RunLink>, StoreError> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    let links: Vec<String> =
        serde_json::from_str(raw).map_err(|e| read.corrupt(format!("links are not a list: {e}")))?;
    links
        .iter()
        .map(|link| RunLink::from_stored(link, Field::Links))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| read.corrupt(e.to_string()))
}

fn to_row(run: &Run) -> item_runs::ActiveModel {
    let ended = run.ended.as_ref();
    item_runs::ActiveModel {
        id: Set(id_to_db(run.id)),
        item_id: Set(id_to_db(run.item_id)),
        turn_id: Set(id_to_db(run.turn_id)),
        user_id: Set(id_to_db(run.user_id)),
        started_at: Set(run.started_at.as_millis()),
        heard_at: Set(run.heard_at.as_millis()),
        ended_at: Set(ended.map(|ended| ended.at.as_millis())),
        end_kind: Set(ended.map(|ended| ended.end.code().to_owned())),
        from_stage: Set(run.from_stage.code().to_owned()),
        result: Set(ended.and_then(|ended| ended.result.as_ref().map(|result| result.as_str().to_owned()))),
        links: Set(ended.and_then(|ended| (!ended.links.is_empty()).then(|| links_to_db(&ended.links)))),
        reached: Set(ended.and_then(|ended| ended.reached.map(|reached| reached.code().to_owned()))),
        failure: Set(ended.and_then(|ended| ended.failure.clone())),
        // Left out of the insert when there is none, so a run still goes into a database from before the limits.
        limit_resets_at: ended
            .and_then(|ended| ended.limit_resets_at)
            .map_or(NotSet, |at| Set(Some(at.as_millis()))),
        limit_window: ended
            .and_then(|ended| ended.limit_window.clone())
            .map_or(NotSet, |window| Set(Some(window))),
        cost_micro_usd: Set(run.cost_micro_usd),
        tool_started_at: Set(run.tool_started_at.map(Timestamp::as_millis)),
        tool_ended_at: Set(run.tool_ended_at.map(Timestamp::as_millis)),
        agent_tool: Set(run.tool.clone()),
        agent_model: Set(run.model.clone()),
        // Left out of the insert when there is none, so a run still goes into a database from before agents.
        agent_id: run.agent_id.map_or(NotSet, |id| Set(Some(id_to_db(id)))),
        // Left out of the insert when it is 0, the column's default, for the same reason.
        comments_shown: if run.comments_shown == 0 {
            NotSet
        } else {
            Set(i32::try_from(run.comments_shown).unwrap_or(i32::MAX))
        },
        // A review starts on a run that is stored, so an insert has none.
        review_started_at: NotSet,
        review_ended_at: NotSet,
        review_cost_micro_usd: NotSet,
        review_model: NotSet,
        review_failure: NotSet,
        review_links: NotSet,
    }
}

fn to_run(row: item_runs::Model) -> Result<Run, StoreError> {
    let read = RowReader::new(TABLE, &row.id);
    let from_stage = read.code("stage", &row.from_stage, Stage::from_code)?;
    let ended = match (row.ended_at, row.end_kind.as_deref()) {
        (None, None) => None,
        (Some(at), Some(kind)) => {
            let result = match row.result.as_deref() {
                Some(raw) => Some(read.parsed(RunResult::parse(raw))?),
                None => None,
            };
            let links = links_from_db(&read, row.links.as_deref())?;
            let reached = row
                .reached
                .as_deref()
                .map(|code| read.code("reached", code, RunReached::from_code))
                .transpose()?;
            Some(RunEnded {
                reached,
                end: read.code("end", kind, RunEnd::from_code)?,
                at: read.timestamp(at)?,
                result,
                links,
                failure: row.failure.clone(),
                limit_resets_at: read.optional_timestamp(row.limit_resets_at)?,
                limit_window: row.limit_window.clone(),
            })
        }
        _ => return Err(read.corrupt("ended_at and end_kind disagree".to_owned())),
    };
    let review = row
        .review_started_at
        .map(|started_at| {
            Ok::<_, StoreError>(RunReview {
                started_at: read.timestamp(started_at)?,
                ended_at: read.optional_timestamp(row.review_ended_at)?,
                cost_micro_usd: row.review_cost_micro_usd,
                model: row.review_model.clone(),
                failure: row.review_failure.clone(),
                links: links_from_db(&read, row.review_links.as_deref())?,
            })
        })
        .transpose()?;
    Ok(Run {
        id: read.id(&row.id)?,
        item_id: read.id(&row.item_id)?,
        turn_id: read.id(&row.turn_id)?,
        user_id: read.id(&row.user_id)?,
        started_at: read.timestamp(row.started_at)?,
        heard_at: read.timestamp(row.heard_at)?,
        from_stage,
        ended,
        cost_micro_usd: row.cost_micro_usd,
        tool_started_at: read.optional_timestamp(row.tool_started_at)?,
        tool_ended_at: read.optional_timestamp(row.tool_ended_at)?,
        tool: row.agent_tool,
        model: row.agent_model,
        agent_id: read.optional_id(row.agent_id.as_deref())?,
        comments_shown: read.not_negative("comments_shown", row.comments_shown)?,
        review,
    })
}
