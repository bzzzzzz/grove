//! Teams as their owner sees them. Changing teams is in `manage`.

mod manage;

use domain::audit::{AuditAction, EntityType};
use domain::heap::{Heap, HeapPriority};
use domain::permission::{HeapAction, TeamAction, allowed_heap_actions, allowed_team_actions};
use domain::team::Team;
use domain::{HeapId, TeamId, Timestamp, UserId};
pub use manage::TeamPatch;
use store::ConnectionTrait;
use store::audit::NewAuditEntry;
use uuid::Uuid;

use crate::access::authorize_team;
use crate::items::{ItemOrigin, count_open_items};
use crate::{Principal, ServiceError, Services};

/// A team as its owner sees it.
#[derive(Debug)]
pub struct TeamDetail {
    pub team: Team,
    /// By name, archived ones included.
    pub heaps: Vec<HeapView>,
    pub allowed_actions: Vec<TeamAction>,
}

/// A heap with what the caller may do with it.
#[derive(Debug)]
pub struct HeapView {
    pub heap: Heap,
    /// Items its list shows by default, before filters: open and in progress ones.
    pub open_count: u32,
    /// What the caller may do with the heap.
    pub allowed_actions: Vec<HeapAction>,
    /// The caller's own priority for the heap.
    pub priority: HeapPriority,
    /// The note the heap was made from. Read for one heap, `None` in lists, which don't look it up.
    pub origin: Option<ItemOrigin>,
}

/// `heap` as the caller sees it, with its open items counted at `now`.
pub(crate) async fn load_heap_view(
    db: &impl ConnectionTrait,
    heap: Heap,
    user_id: UserId,
    now: Timestamp,
) -> Result<HeapView, ServiceError> {
    let open_count = count_heap_open_items(db, heap.id, now).await?;
    let priority = load_heap_priority(db, user_id, heap.id).await?;
    with_origin(db, to_heap_view(heap, open_count, priority)).await
}

/// `view` with the note its heap was made from. The note is in the heap's team, so whoever sees the heap sees it.
pub(crate) async fn with_origin(db: &impl ConnectionTrait, mut view: HeapView) -> Result<HeapView, ServiceError> {
    let Some(origin_id) = view.heap.origin_id else {
        return Ok(view);
    };
    let Some(item) = store::items::find_item(db, origin_id).await? else {
        return Ok(view);
    };
    let heap = store::heaps::find_heap(db, item.heap_id)
        .await?
        .ok_or(ServiceError::NotFound)?;
    let team = store::teams::find_team(db, heap.team_id)
        .await?
        .ok_or(ServiceError::NotFound)?;
    view.origin = Some(ItemOrigin { item, heap, team });
    Ok(view)
}

/// `user_id`'s priority for `heap_id`: the default until they set one.
pub(crate) async fn load_heap_priority(
    db: &impl ConnectionTrait,
    user_id: UserId,
    heap_id: HeapId,
) -> Result<HeapPriority, ServiceError> {
    Ok(store::heap_priorities::list_heap_priorities(db, user_id, &[heap_id])
        .await?
        .get(&heap_id)
        .copied()
        .unwrap_or(HeapPriority::DEFAULT))
}

/// How many open items `heap_id` has (see [`HeapView::open_count`]).
pub(crate) async fn count_heap_open_items(
    db: &impl ConnectionTrait,
    heap_id: HeapId,
    now: Timestamp,
) -> Result<u32, ServiceError> {
    Ok(count_open_items(db, &[heap_id], now)
        .await?
        .get(&heap_id)
        .copied()
        .unwrap_or(0))
}

/// `heap` as the caller sees it, with `open_count` already counted and the caller's `priority` loaded and its
pub(crate) fn to_heap_view(heap: Heap, open_count: u32, priority: HeapPriority) -> HeapView {
    HeapView {
        open_count,
        priority,
        allowed_actions: allowed_heap_actions(&heap),
        heap,
        origin: None,
    }
}

/// `heaps`, in the same order, as `user_id` sees them, with their open items counted in one
/// query and their priorities in another.
pub(crate) async fn load_heap_views(
    db: &impl ConnectionTrait,
    heaps: Vec<Heap>,
    user_id: UserId,
    now: Timestamp,
) -> Result<Vec<HeapView>, ServiceError> {
    let ids: Vec<HeapId> = heaps.iter().map(|heap| heap.id).collect();
    let open_counts = count_open_items(db, &ids, now).await?;
    let priorities = store::heap_priorities::list_heap_priorities(db, user_id, &ids).await?;
    Ok(heaps
        .into_iter()
        .map(|heap| {
            let open_count = open_counts.get(&heap.id).copied().unwrap_or(0);
            let priority = priorities.get(&heap.id).copied().unwrap_or(HeapPriority::DEFAULT);
            to_heap_view(heap, open_count, priority)
        })
        .collect())
}

impl Services {
    /// The team with its heaps. A team that isn't the caller's gets [`ServiceError::NotFound`].
    pub async fn load_team(&self, principal: Principal, team_id: TeamId) -> Result<TeamDetail, ServiceError> {
        authorize_team(&self.db, principal, team_id).await?;
        let team = store::teams::find_team(&self.db, team_id)
            .await?
            .ok_or(ServiceError::NotFound)?;
        load_team_detail(&self.db, principal, team, self.now()).await
    }

    #[allow(clippy::too_many_arguments)] // Every field of the entry differs between callers.
    pub(crate) fn team_audit_entry(
        &self,
        principal: Principal,
        team_id: TeamId,
        action: AuditAction,
        entity_type: EntityType,
        entity_id: Uuid,
        diff: serde_json::Value,
        now: Timestamp,
    ) -> NewAuditEntry {
        NewAuditEntry {
            id: self.new_id(now),
            team_id,
            heap_id: None,
            actor: principal.user_id,
            action,
            entity_type,
            entity_id,
            diff,
            run_id: None,
            created_at: now,
        }
    }
}

/// The team as the caller sees it. Fails with [`ServiceError::NotFound`] if the team isn't the caller's.
pub(super) async fn load_team_detail(
    db: &impl ConnectionTrait,
    principal: Principal,
    team: Team,
    now: Timestamp,
) -> Result<TeamDetail, ServiceError> {
    authorize_team(db, principal, team.id).await?;
    let heaps = store::heaps::list_heaps_for_teams(db, &[team.id]).await?;
    let heaps = load_heap_views(db, heaps, principal.user_id, now).await?;
    Ok(TeamDetail {
        allowed_actions: allowed_team_actions(&team),
        team,
        heaps,
    })
}
