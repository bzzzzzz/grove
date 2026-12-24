//! Users.
//!
//! A user's username is the slug of their personal team (`teams.personal_user_id`), so one unique index covers
//! both and no team can take a username. Every function that returns a user reads it from there.

use std::collections::HashMap;

use domain::user::{DisplayName, Email, ItemOpening, User};
use domain::{HeapId, UserId, Version};
use sea_orm::sea_query::Expr;
use sea_orm::{ActiveValue::Set, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder};

use crate::StoreError;
use crate::codes::{RowReader, id_to_db, version_to_db};
use crate::entities::{teams, users};

const TABLE: &str = "users";

/// Inserts `user`. Fails with [`StoreError::Duplicate`] when the email is taken. Their username is held by their
/// personal team, which the caller inserts next ([`crate::teams::insert_team`]).
pub async fn insert_user(db: &impl ConnectionTrait, user: &User) -> Result<(), StoreError> {
    let id = id_to_db(user.id.as_uuid());
    let row = users::ActiveModel {
        version: Set(version_to_db(user.version, TABLE, &id)?),
        id: Set(id),
        email: Set(user.email.as_str().to_owned()),
        display_name: Set(user.display_name.as_str().to_owned()),
        created_at: Set(user.created_at.as_millis()),
        default_heap_id: Set(None),
        item_opening: Set(ItemOpening::default().code().to_owned()),
    };
    users::Entity::insert(row).exec_without_returning(db).await?;
    Ok(())
}

pub async fn find_user(db: &impl ConnectionTrait, id: UserId) -> Result<Option<User>, StoreError> {
    let row = users::Entity::find_by_id(id_to_db(id.as_uuid())).one(db).await?;
    Ok(to_users(db, row.into_iter().collect()).await?.pop())
}

pub async fn find_user_by_email(db: &impl ConnectionTrait, email: &Email) -> Result<Option<User>, StoreError> {
    let row = users::Entity::find()
        .filter(users::Column::Email.eq(email.as_str()))
        .one(db)
        .await?;
    Ok(to_users(db, row.into_iter().collect()).await?.pop())
}

/// The users among `ids`, in no particular order. Unknown IDs are left out.
pub async fn list_users(db: &impl ConnectionTrait, ids: &[UserId]) -> Result<Vec<User>, StoreError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = users::Entity::find()
        .filter(users::Column::Id.is_in(ids.iter().map(|id| id_to_db(id.as_uuid()))))
        .all(db)
        .await?;
    to_users(db, rows).await
}

/// Writes the display name if the stored row still has version `expected`, and returns the user with its new
/// version. Returns `None` when the stored version differs.
pub async fn update_user(
    db: &impl ConnectionTrait,
    user: &User,
    expected: Version,
) -> Result<Option<User>, StoreError> {
    let id = id_to_db(user.id.as_uuid());
    let saved = User {
        version: expected.next(),
        ..user.clone()
    };
    let row = users::ActiveModel {
        display_name: Set(saved.display_name.as_str().to_owned()),
        version: Set(version_to_db(saved.version, TABLE, &id)?),
        ..Default::default()
    };
    let result = users::Entity::update_many()
        .set(row)
        .filter(users::Column::Id.eq(id.as_str()))
        .filter(users::Column::Version.eq(version_to_db(expected, TABLE, &id)?))
        .exec(db)
        .await?;
    Ok((result.rows_affected == 1).then_some(saved))
}

/// The first user made, or `None` while there is none: on a server for one person, the owner.
pub async fn find_first_user(db: &impl ConnectionTrait) -> Result<Option<User>, StoreError> {
    let row = users::Entity::find()
        .order_by_asc(users::Column::CreatedAt)
        .order_by_asc(users::Column::Id)
        .one(db)
        .await?;
    Ok(to_users(db, row.into_iter().collect()).await?.pop())
}

/// The heap the user marked as their default, as stored: it may be archived, or of a team they have left. A missing
/// user has none.
pub async fn find_default_heap(db: &impl ConnectionTrait, user_id: UserId) -> Result<Option<HeapId>, StoreError> {
    let id = id_to_db(user_id.as_uuid());
    let row = users::Entity::find_by_id(id.clone()).one(db).await?;
    let read = RowReader { table: TABLE, id: &id };
    row.and_then(|row| row.default_heap_id)
        .map(|raw| read.uuid(&raw).map(HeapId::from_uuid))
        .transpose()
}

/// Sets the user's default heap, or clears it with `None`. Doesn't touch the user's `version`.
pub async fn set_default_heap(
    db: &impl ConnectionTrait,
    user_id: UserId,
    heap_id: Option<HeapId>,
) -> Result<(), StoreError> {
    users::Entity::update_many()
        .col_expr(
            users::Column::DefaultHeapId,
            Expr::value(heap_id.map(|id| id_to_db(id.as_uuid()))),
        )
        .filter(users::Column::Id.eq(id_to_db(user_id.as_uuid())))
        .exec(db)
        .await?;
    Ok(())
}

/// How the user opens items from a list. A missing user has the default.
pub async fn find_item_opening(db: &impl ConnectionTrait, user_id: UserId) -> Result<ItemOpening, StoreError> {
    let id = id_to_db(user_id.as_uuid());
    let row = users::Entity::find_by_id(id.clone()).one(db).await?;
    let read = RowReader { table: TABLE, id: &id };
    row.map_or(Ok(ItemOpening::default()), |row| {
        ItemOpening::from_code(&row.item_opening)
            .ok_or_else(|| read.corrupt(format!("unknown item_opening {:?}", row.item_opening)))
    })
}

/// Sets how the user opens items from a list. Doesn't touch the user's `version`.
pub async fn set_item_opening(
    db: &impl ConnectionTrait,
    user_id: UserId,
    item_opening: ItemOpening,
) -> Result<(), StoreError> {
    users::Entity::update_many()
        .col_expr(users::Column::ItemOpening, Expr::value(item_opening.code()))
        .filter(users::Column::Id.eq(id_to_db(user_id.as_uuid())))
        .exec(db)
        .await?;
    Ok(())
}

/// The users of `rows`, in the same order, with their usernames from their personal teams.
async fn to_users(db: &impl ConnectionTrait, rows: Vec<users::Model>) -> Result<Vec<User>, StoreError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let usernames: HashMap<String, String> = teams::Entity::find()
        .filter(teams::Column::PersonalUserId.is_in(rows.iter().map(|row| row.id.as_str())))
        .all(db)
        .await?
        .into_iter()
        .filter_map(|team| Some((team.personal_user_id?, team.slug)))
        .collect();
    rows.into_iter()
        .map(|row| {
            let username = usernames.get(&row.id).cloned();
            to_user(row, username)
        })
        .collect()
}

fn to_user(row: users::Model, username: Option<String>) -> Result<User, StoreError> {
    let read = RowReader {
        table: TABLE,
        id: &row.id,
    };
    let username = username.ok_or_else(|| read.corrupt("user has no personal team".to_owned()))?;
    Ok(User {
        id: UserId::from_uuid(read.uuid(&row.id)?),
        username: read.handle(&username)?,
        email: Email::parse(&row.email).map_err(|e| read.corrupt(e.to_string()))?,
        display_name: DisplayName::parse(&row.display_name).map_err(|e| read.corrupt(e.to_string()))?,
        created_at: read.timestamp(row.created_at)?,
        version: read.version(row.version)?,
    })
}
