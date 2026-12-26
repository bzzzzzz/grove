//! A new user with a team of their own and a first heap in it: what making an account makes.

use domain::audit::{AuditAction, AuditField};
use domain::handle::Handle;
use domain::heap::Heap;
use domain::team::Team;
use domain::text::Name;
use domain::user::{DisplayName, Email, User};
use domain::validation::Field;
use domain::{HeapId, TeamId, Timestamp, UserId, Version};
use serde_json::json;
use store::{ConnectionTrait, StoreError};

use crate::access::read_caller;
use crate::audit::diff_names;
use crate::handles::free_heap_slug;
use crate::teams::insert_member_and_root;
use crate::{Principal, ServiceError, Services, commit};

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
    /// heap in it, with an audit entry for each.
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
        let heap = Heap::new(
            HeapId::from_uuid(self.new_id(now)),
            team.id,
            Handle::parse(FIRST_HEAP_SLUG, Field::Slug)?,
            Name::parse(FIRST_HEAP_NAME)?,
        );

        store::users::insert_user(txn, &user).await?;
        store::teams::insert_team(txn, &team).await?;
        insert_member_and_root(txn, &team, user.id, &heap).await?;
        let principal = Principal::outside_run(user.id);
        let registered = json!({
            AuditField::Username.code(): user.username.as_str(),
            AuditField::DisplayName.code(): user.display_name.as_str(),
        });
        self.record_user(txn, principal, team.id, AuditAction::UserRegistered, registered, now)
            .await?;
        self.record_new_team(txn, principal, &team, &heap).await?;
        Ok(PersonalUser { user, team, heap })
    }

    /// Names the first heap of the user's personal team, the one every other is under, and makes its slug from the name.
    /// Whether it had another name. Nobody can do it through the API, where that heap is fixed.
    pub async fn name_first_heap(&self, user_id: UserId, name: &str) -> Result<bool, ServiceError> {
        let name = Name::parse(name)?;
        let txn = self.begin().await?;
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
        let diff = diff_names((&heap.name, &heap.slug), Some(&name), Some(&slug)).into();
        let principal = Principal::outside_run(user_id);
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
        commit(txn).await?;
        Ok(true)
    }

    /// The caller's own personal team, as [`Services::load_personal_team`].
    pub(crate) async fn load_own_team(
        &self,
        db: &impl ConnectionTrait,
        principal: Principal,
    ) -> Result<TeamId, ServiceError> {
        let user = read_caller(db, principal.user_id).await?;
        self.load_personal_team(db, &user).await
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
