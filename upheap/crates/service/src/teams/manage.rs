//! Changing teams: creating and renaming them.
//!
//! Every team write locks the team row before it reads anything else, so two changes in one team run one after the
//! other (see `lock_team_for`).

use domain::audit::{AuditAction, AuditField, EntityType};
use domain::handle::Handle;
use domain::heap::{Heap, HeapPolicy};
use domain::team::{Membership, Team};
use domain::text::Name;
use domain::validation::Field;
use domain::{HeapId, TeamId, Timestamp, Version};
use serde_json::json;
use store::{ConnectionTrait, StoreError, TransactionTrait};

use super::{TeamDetail, load_team_detail};
use crate::access::authorize_team;
use crate::error::handle_taken_on_duplicate;
use crate::handles::{free_team_slug, retry_derived_slug};
use crate::{Principal, ServiceError, Services};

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
        let derived = slug.is_none();
        retry_derived_slug(derived, || self.try_create_team(principal, name.clone(), slug.clone())).await
    }

    async fn try_create_team(
        &self,
        principal: Principal,
        name: Name,
        slug: Option<Handle>,
    ) -> Result<TeamDetail, ServiceError> {
        let now = self.now();
        let txn = self.db.begin().await.map_err(StoreError::from)?;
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
        let membership = Membership {
            team_id: team.id,
            user_id: principal.user_id,
            joined_at: now,
        };

        store::users::find_user(&txn, principal.user_id)
            .await?
            .ok_or(ServiceError::Unauthenticated)?;
        store::teams::insert_team(&txn, &team)
            .await
            .map_err(|e| handle_taken_on_duplicate(e, Field::Slug))?;
        store::teams::insert_membership(&txn, &membership).await?;
        let root = Heap {
            id: HeapId::from_uuid(self.new_id(now)),
            team_id: team.id,
            slug: team.slug.clone(),
            name: team.name.clone(),
            policy: HeapPolicy::default(),
            tag_order: Vec::new(),
            context: None,
            links: Vec::new(),
            agents_prepare: false,
            origin_id: None,
            archived_at: None,
            parent_id: None,
            archived_with_id: None,
            version: Version::INITIAL,
        };
        store::heaps::insert_heap(&txn, &root, now).await?;
        let entries = [
            self.team_audit_entry(
                principal,
                team.id,
                AuditAction::TeamCreated,
                EntityType::Team,
                *team.id.as_uuid(),
                json!({ AuditField::Slug.code(): team.slug.as_str(), AuditField::Name.code(): team.name.as_str() }),
                now,
            ),
            self.heap_audit_entry(
                principal,
                &root,
                AuditAction::HeapCreated,
                json!({ AuditField::Slug.code(): root.slug.as_str(), AuditField::Name.code(): root.name.as_str() }),
                now,
            ),
        ];
        for entry in &entries {
            store::audit::insert_audit_entry(&txn, entry).await?;
        }
        let detail = load_team_detail(&txn, principal, team, self.now()).await?;
        txn.commit().await.map_err(StoreError::from)?;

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
        // The root heap is locked before the team row, the order every write takes (architecture.md, Cycle detection
        // and locking): an item write in the root holds its row and then needs the team row's key. It is found before
        // the transaction, so no plain read inside it fixes the snapshot on MySQL; the root of a team never changes.
        let root_id = store::heaps::find_root_heap(&self.db, team_id)
            .await?
            .map(|root| root.id);
        let txn = self.db.begin().await.map_err(StoreError::from)?;
        let root = match root_id {
            Some(root_id) => store::heaps::lock_heap(&txn, root_id).await?,
            None => None,
        };
        let current = lock_team_for(&txn, principal, team_id).await?;
        if current.version != expected {
            return Err(ServiceError::VersionConflict {
                expected,
                current: current.version,
            });
        }
        let name = patch.name.filter(|name| *name != current.name);
        let slug = patch.slug.filter(|slug| *slug != current.slug);
        if name.is_none() && slug.is_none() {
            return load_team_detail(&txn, principal, current, self.now()).await;
        }
        current.ensure_shared()?;

        let mut diff = serde_json::Map::new();
        if let Some(name) = &name {
            diff.insert(
                AuditField::Name.code().into(),
                json!({ "before": current.name.as_str(), "after": name.as_str() }),
            );
        }
        if let Some(slug) = &slug {
            diff.insert(
                AuditField::Slug.code().into(),
                json!({ "before": current.slug.as_str(), "after": slug.as_str() }),
            );
        }
        let renamed = Team {
            name: name.unwrap_or_else(|| current.name.clone()),
            slug: slug.unwrap_or_else(|| current.slug.clone()),
            ..current.clone()
        };
        let saved = store::teams::update_team(&txn, &renamed, expected)
            .await
            .map_err(|e| handle_taken_on_duplicate(e, Field::Slug))?
            .ok_or(ServiceError::VersionConflict {
                expected,
                current: expected.next(),
            })?;
        let now = self.now();
        let root = root.ok_or(ServiceError::NotFound)?;
        self.follow_team_in_root(&txn, principal, root, &current, &saved, now)
            .await?;
        let entry = self.team_audit_entry(
            principal,
            team_id,
            AuditAction::TeamUpdated,
            EntityType::Team,
            *team_id.as_uuid(),
            serde_json::Value::Object(diff),
            now,
        );
        store::audit::insert_audit_entry(&txn, &entry).await?;
        let detail = load_team_detail(&txn, principal, saved, self.now()).await?;
        txn.commit().await.map_err(StoreError::from)?;

        tracing::info!(%team_id, user_id = %principal.user_id, "team updated");
        Ok(detail)
    }

    /// Carries the team's new name and slug to its root heap, which the caller has locked. A slug another heap of the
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
        let mut renamed = root.clone();
        let mut diff = serde_json::Map::new();
        if after.name != before.name {
            renamed.name = after.name.clone();
            diff.insert(
                AuditField::Name.code().into(),
                json!({ "before": root.name.as_str(), "after": renamed.name.as_str() }),
            );
        }
        if after.slug != before.slug {
            let mut slug = after.slug.clone();
            let mut n = 1;
            while store::heaps::find_heap_by_slug(txn, after.id, &slug)
                .await?
                .is_some_and(|holder| holder.id != root.id)
            {
                n += 1;
                slug = after.slug.with_suffix(n);
            }
            if slug != root.slug {
                diff.insert(
                    AuditField::Slug.code().into(),
                    json!({ "before": root.slug.as_str(), "after": slug.as_str() }),
                );
                renamed.slug = slug;
            }
        }
        if diff.is_empty() {
            return Ok(());
        }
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

/// Locks the team row and checks the team is the caller's.
///
/// The lock comes before any other read on purpose. On MySQL the first plain read of a transaction fixes the snapshot
/// that later plain reads see.
///
/// A team the caller doesn't belong to gets [`ServiceError::NotFound`], like a team that doesn't exist.
pub(super) async fn lock_team_for(
    db: &impl ConnectionTrait,
    principal: Principal,
    team_id: TeamId,
) -> Result<Team, ServiceError> {
    let team = store::teams::lock_team(db, team_id)
        .await?
        .ok_or(ServiceError::NotFound)?;
    authorize_team(db, principal, team_id).await?;
    Ok(team)
}
