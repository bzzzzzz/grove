//! A person's default heap (`PUT` and `DELETE …/default`): setting, moving and clearing it, `default_heap` on
//! `GET /me`, and its audit entry in the personal team, which records the heaps' names.

mod common;

use anyhow::Result;
use axum::http::StatusCode;
use common::{TwoHeaps, two_heaps};
use googletest::prelude::*;
use serde_json::{Value, json};

impl TwoHeaps {
    /// `default_heap` of `GET /me`.
    async fn default(&self) -> Result<Value> {
        Ok(self.app.me(&self.session).await?["default_heap"].clone())
    }

    /// The diff of making `first` the default when there was none.
    fn first_set(&self) -> Value {
        change(None, Some((&self.first, "Shared")))
    }

    /// The `default_heap_changed` entries in the user's personal team, oldest first.
    async fn entries(&self) -> Result<Vec<Value>> {
        let user = self.app.user_id(&self.session).await?;
        self.app.audit_diffs(&user, "default_heap_changed").await
    }
}

/// The diff of a change of the default heap, with the ID and the name of each heap.
fn change(before: Option<(&str, &str)>, after: Option<(&str, &str)>) -> Value {
    let (before_id, before_name) = before.unzip();
    let (after_id, after_name) = after.unzip();
    json!({
        "heap_id": { "before": before_id, "after": after_id },
        "name": { "before": before_name, "after": after_name },
    })
}

#[gtest]
#[tokio::test]
async fn setting_a_default_shows_on_me_and_repeating_it_writes_no_second_entry() -> Result<()> {
    // Arrange
    let s = two_heaps().await?;
    let fresh = s.default().await?;

    // Act
    let set = s.app.set_default(&s.session, &s.first).await?;
    let again = s.app.set_default(&s.session, &s.first).await?;

    // Assert
    expect_that!(fresh, eq(&json!(null)));
    expect_that!(set.status, eq(StatusCode::NO_CONTENT));
    expect_that!(again.status, eq(StatusCode::NO_CONTENT));
    expect_that!(s.default().await?, eq(&json!(s.first)));
    expect_that!(s.entries().await?, elements_are![eq(&s.first_set())]);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn setting_another_heap_replaces_the_default_and_writes_a_second_entry() -> Result<()> {
    // Arrange
    let s = two_heaps().await?;
    s.app.set_default(&s.session, &s.first).await?;

    // Act
    let moved = s.app.set_default(&s.session, &s.second).await?;

    // Assert
    expect_that!(moved.status, eq(StatusCode::NO_CONTENT));
    expect_that!(s.default().await?, eq(&json!(s.second)));
    expect_that!(
        s.entries().await?,
        elements_are![
            eq(&s.first_set()),
            eq(&change(Some((&s.first, "Shared")), Some((&s.second, "Second")))),
        ]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn clearing_the_default_empties_it_and_clearing_another_heap_changes_nothing() -> Result<()> {
    // Arrange
    let s = two_heaps().await?;
    s.app.set_default(&s.session, &s.first).await?;

    // Act
    let other = s.app.clear_default(&s.session, &s.second).await?;
    let after_other = s.default().await?;
    let entries_after_other = s.entries().await?.len();
    let cleared = s.app.clear_default(&s.session, &s.first).await?;
    let none_left = s.app.clear_default(&s.session, &s.first).await?;

    // Assert
    expect_that!(other.status, eq(StatusCode::NO_CONTENT));
    expect_that!(after_other, eq(&json!(s.first)));
    expect_that!(entries_after_other, eq(1));
    expect_that!(cleared.status, eq(StatusCode::NO_CONTENT));
    expect_that!(none_left.status, eq(StatusCode::NO_CONTENT));
    expect_that!(s.default().await?, eq(&json!(null)));
    expect_that!(
        s.entries().await?,
        elements_are![eq(&s.first_set()), eq(&change(Some((&s.first, "Shared")), None)),]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_entry_is_in_the_personal_teams_log_and_not_the_heaps_team() -> Result<()> {
    // Arrange
    let s = two_heaps().await?;

    // Act
    s.app.set_default(&s.session, &s.first).await?;

    // Assert
    expect_that!(s.entries().await?.len(), eq(1));
    expect_that!(s.app.audit_diffs(&s.team, "default_heap_changed").await?, is_empty());
    Ok(())
}
