//! Resource scoping shared by the use cases: what the caller may reach is what belongs to their teams.

use domain::heap::Heap;
use domain::team::Membership;
use domain::{HeapId, TeamId};
use store::ConnectionTrait;

use crate::{Principal, ServiceError};

/// A heap the caller may act on, because it is in a team of theirs.
pub(crate) struct HeapAccess {
    pub heap: Heap,
}

/// Resolves `heap_id` to its team and checks the heap is in a team of the caller.
///
/// A heap of another team gets [`ServiceError::NotFound`], exactly like a missing heap, so IDs can't be probed.
pub(crate) async fn authorize_heap(
    db: &impl ConnectionTrait,
    principal: Principal,
    heap_id: HeapId,
) -> Result<HeapAccess, ServiceError> {
    let heap = store::heaps::find_heap(db, heap_id)
        .await?
        .ok_or(ServiceError::NotFound)?;
    authorize_team(db, principal, heap.team_id).await?;
    Ok(HeapAccess { heap })
}

/// For writes to a heap's items and tags: [`authorize_heap`], and refuses the write if the heap is archived.
pub(crate) async fn authorize_heap_write(
    db: &impl ConnectionTrait,
    principal: Principal,
    heap_id: HeapId,
) -> Result<HeapAccess, ServiceError> {
    let access = authorize_heap(db, principal, heap_id).await?;
    ensure_active(&access.heap)?;
    Ok(access)
}

/// For a write that reaches every heap of a team (its tags or its heap tree): checks the team is the caller's, and
/// reads its heaps, archived ones included, in heap ID order.
pub(crate) async fn authorize_team_write(
    db: &impl ConnectionTrait,
    principal: Principal,
    team_id: TeamId,
) -> Result<Vec<Heap>, ServiceError> {
    authorize_team(db, principal, team_id).await?;
    let mut heaps = store::heaps::list_heaps_for_teams(db, &[team_id]).await?;
    heaps.sort_by_key(|heap| heap.id);
    Ok(heaps)
}

/// Loads the caller's membership in `team_id`.
///
/// A team the caller doesn't belong to gets [`ServiceError::NotFound`], exactly like a missing team.
pub(crate) async fn authorize_team(
    db: &impl ConnectionTrait,
    principal: Principal,
    team_id: TeamId,
) -> Result<Membership, ServiceError> {
    store::teams::find_membership(db, team_id, principal.user_id)
        .await?
        .ok_or(ServiceError::NotFound)
}

/// Writes to an archived heap are refused for everyone.
pub(crate) const fn ensure_active(heap: &Heap) -> Result<(), ServiceError> {
    if heap.is_archived() {
        return Err(ServiceError::HeapArchived { heap_id: heap.id });
    }
    Ok(())
}
