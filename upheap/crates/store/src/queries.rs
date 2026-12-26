//! What the queries of several tables share.

use std::collections::HashMap;
use std::hash::Hash;

use domain::Timestamp;
use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, EntityTrait, FromQueryResult, JoinType, QueryFilter,
    QuerySelect, Select,
};
use uuid::Uuid;

use crate::StoreError;
use crate::codes::{IN_LIST_CHUNK, RowReader, id_to_db, ids_to_db};

/// `select` joined with the rows of `related` whose `to` is the selected row's `from`.
pub(crate) fn join<E: EntityTrait, R: EntityTrait>(
    select: Select<E>,
    related: R,
    from: E::Column,
    to: R::Column,
) -> Select<E> {
    let relation = E::belongs_to(related).from(from).to(to);
    select.join(JoinType::InnerJoin, relation.into())
}

/// Every row of `select`, in its order, as `convert` reads it.
pub(crate) async fn read_all<E: EntityTrait, T>(
    db: &impl ConnectionTrait,
    select: Select<E>,
    convert: impl Fn(E::Model) -> Result<T, StoreError>,
) -> Result<Vec<T>, StoreError> {
    select.all(db).await?.into_iter().map(convert).collect()
}

/// The first row of `select`, as `convert` reads it.
pub(crate) async fn read_one<E: EntityTrait, T>(
    db: &impl ConnectionTrait,
    select: Select<E>,
    convert: impl Fn(E::Model) -> Result<T, StoreError>,
) -> Result<Option<T>, StoreError> {
    select.one(db).await?.map(convert).transpose()
}

/// The rows of `select` whose `column` is one of `ids`, as `convert` reads them, in one query per [`IN_LIST_CHUNK`]
/// IDs. The order of `select` holds within a chunk only.
pub(crate) async fn read_in<E: EntityTrait, M: FromQueryResult, I: Copy + Into<Uuid>, T>(
    db: &impl ConnectionTrait,
    select: Select<E>,
    column: impl ColumnTrait,
    ids: &[I],
    convert: impl Fn(M) -> Result<T, StoreError>,
) -> Result<Vec<T>, StoreError> {
    let mut found = Vec::new();
    for chunk in ids.chunks(IN_LIST_CHUNK) {
        let query = select.clone().filter(column.is_in(ids_to_db(chunk)));
        for row in query.into_model::<M>().all(db).await? {
            found.push(convert(row)?);
        }
    }
    Ok(found)
}

/// One group of [`count_in`]: the grouping column's stored value and how many rows have it.
#[derive(FromQueryResult)]
struct GroupCount {
    group_key: String,
    // sqlx returns `COUNT` as a 64-bit integer on every backend.
    count: i64,
}

/// How many rows of `select`, a query of `table`, have each of `ids` in `column`, in one grouped query per
/// [`IN_LIST_CHUNK`] IDs. An ID with none is left out.
pub(crate) async fn count_in<E: EntityTrait, I: Copy + Eq + Hash + Into<Uuid> + From<Uuid>>(
    db: &impl ConnectionTrait,
    table: &'static str,
    select: Select<E>,
    column: E::Column,
    row_id: E::Column,
    ids: &[I],
) -> Result<HashMap<I, u32>, StoreError> {
    let groups = select
        .select_only()
        .column_as(column, "group_key")
        .column_as(row_id.count(), "count")
        .group_by(column);
    let counts = read_in(db, groups, column, ids, |group: GroupCount| {
        let id = RowReader::new(table, &group.group_key).id(&group.group_key)?;
        Ok((id, u32::try_from(group.count).unwrap_or(u32::MAX)))
    });
    Ok(counts.await?.into_iter().collect())
}

/// Writes what is set in `row` to the rows that match `rows`, which are one at most. Returns whether there was one.
pub(crate) async fn write_where<A: ActiveModelTrait>(
    db: &impl ConnectionTrait,
    row: A,
    rows: Condition,
) -> Result<bool, StoreError> {
    let result = A::Entity::update_many().set(row).filter(rows).exec(db).await?;
    Ok(result.rows_affected == 1)
}

/// The rows after the one with `id` and the time `millis`, where the latest come first and the highest ID breaks ties.
pub(crate) fn after<C: ColumnTrait>(time: C, millis: i64, id_column: C, id: impl Into<Uuid>) -> Condition {
    let same_time = Condition::all().add(time.eq(millis)).add(id_column.lt(id_to_db(id)));
    Condition::any().add(time.lt(millis)).add(same_time)
}

/// The columns of a set's rows that say since when a row is in it, and when it was taken out: such a row stays.
pub(crate) struct SetColumns<C> {
    pub added_at: C,
    pub removed_at: C,
}

/// Puts the row that matches `member` in its set at `now`, and inserts `row` when there is none yet. Returns whether it
/// changed: false when it was already in.
pub(crate) async fn put_in_set<A: ActiveModelTrait>(
    db: &impl ConnectionTrait,
    member: Condition,
    columns: SetColumns<<A::Entity as EntityTrait>::Column>,
    row: A,
    now: Timestamp,
) -> Result<bool, StoreError> {
    let back = A::Entity::update_many()
        .col_expr(columns.added_at, now.as_millis().into())
        .col_expr(columns.removed_at, Expr::value(None::<i64>))
        .filter(member.clone().add(columns.removed_at.is_not_null()))
        .exec(db)
        .await?;
    if back.rows_affected == 1 {
        return Ok(true);
    }
    if A::Entity::find().filter(member).one(db).await?.is_some() {
        return Ok(false);
    }
    A::Entity::insert(row).exec_without_returning(db).await?;
    Ok(true)
}

/// Takes the row that matches `member` out of its set at `now`. Returns whether it changed: false when it wasn't in.
pub(crate) async fn take_out_of_set<E: EntityTrait>(
    db: &impl ConnectionTrait,
    member: Condition,
    removed_at: E::Column,
    now: Timestamp,
) -> Result<bool, StoreError> {
    let result = E::update_many()
        .col_expr(removed_at, now.as_millis().into())
        .filter(member.add(removed_at.is_null()))
        .exec(db)
        .await?;
    Ok(result.rows_affected == 1)
}
