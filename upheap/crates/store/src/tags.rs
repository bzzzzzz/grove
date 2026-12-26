//! Tags. A tag is owned by a heap or by a team: exactly one of `heap_id` and `team_id` is set, which reading a row
//! checks. Every lookup that comes from a request is scoped by heap, to its own tags and its team's, so a tag ID
//! from another heap or another team finds nothing. Tags are never deleted; there is no delete function, on purpose.
//!
//! A heap tag merged into a team tag keeps its row (`merged_into` is the team tag) so the history still names it, but
//! every function here but [`list_tags_for_history`] leaves it out, as if it were unknown.

use domain::tag::{Tag, TagColor, TagDescription, TagName, TagOwner};
use domain::{HeapId, TagId, TeamId, Version};
use sea_orm::sea_query::{Expr, ExprTrait};
use sea_orm::{
    ActiveValue::Set, ColumnTrait, Condition, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, Select,
};

use crate::StoreError;
use crate::codes::{RowReader, id_to_db, ids_to_db, version_to_db};
use crate::entities::{heaps, tags};
use crate::queries::{read_all, read_in, read_one, write_where};

const TABLE: &str = "tags";

/// Inserts a new tag. Fails with [`StoreError::Duplicate`] when its owner already has a tag with that name,
/// ignoring case.
pub async fn insert_tag(db: &impl ConnectionTrait, tag: &Tag) -> Result<(), StoreError> {
    tags::Entity::insert(to_row(tag)?).exec_without_returning(db).await?;
    Ok(())
}

pub async fn find_tag(db: &impl ConnectionTrait, id: TagId) -> Result<Option<Tag>, StoreError> {
    read_one(
        db,
        tags::Entity::find_by_id(id_to_db(id)).filter(tags::Column::MergedInto.is_null()),
        to_tag,
    )
    .await
}

/// The tags in use: not merged into another.
fn in_use() -> Select<tags::Entity> {
    tags::Entity::find().filter(tags::Column::MergedInto.is_null())
}

async fn list_by_name(db: &impl ConnectionTrait, tags: Select<tags::Entity>) -> Result<Vec<Tag>, StoreError> {
    let query = tags.order_by_asc(tags::Column::NameKey).order_by_asc(tags::Column::Id);
    read_all(db, query, to_tag).await
}

/// The heap's tag called `name`, ignoring case.
pub async fn find_tag_by_name(
    db: &impl ConnectionTrait,
    heap_id: HeapId,
    name: &TagName,
) -> Result<Option<Tag>, StoreError> {
    let query = in_use()
        .filter(tags::Column::HeapId.eq(id_to_db(heap_id)))
        .filter(tags::Column::NameKey.eq(name.to_key()));
    read_one(db, query, to_tag).await
}

/// The tags a heap's tag list holds: the heap's own and its team's. `None` if the heap doesn't exist.
async fn of_heap(db: &impl ConnectionTrait, heap_id: HeapId) -> Result<Option<Condition>, StoreError> {
    let heap = id_to_db(heap_id);
    let Some(row) = heaps::Entity::find_by_id(heap.as_str()).one(db).await? else {
        return Ok(None);
    };
    Ok(Some(
        Condition::any()
            .add(tags::Column::HeapId.eq(heap.as_str()))
            .add(tags::Column::TeamId.eq(row.team_id)),
    ))
}

/// Every tag of `heap_id`: its own and its team's, by name.
pub async fn list_tags(db: &impl ConnectionTrait, heap_id: HeapId) -> Result<Vec<Tag>, StoreError> {
    let Some(of_heap) = of_heap(db, heap_id).await? else {
        return Ok(Vec::new());
    };
    list_by_name(db, in_use().filter(of_heap)).await
}

/// The tags among `ids` that are tags of `heap_id` (its own or its team's), by name. IDs of other heaps' or other
/// teams' tags, or unknown ones, are left out.
pub async fn list_tags_in_heap(
    db: &impl ConnectionTrait,
    heap_id: HeapId,
    ids: impl IntoIterator<Item = &TagId>,
) -> Result<Vec<Tag>, StoreError> {
    let ids: Vec<TagId> = ids.into_iter().copied().collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let Some(of_heap) = of_heap(db, heap_id).await? else {
        return Ok(Vec::new());
    };
    list_by_name(
        db,
        in_use().filter(of_heap).filter(tags::Column::Id.is_in(ids_to_db(&ids))),
    )
    .await
}

/// The team's tag called `name`, ignoring case.
pub async fn find_team_tag_by_name(
    db: &impl ConnectionTrait,
    team_id: TeamId,
    name: &TagName,
) -> Result<Option<Tag>, StoreError> {
    let query = tags::Entity::find()
        .filter(tags::Column::TeamId.eq(id_to_db(team_id)))
        .filter(tags::Column::NameKey.eq(name.to_key()));
    read_one(db, query, to_tag).await
}

