//! Custom parameters with their options and tag links, read for ranking: the data model keeps them, and nothing
//! writes them any more. Parameters and options are archived, never deleted.
//!
//! A parameter is read whole: its row, its options and its tag links. A parameter is owned by a heap or by a team:
//! exactly one of `heap_id` and `team_id` is set, which reading a row checks. A heap uses a team parameter through a
//! `heap_parameters` row, which holds the heap's weight for it. [`list_parameters`] shows a heap its own parameters
//! and the team parameters it uses as one list, so everything that reads a heap's parameters sees the ones it uses
//! as its own.

use std::collections::{BTreeSet, HashMap};

use domain::parameter::{
    ArchivedOption, OptionLabel, Parameter, ParameterName, ParameterOption, ParameterOwner, Weight,
};
use domain::{HeapId, OptionId, ParameterId, TagId, TeamId, Timestamp};
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QuerySelect, Select};

use crate::StoreError;
use crate::codes::{IN_LIST_CHUNK, RowReader, id_to_db};
use crate::entities::{heap_parameter_tags, heap_parameters, parameter_options, parameter_tags, parameters};

const TABLE: &str = "parameters";
const USES_TABLE: &str = "heap_parameters";

/// How a read locks the rows it reads.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lock {
    None,
    /// `FOR SHARE` on MySQL and Postgres: sees the latest committed rows, not the transaction's snapshot.
    Share,
}

fn locked<E: EntityTrait>(query: Select<E>, lock: Lock) -> Select<E> {
    match lock {
        Lock::None => query,
        Lock::Share => query.lock_shared(),
    }
}

/// Every parameter of `heap_id`, archived ones included, by name ignoring case, then by ID: the heap's own, and the
/// team parameters it has a use row for, as the heap sees them. Of a team parameter, `weight` is the heap's, and
/// `archived_at` is the team's, or else the time the heap stopped using it, so a parameter in use in this heap is
/// exactly one that isn't archived.
///
/// Sorted here rather than in SQL, because MySQL and SQLite order text differently by default.
pub async fn list_parameters(db: &impl ConnectionTrait, heap_id: HeapId) -> Result<Vec<Parameter>, StoreError> {
    load_heap(db, heap_id, Lock::None).await
}

/// [`list_parameters`] (the same projection) with a locking read, for item writes that check values against the
/// parameters after locking the heap: on MySQL a plain read would see the snapshot from before the lock was granted.
pub async fn list_parameters_locking(db: &impl ConnectionTrait, heap_id: HeapId) -> Result<Vec<Parameter>, StoreError> {
    load_heap(db, heap_id, Lock::Share).await
}

async fn load_heap(db: &impl ConnectionTrait, heap_id: HeapId, lock: Lock) -> Result<Vec<Parameter>, StoreError> {
    Ok(load_heaps(db, &[heap_id], lock)
        .await?
        .remove(&heap_id)
        .unwrap_or_default())
}

/// The parameters of each of `heap_ids`, as [`list_parameters`] gives one heap's, read per chunk of heap IDs. Every
/// heap asked for has an entry, empty when it has no parameters. A team parameter used by several heaps of a chunk
/// is read once for the chunk and given to each with that heap's weight, stop time and links.
async fn load_heaps(
    db: &impl ConnectionTrait,
    heap_ids: &[HeapId],
    lock: Lock,
) -> Result<HashMap<HeapId, Vec<Parameter>>, StoreError> {
    let mut of_heap: HashMap<HeapId, Vec<Parameter>> = heap_ids.iter().map(|id| (*id, Vec::new())).collect();
    for chunk in heap_ids.chunks(IN_LIST_CHUNK) {
        let ids: Vec<String> = chunk.iter().map(|id| id_to_db(id.as_uuid())).collect();
        let query = parameters::Entity::find().filter(parameters::Column::HeapId.is_in(ids.iter().map(String::as_str)));
        let rows = locked(query, lock).all(db).await?;
        for parameter in assemble(db, rows, lock).await? {
            if let ParameterOwner::Heap(heap_id) = parameter.owner {
                of_heap.entry(heap_id).or_default().push(parameter);
            }
        }

        let uses = locked(
            heap_parameters::Entity::find()
                .filter(heap_parameters::Column::HeapId.is_in(ids.iter().map(String::as_str))),
            lock,
        )
        .all(db)
        .await?;
        if uses.is_empty() {
            continue;
        }
        let used: BTreeSet<&str> = uses.iter().map(|u| u.parameter_id.as_str()).collect();
        let mut team_rows = Vec::new();
        for used in used.into_iter().collect::<Vec<_>>().chunks(IN_LIST_CHUNK) {
            let query = parameters::Entity::find().filter(parameters::Column::Id.is_in(used.iter().copied()));
            team_rows.extend(locked(query, lock).all(db).await?);
        }
        let heap_links = locked(
            heap_parameter_tags::Entity::find()
                .filter(heap_parameter_tags::Column::HeapId.is_in(ids.iter().map(String::as_str)))
                .filter(heap_parameter_tags::Column::RemovedAt.is_null()),
            lock,
        )
        .all(db)
        .await?;
        let team_parameters: HashMap<String, Parameter> = assemble(db, team_rows, lock)
            .await?
            .into_iter()
            .map(|parameter| (id_to_db(parameter.id.as_uuid()), parameter))
            .collect();
        for row in &uses {
            let Some(team_parameter) = team_parameters.get(&row.parameter_id) else {
                continue;
            };
            let heap_use = to_use(row)?;
            let mut team_parameter = team_parameter.clone();
            team_parameter.heap_tags = heap_links
                .iter()
                .filter(|link| link.heap_id == row.heap_id && link.parameter_id == row.parameter_id)
                .map(|link| {
                    let read = RowReader {
                        table: "heap_parameter_tags",
                        id: &link.heap_id,
                    };
                    read.uuid(&link.tag_id).map(TagId::from_uuid)
                })
                .collect::<Result<_, _>>()?;
            team_parameter.weight = heap_use.weight;
            team_parameter.archived_at = team_parameter.archived_at.or(heap_use.stopped_at);
            of_heap.entry(heap_use.heap_id).or_default().push(team_parameter);
        }
    }
    for parameters in of_heap.values_mut() {
        parameters.sort_by_cached_key(|parameter| (parameter.name.to_key(), parameter.id));
    }
    Ok(of_heap)
}

