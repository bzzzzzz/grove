//! An item's questions. Each is its own row with its own version, so replying to one never touches the item's
//! version. Questions are never deleted: an answered one keeps its row, with its reply.

use domain::document::{DocumentNumber, VersionNumber};
use domain::item::StateKind;
use domain::question::{
    Choices, Question, QuestionDocument, QuestionKind, QuestionNumber, QuestionState, QuestionText, Reply, ReviewOf,
    ReviewPiece, Withdrawal,
};
use domain::run::RunLink;
use domain::step::StepNumber;
use domain::text::Context;
use domain::validation::Field;
use domain::{HeapId, ItemId, RunId, TurnId, Version};
use sea_orm::{
    ActiveValue::Set, ColumnTrait, Condition, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
};
use std::collections::HashMap;

use crate::StoreError;
use crate::codes::{RowReader, id_to_db, number_to_db, version_to_db};
use crate::entities::{item_questions, item_runs, items};
use crate::queries::{count_in, join, read_all, read_in, write_where};

const TABLE: &str = "item_questions";

/// Inserts a new question.
pub async fn insert_question(db: &impl ConnectionTrait, question: &Question) -> Result<(), StoreError> {
    item_questions::Entity::insert(to_row(question)?)
        .exec_without_returning(db)
        .await?;
    Ok(())
}

/// The questions of `item_id` in number order.
pub async fn list_questions(db: &impl ConnectionTrait, item_id: ItemId) -> Result<Vec<Question>, StoreError> {
    let query = item_questions::Entity::find()
        .filter(item_questions::Column::ItemId.eq(id_to_db(item_id)))
        .order_by_asc(item_questions::Column::Number);
    read_all(db, query, to_question).await
}

/// A question row with the heap of its item.
#[derive(sea_orm::FromQueryResult)]
struct QuestionInHeap {
    #[sea_orm(nested)]
    question: item_questions::Model,
    heap_id: String,
}

/// The open questions on the open items (open, in progress, blocked) of `heap_ids`, each with the heap of its item, in
/// one query per [`IN_LIST_CHUNK`] heaps. Questions of closed items and answered ones are left out; the order is the
/// database's, so the caller orders them. The caller leaves archived heaps out of `heap_ids`.
pub async fn list_open_questions_on_open_items(
    db: &impl ConnectionTrait,
    heap_ids: &[HeapId],
) -> Result<Vec<(HeapId, Question)>, StoreError> {
    let query = join(
        item_questions::Entity::find(),
        items::Entity,
        item_questions::Column::ItemId,
        items::Column::Id,
    )
    .filter(items::Column::State.is_in(StateKind::OPEN.map(StateKind::code)))
    .filter(item_questions::Column::State.eq(QuestionState::Open.code()))
    // Only the item's heap is read from the join: the item itself, with its context, isn't needed.
    .column_as(items::Column::HeapId, "heap_id")
    .order_by_asc(item_questions::Column::ItemId)
    .order_by_asc(item_questions::Column::Number);
    read_in(db, query, items::Column::HeapId, heap_ids, |row: QuestionInHeap| {
        let heap_id = RowReader::new(TABLE, &row.question.id).id(&row.heap_id)?;
        Ok((heap_id, to_question(row.question)?))
    })
    .await
}

/// The open questions asked in a run of the turn `turn_id`, in number order. Taking a turn back withdraws these and
/// leaves the person's own questions open.
pub async fn list_open_questions_for_runs_of_turn(
    db: &impl ConnectionTrait,
    turn_id: TurnId,
) -> Result<Vec<Question>, StoreError> {
    let query = join(
        item_questions::Entity::find(),
        item_runs::Entity,
        item_questions::Column::RunId,
        item_runs::Column::Id,
    )
    .filter(item_runs::Column::TurnId.eq(id_to_db(turn_id)))
    .filter(item_questions::Column::State.eq(QuestionState::Open.code()))
    .order_by_asc(item_questions::Column::Number);
    read_all(db, query, to_question).await
}

/// Whether any question, in any state, was asked in the run `run_id`.
pub async fn run_asked(db: &impl ConnectionTrait, run_id: RunId) -> Result<bool, StoreError> {
    let query = item_questions::Entity::find().filter(item_questions::Column::RunId.eq(id_to_db(run_id)));
    Ok(query.limit(1).one(db).await?.is_some())
}

