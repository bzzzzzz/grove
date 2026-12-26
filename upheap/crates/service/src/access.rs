//! Resource scoping shared by the use cases: what the caller may reach is what belongs to their teams.

use std::collections::{BTreeSet, HashMap};

use domain::heap::Heap;
use domain::item::Item;
use domain::team::{Membership, Team};
use domain::user::User;
use domain::{HeapId, ItemId, TeamId, UserId};
use store::{ConnectionTrait, StoreError};

use crate::sight::Sight;
use crate::{Principal, ServiceError};

/// Resolves `heap_id` to its team and checks the heap is in a team of the caller.
///
/// A heap of another team, or one the caller doesn't see ([`crate::Sees`]), gets [`ServiceError::NotFound`], exactly like
/// a missing heap, so IDs can't be probed.
pub(crate) async fn authorize_heap(
    db: &impl ConnectionTrait,
    principal: Principal,
    heap_id: HeapId,
) -> Result<Heap, ServiceError> {
    let heap = read_heap(db, heap_id).await?;
    authorize_team(db, principal, heap.team_id).await?;
    if !Sight::of(db, principal).await?.has_heap(heap.id) {
        return Err(ServiceError::NotFound);
    }
    Ok(heap)
}

/// For writes to a heap's items and tags: [`authorize_heap`], and refuses the write if the heap is archived.
pub(crate) async fn authorize_heap_write(
    db: &impl ConnectionTrait,
    principal: Principal,
    heap_id: HeapId,
) -> Result<Heap, ServiceError> {
    let heap = authorize_heap(db, principal, heap_id).await?;
    ensure_active(&heap)?;
    Ok(heap)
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
    let membership = store::teams::find_membership(db, team_id, principal.user_id)
        .await?
        .ok_or(ServiceError::NotFound)?;
    if !Sight::of(db, principal).await?.has_team(team_id) {
        return Err(ServiceError::NotFound);
    }
    Ok(membership)
}

/// Writes to an archived heap are refused for everyone.
pub(crate) const fn ensure_active(heap: &Heap) -> Result<(), ServiceError> {
    if heap.is_archived() {
        return Err(ServiceError::HeapArchived { heap_id: heap.id });
    }
    Ok(())
}

/// The caller's own user. A caller that is gone isn't signed in any more.
pub(crate) async fn read_caller(db: &impl ConnectionTrait, user_id: UserId) -> Result<User, ServiceError> {
    store::users::find_user(db, user_id)
        .await?
        .ok_or(ServiceError::Unauthenticated)
}

/// The item `item_id`, whoever's it is: the caller of this still authorizes its heap.
pub(crate) async fn read_item(db: &impl ConnectionTrait, item_id: ItemId) -> Result<Item, ServiceError> {
    store::items::find_item(db, item_id)
        .await?
        .ok_or(ServiceError::NotFound)
}

/// The heap `heap_id`, whoever's it is, for one the caller is known to reach.
pub(crate) async fn read_heap(db: &impl ConnectionTrait, heap_id: HeapId) -> Result<Heap, ServiceError> {
    store::heaps::find_heap(db, heap_id)
        .await?
        .ok_or(ServiceError::NotFound)
}

/// The team `team_id`, whoever's it is, for one the caller is known to reach.
pub(crate) async fn read_team(db: &impl ConnectionTrait, team_id: TeamId) -> Result<Team, ServiceError> {
    store::teams::find_team(db, team_id)
        .await?
        .ok_or(ServiceError::NotFound)
}

/// The users `ids` names, by ID.
pub(crate) async fn load_users(
    db: &impl ConnectionTrait,
    ids: &BTreeSet<UserId>,
) -> Result<HashMap<UserId, User>, StoreError> {
    let ids: Vec<UserId> = ids.iter().copied().collect();
    let users = store::users::list_users(db, &ids).await?;
    Ok(users.into_iter().map(|user| (user.id, user)).collect())
}

/// The items `ids` names, by ID.
pub(crate) async fn load_items(db: &impl ConnectionTrait, ids: &[ItemId]) -> Result<HashMap<ItemId, Item>, StoreError> {
    let items = store::items::list_items_by_ids(db, ids).await?;
    Ok(items.into_iter().map(|item| (item.id, item)).collect())
}
