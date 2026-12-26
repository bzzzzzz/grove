//! The audit log. Insert-only: there is no update or delete function, on purpose.

use domain::audit::{AuditAction, AuditField, EntityType};
use domain::{HeapId, ItemId, RunId, TeamId, Timestamp, UserId};
use sea_orm::{
    ActiveValue::Set, ColumnTrait, Condition, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
};
use std::collections::HashMap;
use uuid::Uuid;

use crate::StoreError;
use crate::codes::{IN_LIST_CHUNK, RowReader, id_to_db, ids_to_db};
use crate::entities::audit_log;
use crate::queries::{after, read_all};

const TABLE: &str = "audit_log";

/// One audit entry. Insert it in the same transaction as the change it describes.
#[derive(Clone, Debug, PartialEq)]
pub struct AuditEntry {
    pub id: Uuid,
    pub team_id: TeamId,
    /// `None` for team-level actions.
    pub heap_id: Option<HeapId>,
    pub actor: UserId,
    pub action: AuditAction,
    pub entity_type: EntityType,
    pub entity_id: Uuid,
    /// Changed fields as `{"field": {"before": …, "after": …}}`, or the created values. Never contains secrets.
    pub diff: serde_json::Value,
    /// The run the change was made in, when an agent made it.
    pub run_id: Option<RunId>,
    pub created_at: Timestamp,
}

/// Records `entry`.
pub async fn insert_audit_entry(db: &impl ConnectionTrait, entry: &AuditEntry) -> Result<(), StoreError> {
    audit_log::Entity::insert(to_row(entry))
        .exec_without_returning(db)
        .await?;
    Ok(())
}

/// The diffs of the changes to the heap's context and links after `since`, oldest first.
pub async fn list_heap_context_changes(
    db: &impl ConnectionTrait,
    heap_id: HeapId,
    since: Timestamp,
) -> Result<Vec<serde_json::Value>, StoreError> {
    let query = audit_log::Entity::find()
        .filter(audit_log::Column::HeapId.eq(id_to_db(heap_id)))
        .filter(audit_log::Column::Action.eq(AuditAction::HeapContextUpdated.code()))
        .filter(audit_log::Column::CreatedAt.gt(since.as_millis()))
        .order_by_asc(audit_log::Column::CreatedAt)
        .order_by_asc(audit_log::Column::Id);
    let entries = read_all(db, query, to_entry).await?;
    Ok(entries.into_iter().map(|entry| entry.diff).collect())
}

fn to_row(entry: &AuditEntry) -> audit_log::ActiveModel {
    audit_log::ActiveModel {
        id: Set(id_to_db(entry.id)),
        team_id: Set(id_to_db(entry.team_id)),
        heap_id: Set(entry.heap_id.map(id_to_db)),
        actor_user_id: Set(id_to_db(entry.actor)),
        action: Set(entry.action.code().to_owned()),
        entity_type: Set(entry.entity_type.code().to_owned()),
        entity_id: Set(id_to_db(entry.entity_id)),
        diff: Set(entry.diff.to_string()),
        run_id: Set(entry.run_id.map(id_to_db)),
        created_at: Set(entry.created_at.as_millis()),
    }
}

/// Which part of a team's log to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuditScope<'a> {
    /// Everything recorded about one heap and what is in it.
    Heap(HeapId),
    /// What is recorded about the team itself, its members, and its heaps as wholes (created, renamed, archived,
    /// context changed), but not what happens inside the heaps, which [`AuditScope::Heap`] reads.
    Team(TeamId),
    /// Everything recorded about one entity in any heap of the given teams, each team's entries limited to the actions
    /// listed with it, so an item's history follows it when it moves to another heap, of its team or another
    /// (architecture.md, Data model, Audit log). Entries recorded outside the heaps, such as a membership's, are left
    /// out, as they are from [`AuditScope::Heap`]. The query's own `actions` still apply to every team.
    Entity {
        entity_id: Uuid,
        teams: &'a [(TeamId, Vec<AuditAction>)],
    },
    /// Everything recorded about several heaps and what is in them, as [`AuditScope::Heap`] reads one. The heaps come
    /// in groups, a team's each, with the actions to read for that group. The query's own `actions` still apply to
    /// every group.
    Heaps(&'a [(Vec<HeapId>, Vec<AuditAction>)]),
}

