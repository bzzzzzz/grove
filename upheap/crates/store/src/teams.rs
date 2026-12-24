//! Teams and memberships.

use domain::handle::Handle;
use domain::team::{Membership, Team};
use domain::text::Name;

use domain::{TeamId, UserId, Version};
use sea_orm::{ActiveValue::Set, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect};

use crate::StoreError;
use crate::codes::{RowReader, id_to_db, version_to_db};
use crate::entities::{team_members, teams};

/// Inserts a new team. Its members are inserted separately ([`insert_membership`]). Fails with
/// [`StoreError::Duplicate`] when the slug is taken.
pub async fn insert_team(db: &impl ConnectionTrait, team: &Team) -> Result<(), StoreError> {
    let id = id_to_db(team.id.as_uuid());
    let row = teams::ActiveModel {
        version: Set(version_to_db(team.version, "teams", &id)?),
        id: Set(id),
        slug: Set(team.slug.as_str().to_owned()),
        name: Set(team.name.as_str().to_owned()),
        personal_user_id: Set(team.personal_user.map(|id| id_to_db(id.as_uuid()))),
        created_at: Set(team.created_at.as_millis()),
    };
    teams::Entity::insert(row).exec_without_returning(db).await?;
    Ok(())
}

/// The team with `id`, or `None` if there is none. Doesn't check who is asking; the service does.
pub async fn find_team(db: &impl ConnectionTrait, id: TeamId) -> Result<Option<Team>, StoreError> {
    let row = teams::Entity::find_by_id(id_to_db(id.as_uuid())).one(db).await?;
    row.map(to_team).transpose()
}

/// The team with `slug`, or `None` if there is none. Doesn't check who is asking.
pub async fn find_team_by_slug(db: &impl ConnectionTrait, slug: &Handle) -> Result<Option<Team>, StoreError> {
    let row = teams::Entity::find()
        .filter(teams::Column::Slug.eq(slug.as_str()))
        .one(db)
        .await?;
    row.map(to_team).transpose()
}

/// Reads the team and locks its row until the transaction ends, so membership changes in one team run one at a
/// time and the last-admin check sees every change that committed before it. See [`crate::heaps::lock_heap`] for
/// how this works on SQLite.
pub async fn lock_team(db: &impl ConnectionTrait, id: TeamId) -> Result<Option<Team>, StoreError> {
    let row = teams::Entity::find_by_id(id_to_db(id.as_uuid()))
        .lock_exclusive()
        .one(db)
        .await?;
    row.map(to_team).transpose()
}

/// Writes the slug and name if the stored row still has version `expected`, and returns the team with its new
/// version. Returns `None` when the stored version differs, and fails with [`StoreError::Duplicate`] when the slug
/// is taken.
pub async fn update_team(
    db: &impl ConnectionTrait,
    team: &Team,
    expected: Version,
) -> Result<Option<Team>, StoreError> {
    let id = id_to_db(team.id.as_uuid());
    let saved = Team {
        version: expected.next(),
        ..team.clone()
    };
    let row = teams::ActiveModel {
        slug: Set(saved.slug.as_str().to_owned()),
        name: Set(saved.name.as_str().to_owned()),
        version: Set(version_to_db(saved.version, "teams", &id)?),
        ..Default::default()
    };
    let result = teams::Entity::update_many()
        .set(row)
        .filter(teams::Column::Id.eq(id.as_str()))
        .filter(teams::Column::Version.eq(version_to_db(expected, "teams", &id)?))
        .exec(db)
        .await?;
    Ok((result.rows_affected == 1).then_some(saved))
}

/// Inserts a membership. Fails with [`StoreError::Duplicate`] when the user is already a member. The `role` column is
/// no longer read; a new row gets `admin`, as every row had one.
pub async fn insert_membership(db: &impl ConnectionTrait, membership: &Membership) -> Result<(), StoreError> {
    let row = team_members::ActiveModel {
        team_id: Set(id_to_db(membership.team_id.as_uuid())),
        user_id: Set(id_to_db(membership.user_id.as_uuid())),
        role: Set("admin".to_owned()),
        joined_at: Set(membership.joined_at.as_millis()),
    };
    team_members::Entity::insert(row).exec_without_returning(db).await?;
    Ok(())
}

/// The caller's membership in `team_id`, or `None` if they aren't a member.
pub async fn find_membership(
    db: &impl ConnectionTrait,
    team_id: TeamId,
    user_id: UserId,
) -> Result<Option<Membership>, StoreError> {
    let row = team_members::Entity::find_by_id((id_to_db(team_id.as_uuid()), id_to_db(user_id.as_uuid())))
        .one(db)
        .await?;
    row.map(to_membership).transpose()
}

/// Every team `user_id` belongs to, ordered by name.
pub async fn list_teams_for_user(db: &impl ConnectionTrait, user_id: UserId) -> Result<Vec<Team>, StoreError> {
    let team_ids: Vec<String> = team_members::Entity::find()
        .filter(team_members::Column::UserId.eq(id_to_db(user_id.as_uuid())))
        .all(db)
        .await?
        .into_iter()
        .map(|row| row.team_id)
        .collect();
    let teams = teams::Entity::find()
        .filter(teams::Column::Id.is_in(team_ids))
        .order_by_asc(teams::Column::Name)
        .order_by_asc(teams::Column::Id)
        .all(db)
        .await?;

    teams.into_iter().map(to_team).collect()
}

pub(crate) fn to_team(row: teams::Model) -> Result<Team, StoreError> {
    let read = RowReader {
        table: "teams",
        id: &row.id,
    };
    Ok(Team {
        id: TeamId::from_uuid(read.uuid(&row.id)?),
        slug: read.handle(&row.slug)?,
        name: Name::parse(&row.name).map_err(|e| read.corrupt(e.to_string()))?,
        personal_user: row
            .personal_user_id
            .as_deref()
            .map(|raw| read.uuid(raw).map(UserId::from_uuid))
            .transpose()?,
        created_at: read.timestamp(row.created_at)?,
        version: read.version(row.version)?,
    })
}

fn to_membership(row: team_members::Model) -> Result<Membership, StoreError> {
    let read = RowReader {
        table: "team_members",
        id: &row.team_id,
    };
    Ok(Membership {
        team_id: TeamId::from_uuid(read.uuid(&row.team_id)?),
        user_id: UserId::from_uuid(read.uuid(&row.user_id)?),
        joined_at: read.timestamp(row.joined_at)?,
    })
}
