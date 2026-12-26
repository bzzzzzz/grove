//! Heaps and their ranking policy.

use domain::handle::Handle;
use domain::heap::{Heap, HeapLink, HeapPolicy};
use domain::text::{Context, Name};
use domain::weight::Weight;
use domain::{HeapId, ItemId, TagId, TeamId, Timestamp, Version};
use sea_orm::{
    ActiveValue::Set, ColumnTrait, Condition, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
    QueryTrait,
};

use crate::StoreError;
use crate::codes::{IN_LIST_CHUNK, RowReader, id_to_db, ids_to_db, version_to_db};
use crate::entities::{heaps, items};
use crate::queries::{read_all, read_in, read_one, write_where};

const TABLE: &str = "heaps";

/// Inserts `heap`. Fails with [`StoreError::Duplicate`] when another heap of the team has its slug.
pub async fn insert_heap(db: &impl ConnectionTrait, heap: &Heap, created_at: Timestamp) -> Result<(), StoreError> {
    let row = heaps::ActiveModel {
        id: Set(id_to_db(heap.id)),
        team_id: Set(id_to_db(heap.team_id)),
        origin_id: Set(heap.origin_id.map(id_to_db)),
        created_at: Set(created_at.as_millis()),
        ..changing_to_row(heap)?
    };
    heaps::Entity::insert(row).exec_without_returning(db).await?;
    Ok(())
}

pub async fn find_heap(db: &impl ConnectionTrait, id: HeapId) -> Result<Option<Heap>, StoreError> {
    read_one(db, heaps::Entity::find_by_id(id_to_db(id)), to_heap).await
}

/// The heaps with the given ids; an id with no heap is left out. The order is not defined.
pub async fn find_heaps(db: &impl ConnectionTrait, ids: &[HeapId]) -> Result<Vec<Heap>, StoreError> {
    read_in(db, heaps::Entity::find(), heaps::Column::Id, ids, to_heap).await
}

/// The heap of `team_id` with `slug`, or `None` if the team has none.
pub async fn find_heap_by_slug(
    db: &impl ConnectionTrait,
    team_id: TeamId,
    slug: &Handle,
) -> Result<Option<Heap>, StoreError> {
    find_in_team(db, team_id, heaps::Column::Slug.eq(slug.as_str())).await
}

/// The team's root heap, the one with no parent, or `None` if the team has none.
pub async fn find_root_heap(db: &impl ConnectionTrait, team_id: TeamId) -> Result<Option<Heap>, StoreError> {
    find_in_team(db, team_id, heaps::Column::ParentId.is_null()).await
}

/// The one heap of `team_id` that `which` holds for.
async fn find_in_team(
    db: &impl ConnectionTrait,
    team_id: TeamId,
    which: sea_orm::sea_query::Expr,
) -> Result<Option<Heap>, StoreError> {
    let query = heaps::Entity::find()
        .filter(heaps::Column::TeamId.eq(id_to_db(team_id)))
        .filter(which);
    read_one(db, query, to_heap).await
}

/// Writes the slug, name, context, links, prepare setting, weights, parent and archive state if the stored row still has version `expected`, and
/// returns the heap with its new version. Returns `None` when the stored version differs, and fails with
/// [`StoreError::Duplicate`] when another heap of the team has the slug.
pub async fn update_heap(
    db: &impl ConnectionTrait,
    heap: &Heap,
    expected: Version,
) -> Result<Option<Heap>, StoreError> {
    let id = id_to_db(heap.id);
    let saved = Heap {
        version: expected.next(),
        ..heap.clone()
    };
    let unchanged = Condition::all()
        .add(heaps::Column::Id.eq(id.as_str()))
        .add(heaps::Column::Version.eq(version_to_db(expected, TABLE, &id)?));
    let written = write_where(db, changing_to_row(&saved)?, unchanged).await?;
    Ok(written.then_some(saved))
}

/// Every heap of the given teams, archived ones included, ordered by name.
pub async fn list_heaps_for_teams(db: &impl ConnectionTrait, team_ids: &[TeamId]) -> Result<Vec<Heap>, StoreError> {
    let query = heaps::Entity::find()
        .filter(heaps::Column::TeamId.is_in(ids_to_db(team_ids)))
        .order_by_asc(heaps::Column::Name)
        .order_by_asc(heaps::Column::Id);
    read_all(db, query, to_heap).await
}

/// The heaps made from any of `origins` (their `origin_id` is one of them), oldest first.
pub async fn list_heaps_made_from(db: &impl ConnectionTrait, origins: &[ItemId]) -> Result<Vec<Heap>, StoreError> {
    let found = read_in(
        db,
        heaps::Entity::find(),
        heaps::Column::OriginId,
        origins,
        with_creation,
    )
    .await?;
    Ok(oldest_first(found))
}