/// Position after which a page of audit entries starts: the last entry of the previous page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuditCursor {
    pub created_at: Timestamp,
    pub id: Uuid,
}

/// What to read from the log: newest first, `limit` entries of `actions` in `scope` after `after`, about
/// `entity_id` only when it is given.
#[derive(Clone, Copy, Debug)]
pub struct AuditQuery<'a> {
    pub scope: AuditScope<'a>,
    pub entity_id: Option<Uuid>,
    /// Only entries of these actions. Empty reads nothing.
    pub actions: &'a [AuditAction],
    pub after: Option<AuditCursor>,
    pub limit: u64,
}

/// The entries `query` asks for, newest first; entries made in the same millisecond come in reverse order of their
/// IDs, which is the reverse order they were made in.
///
/// [`AuditScope::Heaps`] is read in one query per [`IN_LIST_CHUNK`] heaps, each with the same filters, order, cursor
/// and `limit`, and the rows merged in that order. Groups with the same actions are joined first, so their action
/// lists don't add up in the bound parameters.
pub async fn list_audit_entries(
    db: &impl ConnectionTrait,
    query: AuditQuery<'_>,
) -> Result<Vec<AuditEntry>, StoreError> {
    if query.actions.is_empty() {
        return Ok(Vec::new());
    }
    let scope = match query.scope {
        AuditScope::Heaps(groups) => return list_heaps_entries(db, &query, groups).await,
        AuditScope::Heap(heap_id) => Condition::all().add(audit_log::Column::HeapId.eq(id_to_db(heap_id))),
        AuditScope::Team(team_id) => Condition::all()
            .add(audit_log::Column::TeamId.eq(id_to_db(team_id)))
            .add(
                Condition::any()
                    .add(audit_log::Column::HeapId.is_null())
                    .add(audit_log::Column::EntityType.eq(EntityType::Heap.code())),
            ),
        AuditScope::Entity { entity_id, teams } => Condition::all()
            .add(audit_log::Column::HeapId.is_not_null())
            .add(audit_log::Column::EntityId.eq(id_to_db(entity_id)))
            .add(teams.iter().fold(Condition::any(), |any, (team_id, actions)| {
                any.add(
                    Condition::all()
                        .add(audit_log::Column::TeamId.eq(id_to_db(*team_id)))
                        .add(audit_log::Column::Action.is_in(actions.iter().map(|action| action.code()))),
                )
            })),
    };
    read_entries(db, &query, scope).await
}

/// The entries of `query` in the heaps of `groups`, as [`list_audit_entries`] reads them.
async fn list_heaps_entries(
    db: &impl ConnectionTrait,
    query: &AuditQuery<'_>,
    groups: &[(Vec<HeapId>, Vec<AuditAction>)],
) -> Result<Vec<AuditEntry>, StoreError> {
    // Groups come a team's each, but their actions are a role's, so joining them leaves a group or two.
    let mut joined: Vec<(Vec<HeapId>, &[AuditAction])> = Vec::new();
    for (heaps, actions) in groups {
        match joined.iter_mut().find(|(_, joined)| *joined == actions.as_slice()) {
            Some((joined, _)) => joined.extend_from_slice(heaps),
            None => joined.push((heaps.clone(), actions)),
        }
    }
    let mut entries = Vec::new();
    for (heaps, actions) in &joined {
        for chunk in heaps.chunks(IN_LIST_CHUNK) {
            let scope = Condition::all()
                .add(audit_log::Column::HeapId.is_in(ids_to_db(chunk)))
                .add(audit_log::Column::Action.is_in(actions.iter().map(|action| action.code())));
            entries.extend(read_entries(db, query, scope).await?);
        }
    }
    entries.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.id.cmp(&a.id)));
    entries.truncate(usize::try_from(query.limit).unwrap_or(usize::MAX));
    Ok(entries)
}

