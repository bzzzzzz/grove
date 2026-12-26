//! Web sign-in sessions.

mod common;

use anyhow::Result;
use common::{at, insert_user};
use googletest::prelude::*;

/// A stand-in for the token hash named `name`, as long as a real one.
fn hash(name: &str) -> String {
    format!("{name:-<64}")
}

#[gtest]
#[tokio::test]
async fn the_sweep_deletes_expired_sessions_and_keeps_live_ones() -> Result<()> {
    // Arrange
    let db = store::open().await?;
    let user = insert_user(&db).await?;
    store::sessions::insert_session(&db, &hash("ended"), user, at(0)?, at(10)?).await?;
    store::sessions::insert_session(&db, &hash("live"), user, at(0)?, at(20)?).await?;

    // Act
    let swept = store::sessions::delete_expired_sessions(&db, at(10)?, 10).await?;

    // Assert: asked at a time before either ended, so only the sweep can have made a session unknown.
    expect_that!(swept, eq(1));
    expect_that!(
        store::sessions::find_session_user(&db, &hash("ended"), at(5)?).await?,
        none()
    );
    expect_that!(
        store::sessions::find_session_user(&db, &hash("live"), at(5)?).await?,
        some(eq(user))
    );
    Ok(())
}
