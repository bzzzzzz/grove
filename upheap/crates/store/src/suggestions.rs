//! What agents suggest to change in a heap. A run or a review has one that waits for each heap: the next replaces it.
//! One that the person has answered stays as it is.

use domain::heap::HeapLink;
use domain::suggestion::{
    HeapSuggestion, SuggestedContext, SuggestedLink, SuggestionEnded, SuggestionOutcome, SuggestionReason,
};
use domain::text::Context;
use domain::{HeapId, SuggestionId};
use sea_orm::{
    ActiveValue::Set, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect, sea_query::Expr,
};
use serde::{Deserialize, Serialize};

use crate::StoreError;
use crate::codes::{RowReader, id_to_db};
use crate::entities::heap_suggestions::{ActiveModel, Column, Entity, Model};
use crate::queries::{read_all, read_in, read_one};

const TABLE: &str = "heap_suggestions";

/// Inserts `suggestion` in place of the one that still waits from the same run or review for the same heap.
pub async fn put_suggestion(db: &impl ConnectionTrait, suggestion: &HeapSuggestion) -> Result<(), StoreError> {
    Entity::delete_many()
        .filter(Column::HeapId.eq(id_to_db(suggestion.heap_id)))
        .filter(Column::RunId.eq(id_to_db(suggestion.run_id)))
        .filter(Column::InReview.eq(suggestion.in_review))
        .filter(Column::EndedAt.is_null())
        .exec(db)
        .await?;
    Entity::insert(to_row(suggestion)).exec_without_returning(db).await?;
    Ok(())
}

pub async fn find_suggestion(
    db: &impl ConnectionTrait,
    id: SuggestionId,
) -> Result<Option<HeapSuggestion>, StoreError> {
    read_one(db, Entity::find_by_id(id_to_db(id)), to_suggestion).await
}

/// The suggestions for any of `heap_ids` that wait for the person, oldest first.
pub async fn list_open_suggestions(
    db: &impl ConnectionTrait,
    heap_ids: &[HeapId],
) -> Result<Vec<HeapSuggestion>, StoreError> {
    let query = Entity::find().filter(Column::EndedAt.is_null());
    let mut found = read_in(db, query, Column::HeapId, heap_ids, to_suggestion).await?;
    found.sort_by_key(|suggestion| (suggestion.created_at, suggestion.id));
    Ok(found)
}

/// The `limit` suggestions for the heap that were dismissed last, newest first.
pub async fn list_dismissed_suggestions(
    db: &impl ConnectionTrait,
    heap_id: HeapId,
    limit: u64,
) -> Result<Vec<HeapSuggestion>, StoreError> {
    let query = Entity::find()
        .filter(Column::HeapId.eq(id_to_db(heap_id)))
        .filter(Column::Outcome.eq(SuggestionOutcome::Dismissed.code()))
        .order_by_desc(Column::EndedAt)
        .order_by_desc(Column::Id)
        .limit(limit);
    read_all(db, query, to_suggestion).await
}

/// Writes how the suggestion `id` ended, and says whether it did: not one that has ended already.
pub async fn end_suggestion(
    db: &impl ConnectionTrait,
    id: SuggestionId,
    ended: &SuggestionEnded,
) -> Result<bool, StoreError> {
    let because = ended.because.as_ref().map(|because| because.as_str().to_owned());
    let written = Entity::update_many()
        .col_expr(Column::EndedAt, Expr::value(ended.at.as_millis()))
        .col_expr(Column::Outcome, Expr::value(ended.outcome.code()))
        .col_expr(Column::Because, Expr::value(because))
        .filter(Column::Id.eq(id_to_db(id)))
        .filter(Column::EndedAt.is_null())
        .exec(db)
        .await?;
    Ok(written.rows_affected == 1)
}

/// A link as the column's JSON list holds it.
#[derive(Serialize, Deserialize)]
struct StoredLink {
    name: String,
    url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    was: Option<String>,
}

fn to_row(suggestion: &HeapSuggestion) -> ActiveModel {
    let text = |context: &Context| context.as_str().to_owned();
    let context = suggestion.context.as_ref();
    let links: Vec<StoredLink> = suggestion
        .links
        .iter()
        .map(|SuggestedLink { link, was }| StoredLink {
            name: link.name().to_owned(),
            url: link.url().to_owned(),
            was: was.clone(),
        })
        .collect();
    let ended = suggestion.ended.as_ref();
    ActiveModel {
        id: Set(id_to_db(suggestion.id)),
        heap_id: Set(id_to_db(suggestion.heap_id)),
        run_id: Set(id_to_db(suggestion.run_id)),
        in_review: Set(suggestion.in_review),
        created_by: Set(id_to_db(suggestion.created_by)),
        created_at: Set(suggestion.created_at.as_millis()),
        why: Set(suggestion.why.as_str().to_owned()),
        context: Set(context.map(|context| text(&context.text))),
        base_context: Set(context.and_then(|context| context.base.as_ref().map(text))),
        links: Set((!links.is_empty()).then(|| serde_json::json!(links).to_string())),
        ended_at: Set(ended.map(|ended| ended.at.as_millis())),
        outcome: Set(ended.map(|ended| ended.outcome.code().to_owned())),
        because: Set(ended.and_then(|ended| Some(ended.because.as_ref()?.as_str().to_owned()))),
    }
}

fn to_suggestion(row: Model) -> Result<HeapSuggestion, StoreError> {
    let read = RowReader::new(TABLE, &row.id);
    let base = read.optional_text(row.base_context.as_deref(), Context::parse)?;
    let context = read
        .optional_text(row.context.as_deref(), Context::parse)?
        .map(|text| SuggestedContext { base, text });
    let stored: Vec<StoredLink> = match row.links.as_deref() {
        Some(raw) => serde_json::from_str(raw).map_err(|e| read.corrupt(format!("links are not a list: {e}")))?,
        None => Vec::new(),
    };
    let links = stored
        .into_iter()
        .map(|stored| {
            Ok(SuggestedLink {
                link: read.parsed(HeapLink::parse(&stored.name, &stored.url))?,
                was: stored.was,
            })
        })
        .collect::<Result<_, StoreError>>()?;
    let ended = match (read.optional_timestamp(row.ended_at)?, row.outcome.as_deref()) {
        (Some(at), Some(outcome)) => Some(SuggestionEnded {
            at,
            outcome: read.code("outcome", outcome, SuggestionOutcome::from_code)?,
            because: row.because.clone().map(SuggestionReason::from_stored),
        }),
        _ => None,
    };
    Ok(HeapSuggestion {
        id: read.id(&row.id)?,
        heap_id: read.id(&row.heap_id)?,
        run_id: read.id(&row.run_id)?,
        in_review: row.in_review,
        created_by: read.id(&row.created_by)?,
        created_at: read.timestamp(row.created_at)?,
        why: SuggestionReason::from_stored(row.why.clone()),
        context,
        links,
        ended,
    })
}