/// The entries of `query` within `scope`, which stands in for `query.scope`.
async fn read_entries(
    db: &impl ConnectionTrait,
    query: &AuditQuery<'_>,
    scope: Condition,
) -> Result<Vec<AuditEntry>, StoreError> {
    let mut select = audit_log::Entity::find()
        .filter(audit_log::Column::Action.is_in(query.actions.iter().map(|action| action.code())))
        .filter(scope);
    if let Some(entity_id) = query.entity_id {
        select = select.filter(audit_log::Column::EntityId.eq(id_to_db(entity_id)));
    }
    if let Some(cursor) = query.after {
        let created_at = cursor.created_at.as_millis();
        select = select.filter(after(
            audit_log::Column::CreatedAt,
            created_at,
            audit_log::Column::Id,
            cursor.id,
        ));
    }
    let query = select
        .order_by_desc(audit_log::Column::CreatedAt)
        .order_by_desc(audit_log::Column::Id)
        .limit(query.limit);
    read_all(db, query, to_entry).await
}

/// The title each of `item_ids` had when it left `team_id`, from the `item_title` its latest `item_moved` entry in that
/// team recorded. An item that never left the team, or left before the entry recorded it, is absent.
///
/// Items are never deleted and a move is the only way out of a team, so the latest `item_moved` entry of an item that
/// is no longer in the team is the one that took it out. Size assumption: a page of the log names a handful of such
/// items, each moved out a few times.
pub async fn list_left_item_titles(
    db: &impl ConnectionTrait,
    team_id: TeamId,
    item_ids: &[ItemId],
) -> Result<HashMap<ItemId, String>, StoreError> {
    if item_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = audit_log::Entity::find()
        .filter(audit_log::Column::TeamId.eq(id_to_db(team_id)))
        .filter(audit_log::Column::Action.eq(AuditAction::ItemMoved.code()))
        .filter(audit_log::Column::EntityId.is_in(ids_to_db(item_ids)))
        .order_by_desc(audit_log::Column::CreatedAt)
        .order_by_desc(audit_log::Column::Id)
        .all(db)
        .await?;
    let mut titles = HashMap::new();
    let mut seen = std::collections::HashSet::new();
    for entry in rows.into_iter().map(to_entry) {
        let entry = entry?;
        let item_id = ItemId::from_uuid(entry.entity_id);
        // Only the latest entry of an item counts, whether or not it has a title.
        if !seen.insert(item_id) {
            continue;
        }
        if let Some(title) = entry
            .diff
            .get(AuditField::ItemTitle.code())
            .and_then(serde_json::Value::as_str)
        {
            titles.insert(item_id, title.to_owned());
        }
    }
    Ok(titles)
}

fn to_entry(row: audit_log::Model) -> Result<AuditEntry, StoreError> {
    let read = RowReader::new(TABLE, &row.id);
    let action = read.code("action", &row.action, AuditAction::from_code)?;
    let entity_type = read.code("entity type", &row.entity_type, EntityType::from_code)?;
    let diff = serde_json::from_str(&row.diff).map_err(|e| read.corrupt(format!("diff is not JSON: {e}")))?;
    Ok(AuditEntry {
        id: read.uuid(&row.id)?,
        team_id: read.id(&row.team_id)?,
        heap_id: read.optional_id(row.heap_id.as_deref())?,
        actor: read.id(&row.actor_user_id)?,
        action,
        entity_type,
        entity_id: read.uuid(&row.entity_id)?,
        diff,
        run_id: read.optional_id(row.run_id.as_deref())?,
        created_at: read.timestamp(row.created_at)?,
    })
}
