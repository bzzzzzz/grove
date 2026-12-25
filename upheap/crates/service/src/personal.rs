//! A new user with a team of their own and a first heap in it: what making an account makes.

use domain::audit::{AuditAction, AuditField, EntityType};
use domain::handle::Handle;
use domain::heap::{Heap, HeapPolicy};
use domain::team::{Membership, Team};
use domain::text::Name;
use domain::user::{DisplayName, Email, User};
use domain::validation::Field;
use domain::{HeapId, TeamId, Timestamp, UserId, Version};
use serde_json::json;
use store::audit::NewAuditEntry;
use store::{ConnectionTrait, StoreError, TransactionTrait};

use crate::error::handle_taken_on_duplicate;
use crate::handles::{free_heap_slug, free_username};
use crate::{Principal, ServiceError, Services};

/// Everyone's first heap, in their personal team.
const FIRST_HEAP_NAME: &str = "Personal";
const FIRST_HEAP_SLUG: &str = "personal";

/// What [`Services::insert_personal_user`] made.
pub(crate) struct PersonalUser {
    pub user: User,
    pub team: Team,
    pub heap: Heap,
}

impl Services {
    /// Inserts a new user, their personal team with `username` as its slug and them as its only member, and a first
    /// heap in it, with an audit entry for each. Fails with [`ServiceError::EmailTaken`] when the email is taken and
    /// [`ServiceError::HandleTaken`] when the username is, with a free one as its hint.
    pub(crate) async fn insert_personal_user(
        &self,
        txn: &impl ConnectionTrait,
        email: Email,
        username: Handle,
        display_name: DisplayName,
        team_name: Name,
        now: Timestamp,
    ) -> Result<PersonalUser, ServiceError> {
        let user = User {
            id: UserId::from_uuid(self.new_id(now)),
            username: username.clone(),
            email,
            display_name,
            created_at: now,
            version: Version::INITIAL,
        };
        let team = Team {
            id: TeamId::from_uuid(self.new_id(now)),
            slug: username,
            name: team_name,
            personal_user: Some(user.id),
            created_at: now,
            version: Version::INITIAL,
        };
        let membership = Membership {
            team_id: team.id,
            user_id: user.id,
            joined_at: now,
        };
        let heap = Heap {
            id: HeapId::from_uuid(self.new_id(now)),
            team_id: team.id,
            slug: Handle::parse(FIRST_HEAP_SLUG, Field::Slug)?,
            name: Name::parse(FIRST_HEAP_NAME)?,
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

        store::users::insert_user(txn, &user).await.map_err(|e| match e {
            StoreError::Duplicate(_) => ServiceError::EmailTaken,
            other => other.into(),
        })?;
        // Looked up first, while the transaction can still read (a refused insert ends it on Postgres), to offer a
        // free username. A sign-up running alongside can still take it first; then the index refuses this one,
        // without a hint.
        if store::teams::find_team_by_slug(txn, &team.slug).await?.is_some() {
            return Err(ServiceError::HandleTaken {
                field: Field::Username,
                hint: free_username(txn, &team.slug).await?,
            });
        }
        store::teams::insert_team(txn, &team)
            .await
            .map_err(|e| handle_taken_on_duplicate(e, Field::Username))?;
        store::teams::insert_membership(txn, &membership).await?;
        store::heaps::insert_heap(txn, &heap, now).await?;
        let entry = |action, entity_type, entity_id, heap_id, diff| NewAuditEntry {
            id: self.new_id(now),
            team_id: team.id,
            heap_id,
            actor: user.id,
            action,
            entity_type,
            entity_id,
            diff,
            run_id: None,
            created_at: now,
        };
        let entries = [
            entry(
                AuditAction::UserRegistered,
                EntityType::User,
                *user.id.as_uuid(),
                None,
                json!({
                    AuditField::Username.code(): user.username.as_str(),
                    AuditField::DisplayName.code(): user.display_name.as_str(),
                }),
            ),
            entry(
                AuditAction::TeamCreated,
                EntityType::Team,
                *team.id.as_uuid(),
                None,
                json!({ AuditField::Slug.code(): team.slug.as_str(), AuditField::Name.code(): team.name.as_str() }),
            ),
            entry(
                AuditAction::HeapCreated,
                EntityType::Heap,
                *heap.id.as_uuid(),
                Some(heap.id),
                json!({ AuditField::Slug.code(): heap.slug.as_str(), AuditField::Name.code(): heap.name.as_str() }),
            ),
        ];
        for entry in &entries {
            store::audit::insert_audit_entry(txn, entry).await?;
        }
        Ok(PersonalUser { user, team, heap })
    }

    /// Names the first heap of the user's personal team, the one every other is under, and makes its slug from the name.
    /// Whether it had another name. Nobody can do it through the API, where that heap is fixed.
    pub async fn name_first_heap(&self, user_id: UserId, name: &str) -> Result<bool, ServiceError> {
        let name = Name::parse(name)?;
        let txn = self.db.begin().await.map_err(StoreError::from)?;
        let user = store::users::find_user(&txn, user_id)
            .await?
            .ok_or(ServiceError::NotFound)?;
        let team_id = self.load_personal_team(&txn, &user).await?;
        let heap = store::heaps::find_root_heap(&txn, team_id)
            .await?
            .ok_or(ServiceError::NotFound)?;
        if heap.name == name {
            return Ok(false);
        }
        let slug = match Handle::derive(name.as_str()) {
            Some(slug) if slug == heap.slug => slug,
            _ => free_heap_slug(&txn, team_id, &name).await?,
        };
        let diff = json!({
            AuditField::Name.code(): { "before": heap.name.as_str(), "after": name.as_str() },
            AuditField::Slug.code(): { "before": heap.slug.as_str(), "after": slug.as_str() },
        });
        let principal = Principal {
            user_id,
            run: None,
            review: None,
        };
        let expected = heap.version;
        let renamed = Heap { name, slug, ..heap };
        self.write_heap(
            &txn,
            principal,
            &renamed,
            expected,
            AuditAction::HeapUpdated,
            diff,
            self.now(),
        )
        .await?;
        txn.commit().await.map_err(StoreError::from)?;
        Ok(true)
    }

    /// The id of the user's personal team, the team their account entries are recorded in (as `UserRegistered` is).
    /// Its slug is the username.
    pub(crate) async fn load_personal_team(
        &self,
        db: &impl ConnectionTrait,
        user: &User,
    ) -> Result<TeamId, ServiceError> {
        let team = store::teams::find_team_by_slug(db, &user.username)
            .await?
            .ok_or_else(|| StoreError::corrupt("users", &user.id.to_string(), "user has no personal team"))?;
        Ok(team.id)
    }
}
