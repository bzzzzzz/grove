//! Changing teams: creating and renaming them.

use domain::audit::AuditAction;
use domain::handle::Handle;
use domain::heap::Heap;
use domain::team::{Membership, Team};
use domain::text::Name;
use domain::{HeapId, TeamId, Timestamp, UserId, Version};
use store::{ConnectionTrait, StoreError};

use super::{TeamDetail, load_team_detail};
use crate::access::{authorize_team, read_caller};
use crate::audit::{describe_new_named, diff_names};
use crate::error::{check_version, handle_taken_on_duplicate};
use crate::handles::free_team_slug;
use crate::{Principal, ServiceError, Services, commit};

/// A change to a team's name and slug. `None` leaves it as it is.
#[derive(Clone, Debug, Default)]
pub struct TeamPatch {
    pub name: Option<Name>,
    /// Refused on a personal team, whose slug is its owner's username.
    pub slug: Option<Handle>,
}

impl Services {
    /// Creates a team with the caller as its only member, and its root heap, named and slugged after the team. Without
    /// a `slug`, one is made from the name. Fails with [`ServiceError::HandleTaken`] when the slug is taken, by a team or a username.
    pub async fn create_team(
        &self,
        principal: Principal,
        name: Name,
        slug: Option<Handle>,
    ) -> Result<TeamDetail, ServiceError> {
        let now = self.now();
        let txn = self.begin().await?;
        let slug = match slug {
            Some(slug) => slug,
            None => free_team_slug(&txn, &name).await?,
        };
        let team = Team {
            id: TeamId::from_uuid(self.new_id(now)),
            slug,
            name,
            personal_user: None,
            created_at: now,
            version: Version::INITIAL,
        };

        read_caller(&txn, principal.user_id).await?;
        store::teams::insert_team(&txn, &team)
            .await
            .map_err(handle_taken_on_duplicate)?;
        let root = Heap::new(
            HeapId::from_uuid(self.new_id(now)),
            team.id,
            team.slug.clone(),
            team.name.clone(),
        );
        insert_member_and_root(&txn, &team, principal.user_id, &root).await?;
        self.record_new_team(&txn, principal, &team, &root).await?;
        let detail = load_team_detail(&txn, principal, team, self.now()).await?;
        commit(txn).await?;

        tracing::info!(team_id = %detail.team.id, user_id = %principal.user_id, "team created");
        Ok(detail)
    }

    /// Changes the team's name or slug if it is still at version `expected`. A patch that changes nothing succeeds
    /// without an audit entry, so sending a personal team's stored name back is allowed. A new name or slug fails
    /// with [`domain::team::TeamError::PersonalTeam`] on a personal team, and a slug that is taken with
    /// [`ServiceError::HandleTaken`]. The team's root heap takes the new name and slug in the same transaction.
    pub async fn update_team(
        &self,
        principal: Principal,
        team_id: TeamId,
        patch: TeamPatch,
        expected: Version,
    ) -> Result<TeamDetail, ServiceError> {
        let txn = self.begin().await?;
        authorize_team(&txn, principal, team_id).await?;
        let current = store::teams::find_team(&txn, team_id)
            .await?
            .ok_or(ServiceError::NotFound)?;
        check_version(current.version, expected)?;
        let name = patch.name.filter(|name| *name != current.name);
        let slug = patch.slug.filter(|slug| *slug != current.slug);
        if name.is_none() && slug.is_none() {
            return load_team_detail(&txn, principal, current, self.now()).await;
        }
        current.ensure_shared()?;

        let diff = diff_names((&current.name, &current.slug), name.as_ref(), slug.as_ref());
        let renamed = Team {
            name: name.unwrap_or_else(|| current.name.clone()),
            slug: slug.unwrap_or_else(|| current.slug.clone()),
            ..current.clone()
        };
        let saved = store::teams::update_team(&txn, &renamed, expected)
            .await
            .map_err(handle_taken_on_duplicate)?
            .ok_or(ServiceError::written_since(expected))?;
        let now = self.now();
        let root = store::heaps::find_root_heap(&txn, team_id)
            .await?
            .ok_or(ServiceError::NotFound)?;
        self.follow_team_in_root(&txn, principal, root, &current, &saved, now)
            .await?;
        self.record_team(
            &txn,
            principal,
            team_id,
            AuditAction::TeamUpdated,
            serde_json::Value::Object(diff),
            now,
        )
        .await?;
        let detail = load_team_detail(&txn, principal, saved, self.now()).await?;
        commit(txn).await?;

        tracing::info!(%team_id, user_id = %principal.user_id, "team updated");
        Ok(detail)
    }

    /// Records that `team` was made, with its root heap.
    pub(crate) async fn record_new_team(
        &self,
        txn: &impl ConnectionTrait,
        principal: Principal,
        team: &Team,
        root: &Heap,
    ) -> Result<(), ServiceError> {
        let now = team.created_at;
        let diff = describe_new_named(&team.slug, &team.name);
        self.record_team(txn, principal, team.id, AuditAction::TeamCreated, diff, now)
            .await?;
        let diff = describe_new_named(&root.slug, &root.name);
        self.record_heap(txn, principal, root, AuditAction::HeapCreated, diff, now)
            .await
    }

    /// Carries the team's new name and slug to its root heap. A slug another heap of the
    /// team holds gives the root the first free `-2`, `-3`, ... instead.
    async fn follow_team_in_root(
        &self,
        txn: &store::DatabaseTransaction,
        principal: Principal,
        root: Heap,
        before: &Team,
        after: &Team,
        now: Timestamp,
    ) -> Result<(), ServiceError> {
        let name = (after.name != before.name).then(|| after.name.clone());
        let mut slug = None;
        if after.slug != before.slug {
            let mut free = after.slug.clone();
            let mut n = 1;
            while store::heaps::find_heap_by_slug(txn, after.id, &free)
                .await?
                .is_some_and(|holder| holder.id != root.id)
            {
                n += 1;
                free = after.slug.with_suffix(n);
            }
            slug = Some(free).filter(|slug| *slug != root.slug);
        }
        let diff = diff_names((&root.name, &root.slug), name.as_ref(), slug.as_ref());
        if diff.is_empty() {
            return Ok(());
        }
        let renamed = Heap {
            name: name.unwrap_or_else(|| root.name.clone()),
            slug: slug.unwrap_or_else(|| root.slug.clone()),
            ..root.clone()
        };
        self.write_heap(
            txn,
            principal,
            &renamed,
            root.version,
            AuditAction::HeapUpdated,
            serde_json::Value::Object(diff),
            now,
        )
        .await?;
        Ok(())
    }
}

/// Gives the new `team` its member `user_id` and its heap `root`, which every other heap will be under.
pub(crate) async fn insert_member_and_root(
    txn: &impl ConnectionTrait,
    team: &Team,
    user_id: UserId,
    root: &Heap,
) -> Result<(), StoreError> {
    let membership = Membership {
        team_id: team.id,
        user_id,
        joined_at: team.created_at,
    };
    store::teams::insert_membership(txn, &membership).await?;
    store::heaps::insert_heap(txn, root, team.created_at).await
}