/// Every tag of the team itself (not of its heaps), by name.
pub async fn list_team_tags(db: &impl ConnectionTrait, team_id: TeamId) -> Result<Vec<Tag>, StoreError> {
    list_by_name(
        db,
        tags::Entity::find().filter(tags::Column::TeamId.eq(id_to_db(team_id))),
    )
    .await
}

/// The tags in use of `heap_ids` called `name`, ignoring case: at most one per heap.
pub async fn list_heap_tags_named(
    db: &impl ConnectionTrait,
    heap_ids: &[HeapId],
    name: &TagName,
) -> Result<Vec<Tag>, StoreError> {
    let query = in_use().filter(tags::Column::NameKey.eq(name.to_key()));
    read_in(db, query, tags::Column::HeapId, heap_ids, to_tag).await
}

/// Every tag a heap's history may name: the heap's own, merged ones included, and its team's, by name. The only read
/// that sees merged heap tags.
pub async fn list_tags_for_history(db: &impl ConnectionTrait, heap_id: HeapId) -> Result<Vec<Tag>, StoreError> {
    let Some(of_heap) = of_heap(db, heap_id).await? else {
        return Ok(Vec::new());
    };
    list_by_name(db, tags::Entity::find().filter(of_heap)).await
}

/// Marks the heap tags `ids` as merged into the team tag `into`, and bumps their versions.
///
/// A merged tag's `name_key` becomes a space and its own ID: that frees its name for a new heap tag (the unique index
/// is on the key), keeps the key unique per row, and can't match any name looked up, since `TagName::parse` trims, so
/// no real key starts with a space. The name and description stay as they were, for the history.
pub async fn mark_merged(db: &impl ConnectionTrait, ids: &[TagId], into: TagId) -> Result<(), StoreError> {
    for id in ids {
        let id = id_to_db(*id);
        tags::Entity::update_many()
            .col_expr(tags::Column::MergedInto, Expr::value(id_to_db(into)))
            .col_expr(tags::Column::NameKey, Expr::value(format!(" {id}")))
            .col_expr(tags::Column::Version, Expr::col(tags::Column::Version).add(1))
            .filter(tags::Column::Id.eq(id.as_str()))
            .exec(db)
            .await?;
    }
    Ok(())
}

/// Writes `tag` if the stored row still has version `expected`, and returns it with its new version.
///
/// Returns `None` when the stored version differs. Fails with [`StoreError::Duplicate`] when the new name is
/// taken by another tag of the same owner.
pub async fn update_tag(db: &impl ConnectionTrait, tag: &Tag, expected: Version) -> Result<Option<Tag>, StoreError> {
    let saved = Tag {
        version: expected.next(),
        ..tag.clone()
    };
    let mut row = to_row(&saved)?;
    row.id = sea_orm::ActiveValue::NotSet;
    let id = id_to_db(tag.id);
    let unchanged = Condition::all()
        .add(tags::Column::Id.eq(id.as_str()))
        .add(tags::Column::Version.eq(version_to_db(expected, TABLE, &id)?));
    Ok(write_where(db, row, unchanged).await?.then_some(saved))
}

fn to_row(tag: &Tag) -> Result<tags::ActiveModel, StoreError> {
    let id = id_to_db(tag.id);
    let (heap_id, team_id) = match tag.owner {
        TagOwner::Heap(heap) => (Some(id_to_db(heap)), None),
        TagOwner::Team(team) => (None, Some(id_to_db(team))),
    };
    Ok(tags::ActiveModel {
        version: Set(version_to_db(tag.version, TABLE, &id)?),
        id: Set(id),
        heap_id: Set(heap_id),
        team_id: Set(team_id),
        name: Set(tag.name.as_str().to_owned()),
        name_key: Set(tag.name.to_key()),
        description: Set(tag.description.as_ref().map(|d| d.as_str().to_owned())),
        color: Set(tag.color.code().to_owned()),
        created_at: Set(tag.created_at.as_millis()),
        // A tag written through the domain type is in use; `mark_merged` is what merges one.
        merged_into: Set(None),
    })
}

fn to_tag(row: tags::Model) -> Result<Tag, StoreError> {
    let read = RowReader::new(TABLE, &row.id);
    let description = read.optional_text(row.description.as_deref(), TagDescription::parse)?;
    let owner = match (row.heap_id.as_deref(), row.team_id.as_deref()) {
        (Some(heap), None) => TagOwner::Heap(read.id(heap)?),
        (None, Some(team)) => TagOwner::Team(read.id(team)?),
        _ => return Err(read.corrupt("exactly one of heap_id and team_id must be set".to_owned())),
    };
    Ok(Tag {
        id: read.id(&row.id)?,
        owner,
        name: read.parsed(TagName::parse(&row.name))?,
        description,
        color: TagColor::from_code(&row.color).ok_or_else(|| read.corrupt(format!("unknown color {}", row.color)))?,
        created_at: read.timestamp(row.created_at)?,
        version: read.version(row.version)?,
    })
}