/// The heaps made from an item that is in one of `heap_ids`, oldest first.
pub async fn list_heaps_made_from_items_in(
    db: &impl ConnectionTrait,
    heap_ids: &[HeapId],
) -> Result<Vec<Heap>, StoreError> {
    let mut found = Vec::new();
    for chunk in heap_ids.chunks(IN_LIST_CHUNK) {
        let in_heaps = items::Entity::find()
            .select_only()
            .column(items::Column::Id)
            .filter(items::Column::HeapId.is_in(ids_to_db(chunk)));
        let query = heaps::Entity::find().filter(heaps::Column::OriginId.in_subquery(in_heaps.into_query()));
        found.extend(read_all(db, query, with_creation).await?);
    }
    Ok(oldest_first(found))
}

/// A heap with when it was made, which [`Heap`] doesn't hold.
fn with_creation(row: heaps::Model) -> Result<(i64, Heap), StoreError> {
    Ok((row.created_at, to_heap(row)?))
}

fn oldest_first(mut heaps: Vec<(i64, Heap)>) -> Vec<Heap> {
    heaps.sort_by_key(|(created_at, heap)| (*created_at, heap.id));
    heaps.into_iter().map(|(_, heap)| heap).collect()
}

/// The columns that change after a heap is made.
fn changing_to_row(heap: &Heap) -> Result<heaps::ActiveModel, StoreError> {
    Ok(heaps::ActiveModel {
        slug: Set(heap.slug.as_str().to_owned()),
        name: Set(heap.name.as_str().to_owned()),
        need_weight: Set(weight_to_db(heap.policy.need_weight)),
        age_weight: Set(weight_to_db(heap.policy.age_weight)),
        deadline_weight: Set(weight_to_db(heap.policy.deadline_weight)),
        value_weight: Set(weight_to_db(heap.policy.value_weight)),
        tags_weight: Set(weight_to_db(heap.policy.tags_weight)),
        tag_order: Set(tag_order_to_db(&heap.tag_order)),
        context: Set(heap.context.as_ref().map(|c| c.as_str().to_owned())),
        links: Set(links_to_db(&heap.links)),
        agents_prepare: Set(heap.agents_prepare),
        archived_at: Set(heap.archived_at.map(Timestamp::as_millis)),
        parent_id: Set(heap.parent_id.map(id_to_db)),
        archived_with_id: Set(heap.archived_with_id.map(id_to_db)),
        version: Set(version_to_db(heap.version, TABLE, &id_to_db(heap.id))?),
        ..Default::default()
    })
}

fn to_heap(row: heaps::Model) -> Result<Heap, StoreError> {
    let read = RowReader::new(TABLE, &row.id);
    Ok(Heap {
        id: read.id(&row.id)?,
        team_id: read.id(&row.team_id)?,
        slug: read.handle(&row.slug)?,
        name: read.parsed(Name::parse(&row.name))?,
        policy: HeapPolicy {
            need_weight: read.weight(row.need_weight)?,
            age_weight: read.weight(row.age_weight)?,
            deadline_weight: read.weight(row.deadline_weight)?,
            value_weight: read.weight(row.value_weight)?,
            tags_weight: read.weight(row.tags_weight)?,
        },
        tag_order: tag_order_from_db(&read, row.tag_order.as_deref())?,
        context: read.optional_text(row.context.as_deref(), Context::parse)?,
        links: links_from_db(&read, row.links.as_deref())?,
        agents_prepare: row.agents_prepare,
        origin_id: read.optional_id(row.origin_id.as_deref())?,
        archived_at: read.optional_timestamp(row.archived_at)?,
        parent_id: read.optional_id(row.parent_id.as_deref())?,
        archived_with_id: read.optional_id(row.archived_with_id.as_deref())?,
        version: read.version(row.version)?,
    })
}

/// The column's value for `order`: `NULL` for an empty order, otherwise a JSON list of tag IDs.
fn tag_order_to_db(order: &[TagId]) -> Option<String> {
    if order.is_empty() {
        return None;
    }
    Some(serde_json::to_string(&ids_to_db(order)).unwrap_or_else(|_| "[]".to_owned()))
}

fn tag_order_from_db(read: &RowReader<'_>, raw: Option<&str>) -> Result<Vec<TagId>, StoreError> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    let ids: Vec<String> =
        serde_json::from_str(raw).map_err(|e| read.corrupt(format!("tag order is not a list: {e}")))?;
    ids.iter().map(|id| read.id(id)).collect()
}

/// The column's value for `links`: `NULL` for none, otherwise a JSON list of `{"name", "url"}`.
fn links_to_db(links: &[HeapLink]) -> Option<String> {
    if links.is_empty() {
        return None;
    }
    let stored: Vec<serde_json::Value> = links
        .iter()
        .map(|link| serde_json::json!({ "name": link.name(), "url": link.url() }))
        .collect();
    Some(serde_json::Value::Array(stored).to_string())
}

fn links_from_db(read: &RowReader<'_>, raw: Option<&str>) -> Result<Vec<HeapLink>, StoreError> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    #[derive(serde::Deserialize)]
    struct Stored {
        name: String,
        url: String,
    }
    let stored: Vec<Stored> =
        serde_json::from_str(raw).map_err(|e| read.corrupt(format!("links are not a list: {e}")))?;
    stored
        .iter()
        .map(|link| read.parsed(HeapLink::parse(&link.name, &link.url)))
        .collect()
}

fn weight_to_db(weight: Weight) -> i32 {
    i32::from(weight.get())
}
