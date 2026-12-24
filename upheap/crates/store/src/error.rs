use sea_orm::{DbErr, RuntimeErr, SqlErr};

/// What went wrong talking to the database. Classification into HTTP responses happens in `api`.
///
/// What it says as text may be logged: it names the kind of trouble, a table and an ID, and never a value, which could be
/// an item's text. `Debug` and the sources hold the rest, and so must not be logged.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database is unavailable ({})", database_error_kind(.0))]
    Unavailable(#[source] DbErr),
    #[error("a row with the same unique key already exists")]
    Duplicate(#[source] DbErr),
    #[error("database operation failed ({})", database_error_kind(.0))]
    Database(#[source] DbErr),
    #[error("row {id} in {table} is invalid")]
    CorruptRow {
        table: &'static str,
        id: String,
        /// May quote the value that is wrong.
        problem: String,
    },
}

/// The kind of a database error, with the database's own code when it gave one, and none of its text, which can quote a
/// value.
pub fn database_error_kind(err: &DbErr) -> String {
    let (kind, source) = match err {
        DbErr::ConnectionAcquire(_) => ("no connection", None),
        DbErr::Conn(source) => ("connection", Some(source)),
        DbErr::Exec(source) => ("execution", Some(source)),
        DbErr::Query(source) => ("query", Some(source)),
        DbErr::TryIntoErr { .. } | DbErr::ConvertFromU64(_) | DbErr::Type(_) => ("type", None),
        DbErr::Json(_) => ("JSON", None),
        DbErr::Migration(_) => ("migration", None),
        DbErr::RecordNotFound(_) | DbErr::RecordNotInserted | DbErr::RecordNotUpdated => ("no such row", None),
        _ => ("other", None),
    };
    match source.and_then(database_code) {
        Some(code) => format!("{kind} error, code {code}"),
        None => format!("{kind} error"),
    }
}

/// The code the database gave, such as SQLite's 5 for a locked database.
#[cfg(any(feature = "sqlite", feature = "mysql", feature = "postgres"))]
fn database_code(err: &RuntimeErr) -> Option<String> {
    match err {
        RuntimeErr::SqlxError(error) => Some(error.as_database_error()?.code()?.into_owned()),
        _ => None,
    }
}

/// A build with no database gets no code from one.
#[cfg(not(any(feature = "sqlite", feature = "mysql", feature = "postgres")))]
fn database_code(_: &RuntimeErr) -> Option<String> {
    None
}

impl From<DbErr> for StoreError {
    fn from(err: DbErr) -> Self {
        if matches!(err, DbErr::ConnectionAcquire(_) | DbErr::Conn(_)) {
            return Self::Unavailable(err);
        }
        if matches!(err.sql_err(), Some(SqlErr::UniqueConstraintViolation(_))) {
            return Self::Duplicate(err);
        }
        Self::Database(err)
    }
}

impl StoreError {
    /// A row that breaks an invariant of the data, such as a user with no personal team.
    pub fn corrupt(table: &'static str, id: &str, problem: impl Into<String>) -> Self {
        Self::CorruptRow {
            table,
            id: id.to_owned(),
            problem: problem.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn what_it_says_quotes_no_value() {
        let quoted = "Water the plants".to_owned();
        let errors = [
            (
                StoreError::corrupt("items", "7", quoted.clone()),
                "row 7 in items is invalid",
            ),
            (
                StoreError::from(DbErr::Query(RuntimeErr::Internal(quoted.clone()))),
                "database operation failed (query error)",
            ),
            (
                StoreError::from(DbErr::Json(quoted.clone())),
                "database operation failed (JSON error)",
            ),
            (
                StoreError::from(DbErr::Conn(RuntimeErr::Internal(quoted))),
                "database is unavailable (connection error)",
            ),
        ];

        for (error, said) in errors {
            expect_that!(error.to_string(), eq(said));
        }
    }

    #[gtest]
    #[tokio::test]
    async fn a_database_error_is_named_by_its_code() -> googletest::Result<()> {
        use sea_orm::ConnectionTrait;
        let db = sea_orm::Database::connect("sqlite::memory:").await.or_fail()?;

        let failed = db.execute_unprepared("SELECT \"Water the plants\" FROM nowhere").await;

        // 1 is SQLITE_ERROR.
        expect_that!(
            StoreError::from(failed.err().or_fail()?).to_string(),
            eq("database operation failed (execution error, code 1)")
        );
        Ok(())
    }
}
