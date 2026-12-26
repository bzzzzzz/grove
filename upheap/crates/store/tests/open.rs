//! `store::open`: each database it makes is independent of the others.

use anyhow::Result;
use googletest::prelude::*;
use store::{ConnectionTrait, DatabaseConnection, Statement};

async fn count(db: &DatabaseConnection, table: &str) -> Result<i64> {
    let row = db
        .query_one_raw(Statement::from_string(
            db.get_database_backend(),
            format!("SELECT COUNT(*) FROM {table}"),
        ))
        .await?
        .ok_or_else(|| anyhow::anyhow!("COUNT returned no row"))?;
    Ok(row.try_get_by_index(0)?)
}

#[gtest]
#[tokio::test]
async fn databases_are_independent() -> Result<()> {
    // Arrange
    let first = store::open().await?;
    let second = store::open().await?;

    // Act
    first
        .execute_unprepared(
            "INSERT INTO users (id, email, display_name, created_at, version) \
             VALUES ('00000000-0000-0000-0000-000000000001', 'a@example.com', 'a', 0, 1)",
        )
        .await?;

    // Assert
    expect_that!(count(&first, "users").await?, eq(1));
    expect_that!(count(&second, "users").await?, eq(0));
    Ok(())
}