/// The parameters of `rows`, with their options and tag links read with `lock`.
async fn assemble(
    db: &impl ConnectionTrait,
    rows: Vec<parameters::Model>,
    lock: Lock,
) -> Result<Vec<Parameter>, StoreError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
    let (mut options, mut links) = (Vec::new(), Vec::new());
    for chunk in ids.chunks(IN_LIST_CHUNK) {
        options.extend(
            locked(
                parameter_options::Entity::find()
                    .filter(parameter_options::Column::ParameterId.is_in(chunk.iter().copied())),
                lock,
            )
            .all(db)
            .await?,
        );
        links.extend(
            locked(
                parameter_tags::Entity::find()
                    .filter(parameter_tags::Column::ParameterId.is_in(chunk.iter().copied()))
                    .filter(parameter_tags::Column::RemovedAt.is_null()),
                lock,
            )
            .all(db)
            .await?,
        );
    }

    let mut options_of: HashMap<&str, Vec<&parameter_options::Model>> = HashMap::new();
    for option in &options {
        options_of.entry(option.parameter_id.as_str()).or_default().push(option);
    }
    let mut tags_of: HashMap<&str, Vec<&parameter_tags::Model>> = HashMap::new();
    for link in &links {
        tags_of.entry(link.parameter_id.as_str()).or_default().push(link);
    }
    rows.iter()
        .map(|row| {
            to_parameter(
                row,
                options_of.remove(row.id.as_str()).unwrap_or_default(),
                tags_of.remove(row.id.as_str()).unwrap_or_default(),
            )
        })
        .collect()
}

fn to_parameter(
    row: &parameters::Model,
    mut options: Vec<&parameter_options::Model>,
    links: Vec<&parameter_tags::Model>,
) -> Result<Parameter, StoreError> {
    let read = RowReader {
        table: TABLE,
        id: &row.id,
    };
    options.sort_by(|a, b| (a.position, &a.id).cmp(&(b.position, &b.id)));
    let mut in_use = Vec::new();
    let mut archived = Vec::new();
    for option in options {
        let id = OptionId::from_uuid(read.uuid(&option.id)?);
        let label = OptionLabel::parse(&option.label).map_err(|e| read.corrupt(format!("option label: {e}")))?;
        match (option.archived_at, option.replaced_by_option_id.as_deref()) {
            (None, None) => in_use.push(ParameterOption { id, label }),
            (Some(at), Some(by)) => archived.push(ArchivedOption {
                id,
                label,
                archived_at: read.timestamp(at)?,
                replaced_by: OptionId::from_uuid(read.uuid(by)?),
            }),
            _ => {
                return Err(read.corrupt(format!(
                    "option {} must have archived_at and replaced_by_option_id together",
                    option.id
                )));
            }
        }
    }
    archived.sort_by_key(|option| (option.archived_at, option.id));
    let tags = links
        .iter()
        .map(|link| read.uuid(&link.tag_id).map(TagId::from_uuid))
        .collect::<Result<BTreeSet<_>, _>>()?;
    let weight = read.weight(row.weight)?;
    let owner = match (row.heap_id.as_deref(), row.team_id.as_deref()) {
        (Some(heap), None) => ParameterOwner::Heap(HeapId::from_uuid(read.uuid(heap)?)),
        (None, Some(team)) => ParameterOwner::Team(TeamId::from_uuid(read.uuid(team)?)),
        _ => return Err(read.corrupt("exactly one of heap_id and team_id must be set".to_owned())),
    };
    Ok(Parameter {
        id: ParameterId::from_uuid(read.uuid(&row.id)?),
        owner,
        name: ParameterName::parse(&row.name).map_err(|e| read.corrupt(e.to_string()))?,
        weight,
        options: in_use,
        archived_options: archived,
        tags,
        heap_tags: BTreeSet::new(),
        created_at: read.timestamp(row.created_at)?,
        archived_at: read.optional_timestamp(row.archived_at)?,
        version: read.version(row.version)?,
    })
}

/// A heap's use of a team parameter.
struct HeapUse {
    heap_id: HeapId,
    /// The heap's weight for the parameter.
    weight: Weight,
    /// `None` while the heap uses the parameter.
    stopped_at: Option<Timestamp>,
}

fn to_use(row: &heap_parameters::Model) -> Result<HeapUse, StoreError> {
    let read = RowReader {
        table: USES_TABLE,
        id: &row.heap_id,
    };
    Ok(HeapUse {
        heap_id: HeapId::from_uuid(read.uuid(&row.heap_id)?),
        weight: read.weight(row.weight)?,
        stopped_at: read.optional_timestamp(row.stopped_at)?,
    })
}