/// How many open questions each of `item_ids` has, in one grouped query per [`IN_LIST_CHUNK`] items, without loading
/// them. Items with none are left out.
pub async fn count_open_questions(
    db: &impl ConnectionTrait,
    item_ids: &[ItemId],
) -> Result<HashMap<ItemId, u32>, StoreError> {
    use item_questions::Column;
    let open = item_questions::Entity::find().filter(Column::State.eq(QuestionState::Open.code()));
    count_in(db, TABLE, open, Column::ItemId, Column::Id, item_ids).await
}

/// Writes `question`'s reply or withdrawal if the stored row still has version `expected`, and returns it with its
/// new version.
///
/// Returns `None` when the stored version differs, meaning someone else wrote first; nothing is written then. What
/// the asker wrote never changes, so only the state, the reply and the withdrawal are written.
pub async fn update_question(
    db: &impl ConnectionTrait,
    question: &Question,
    expected: Version,
) -> Result<Option<Question>, StoreError> {
    let saved = Question {
        version: expected.next(),
        ..question.clone()
    };
    let id = id_to_db(question.id);
    let unchanged = Condition::all()
        .add(item_questions::Column::Id.eq(id.as_str()))
        .add(item_questions::Column::Version.eq(version_to_db(expected, TABLE, &id)?));
    let written = write_where(db, outcome_to_row(&saved, &id)?, unchanged).await?;
    Ok(written.then_some(saved))
}

fn picked_to_db(picked: &[u32]) -> String {
    serde_json::to_string(picked).unwrap_or_else(|_| "[]".to_owned())
}

/// The columns that change after a question is asked: its state, reply, withdrawal and version.
fn outcome_to_row(question: &Question, id: &str) -> Result<item_questions::ActiveModel, StoreError> {
    let reply = question.reply.as_ref();
    let withdrawal = question.withdrawal.as_ref();
    Ok(item_questions::ActiveModel {
        state: Set(question.state().code().to_owned()),
        reply_picked: Set(reply.map(|reply| picked_to_db(&reply.picked))),
        reply_comment: Set(reply.and_then(|reply| reply.comment.as_ref().map(|c| c.as_str().to_owned()))),
        replied_by: Set(reply.and_then(|reply| reply.replied_by).map(id_to_db)),
        replied_at: Set(reply.map(|reply| reply.replied_at.as_millis())),
        reply_changed: Set(reply.is_some_and(|reply| reply.changed)),
        withdrawn_by: Set(withdrawal.and_then(|withdrawal| withdrawal.withdrawn_by).map(id_to_db)),
        withdrawn_at: Set(withdrawal.map(|withdrawal| withdrawal.withdrawn_at.as_millis())),
        version: Set(version_to_db(question.version, TABLE, id)?),
        ..Default::default()
    })
}

fn to_row(question: &Question) -> Result<item_questions::ActiveModel, StoreError> {
    let id = id_to_db(question.id);
    let number = number_to_db(question.number.get(), "number", TABLE, &id)?;
    let step_number = question
        .step
        .map(|step| number_to_db(step.get(), "step number", TABLE, &id))
        .transpose()?;
    let review_round = question
        .review
        .as_ref()
        .map(|review| number_to_db(review.round, "round", TABLE, &id))
        .transpose()?;
    let document_number = question
        .document
        .map(|document| number_to_db(document.number.get(), "document number", TABLE, &id))
        .transpose()?;
    let document_version = question
        .document
        .and_then(|document| document.version)
        .map(|version| number_to_db(version.get(), "version", TABLE, &id))
        .transpose()?;
    let outcome = outcome_to_row(question, &id)?;
    Ok(item_questions::ActiveModel {
        id: Set(id),
        item_id: Set(id_to_db(question.item_id)),
        number: Set(number),
        kind: Set(question.kind.code().to_owned()),
        text: Set(question.text.as_str().to_owned()),
        details: Set(question.details.as_ref().map(|details| details.as_str().to_owned())),
        choices: Set(serde_json::to_string(question.choices.labels()).unwrap_or_else(|_| "[]".to_owned())),
        many: Set(question.many),
        step_number: Set(step_number),
        asked_by: Set(question.asked_by.map(id_to_db)),
        asked_at: Set(question.asked_at.as_millis()),
        run_id: Set(question.run_id.map(id_to_db)),
        review_link: Set(question.review.as_ref().map(|review| review.link.as_str().to_owned())),
        review_piece: Set(question.review.as_ref().map(|review| review.piece.as_str().to_owned())),
        review_round: Set(review_round),
        document_number: Set(document_number),
        document_version: Set(document_version),
        ..outcome
    })
}

fn to_question(row: item_questions::Model) -> Result<Question, StoreError> {
    let read = RowReader::new(TABLE, &row.id);
    let number = read.positive("number", row.number, QuestionNumber::new)?;
    let kind = read.code("kind", &row.kind, QuestionKind::from_code)?;
    let state = read.code("state", &row.state, QuestionState::from_code)?;
    let details = read.optional_text(row.details.as_deref(), |raw| Context::parse_as(raw, Field::Details))?;
    let choices: Vec<String> =
        serde_json::from_str(&row.choices).map_err(|e| read.corrupt(format!("choices are not a list: {e}")))?;
    let step = row
        .step_number
        .map(|step| read.positive("step number", step, StepNumber::new))
        .transpose()?;
    let withdrawal = match (state, row.withdrawn_at) {
        (QuestionState::Withdrawn, Some(withdrawn_at)) => Some(Withdrawal {
            withdrawn_by: read.optional_id(row.withdrawn_by.as_deref())?,
            withdrawn_at: read.timestamp(withdrawn_at)?,
        }),
        (QuestionState::Withdrawn, None) | (_, Some(_)) => {
            return Err(read.corrupt("the state and the withdrawal disagree".to_owned()));
        }
        (_, None) => None,
    };
    let reply = match (state, row.reply_picked.as_deref(), row.replied_at) {
        (QuestionState::Open | QuestionState::Withdrawn, None, None) => None,
        (QuestionState::Answered, Some(picked), Some(replied_at)) => {
            let comment = read.optional_text(row.reply_comment.as_deref(), |raw| {
                Context::parse_as(raw, Field::Comment)
            })?;
            Some(Reply {
                picked: serde_json::from_str(picked).map_err(|e| read.corrupt(format!("picks are not a list: {e}")))?,
                comment,
                replied_by: read.optional_id(row.replied_by.as_deref())?,
                replied_at: read.timestamp(replied_at)?,
                changed: row.reply_changed,
            })
        }
        _ => return Err(read.corrupt("the state and the reply disagree".to_owned())),
    };
    let review = match (
        kind,
        row.review_link.as_deref(),
        row.review_piece.as_deref(),
        row.review_round,
    ) {
        (QuestionKind::Review | QuestionKind::DocumentReview, Some(link), Some(piece), Some(round)) => Some(ReviewOf {
            link: read.parsed(RunLink::from_stored(link, Field::Link))?,
            piece: read
                .parsed(ReviewPiece::parse(piece))?
                .ok_or_else(|| read.corrupt("the review's piece is blank".to_owned()))?,
            round: read.positive("round", round, |round| (round > 0).then_some(round))?,
        }),
        (QuestionKind::Review | QuestionKind::DocumentReview, ..) => {
            return Err(read.corrupt("a review lacks its link, piece or round".to_owned()));
        }
        (_, None, None, None) => None,
        _ => return Err(read.corrupt("only a review has a link, piece and round".to_owned())),
    };
    let document = match (row.document_number, row.document_version) {
        (None, None) => None,
        (Some(number), version) => Some(QuestionDocument {
            number: read.positive("document number", number, DocumentNumber::new)?,
            version: version
                .map(|version| read.positive("document version", version, VersionNumber::new))
                .transpose()?,
        }),
        (None, Some(_)) => return Err(read.corrupt("a document version without a document".to_owned())),
    };
    if document.is_some_and(|document| document.version.is_some()) != (kind == QuestionKind::DocumentReview) {
        return Err(read.corrupt("exactly a document review has a document version".to_owned()));
    }
    Ok(Question {
        id: read.id(&row.id)?,
        item_id: read.id(&row.item_id)?,
        number,
        kind,
        text: read.parsed(QuestionText::parse(&row.text))?,
        details,
        choices: Choices::from_stored(choices),
        many: row.many,
        step,
        review,
        document,
        asked_by: read.optional_id(row.asked_by.as_deref())?,
        asked_at: read.timestamp(row.asked_at)?,
        reply,
        withdrawal,
        run_id: read.optional_id(row.run_id.as_deref())?,
        version: read.version(row.version)?,
    })
}
