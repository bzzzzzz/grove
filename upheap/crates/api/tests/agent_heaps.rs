//! A person's agent heaps (`GET /me/agent-heaps`, `PUT` and `DELETE …/agent`): adding, taking out, which heaps show,
//! and the audit entries in the personal team.

mod common;

use anyhow::{Context, Result};
use axum::http::StatusCode;
use common::{TwoHeaps, two_heaps};
use googletest::prelude::*;
use serde_json::{Value, json};

impl TwoHeaps {
    /// The heap IDs `GET /me/agent-heaps` lists, in its order.
    async fn listed(&self) -> Result<Vec<String>> {
        ids(&self.app.read(&self.session, "/api/v1/me/agent-heaps").await?)
    }

    /// The entries of `action` in the user's personal team, oldest first, as their diffs.
    async fn entries(&self, action: &str) -> Result<Vec<Value>> {
        let user = self.app.user_id(&self.session).await?;
        self.app.audit_diffs(&user, action).await
    }
}

fn ids(body: &Value) -> Result<Vec<String>> {
    body["heaps"]
        .as_array()
        .context("no heaps")?
        .iter()
        .map(|heap| Ok(heap["id"].as_str().context("no id")?.to_owned()))
        .collect()
}

#[gtest]
#[tokio::test]
async fn a_new_persons_set_is_empty() -> Result<()> {
    let s = two_heaps().await?;

    expect_that!(s.listed().await?, is_empty());
    Ok(())
}

#[gtest]
#[tokio::test]
async fn accepting_a_heap_lists_it_and_accepting_again_changes_nothing() -> Result<()> {
    // Arrange
    let s = two_heaps().await?;

    // Act
    let added = s.app.accept_heap(&s.session, &s.first).await?;
    let again = s.app.accept_heap(&s.session, &s.first).await?;

    // Assert
    expect_that!(added.status, eq(StatusCode::OK));
    expect_that!(added.body["changed"], eq(&json!(true)));
    expect_that!(ids(&added.body)?, elements_are![eq(&s.first)]);
    expect_that!(added.body["heaps"][0]["team_slug"], eq(&json!("shared")));
    expect_that!(again.status, eq(StatusCode::OK));
    expect_that!(again.body["changed"], eq(&json!(false)));
    expect_that!(ids(&again.body)?, elements_are![eq(&s.first)]);
    expect_that!(s.listed().await?, elements_are![eq(&s.first)]);
    expect_that!(
        s.entries("agent_heap_added").await?,
        elements_are![eq(&json!({ "heap_id": { "before": null, "after": s.first } }))]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_entry_is_in_the_personal_teams_log_and_not_the_heaps_team() -> Result<()> {
    // Arrange
    let s = two_heaps().await?;

    // Act
    s.app.accept_heap(&s.session, &s.first).await?;

    // Assert
    expect_that!(s.entries("agent_heap_added").await?.len(), eq(1));
    expect_that!(s.app.audit_diffs(&s.team, "agent_heap_added").await?, is_empty());
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_set_is_ordered_by_team_slug_then_heap_slug() -> Result<()> {
    // Arrange
    let s = two_heaps().await?;

    // Act
    s.app.accept_heap(&s.session, &s.first).await?;
    s.app.accept_heap(&s.session, &s.second).await?;

    // Assert
    expect_that!(s.listed().await?, elements_are![eq(&s.second), eq(&s.first)]);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn leaving_a_heap_takes_it_out_and_leaving_again_changes_nothing() -> Result<()> {
    // Arrange
    let s = two_heaps().await?;
    s.app.accept_heap(&s.session, &s.first).await?;

    // Act
    let left = s.app.leave_heap(&s.session, &s.first).await?;
    let again = s.app.leave_heap(&s.session, &s.first).await?;

    // Assert
    expect_that!(left.status, eq(StatusCode::OK));
    expect_that!(left.body["changed"], eq(&json!(true)));
    expect_that!(ids(&left.body)?, is_empty());
    expect_that!(again.status, eq(StatusCode::OK));
    expect_that!(again.body["changed"], eq(&json!(false)));
    expect_that!(s.listed().await?, is_empty());
    expect_that!(
        s.entries("agent_heap_removed").await?,
        elements_are![eq(&json!({ "heap_id": { "before": s.first, "after": null } }))]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn leaving_a_heap_that_was_never_added_changes_nothing() -> Result<()> {
    let s = two_heaps().await?;

    let left = s.app.leave_heap(&s.session, &s.second).await?;

    expect_that!(left.body["changed"], eq(&json!(false)));
    expect_that!(s.entries("agent_heap_removed").await?, is_empty());
    Ok(())
}

#[gtest]
#[tokio::test]
async fn accepting_again_after_leaving_brings_the_heap_back_with_a_second_entry() -> Result<()> {
    // Arrange
    let s = two_heaps().await?;
    s.app.accept_heap(&s.session, &s.first).await?;
    s.app.leave_heap(&s.session, &s.first).await?;

    // Act
    let back = s.app.accept_heap(&s.session, &s.first).await?;

    // Assert
    expect_that!(back.body["changed"], eq(&json!(true)));
    expect_that!(s.listed().await?, elements_are![eq(&s.first)]);
    expect_that!(s.entries("agent_heap_added").await?.len(), eq(2));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_heap_of_a_team_the_caller_is_not_in_is_not_found() -> Result<()> {
    // Arrange
    let s = two_heaps().await?;
    let (outsider, _) = s.app.register("eve@example.test").await?;

    // Act
    let put = s.app.accept_heap(&outsider, &s.first).await?;
    let delete = s.app.leave_heap(&outsider, &s.first).await?;

    // Assert
    expect_that!(put.status, eq(StatusCode::NOT_FOUND));
    expect_that!(delete.status, eq(StatusCode::NOT_FOUND));
    Ok(())
}

impl TwoHeaps {
    /// Adds an item to `first` as `session` and sends it, adding the heap to that person's set as it goes.
    async fn send_one(&self, session: &str, title: &str) -> Result<()> {
        let key = self
            .app
            .new_item_key(session, &self.first, json!({ "title": title, "description": "Why" }))
            .await?;
        self.app
            .send_turn(
                session,
                &self.first,
                &key,
                json!({ "reach": "one", "accept_heap": true }),
            )
            .await?
            .ensure(StatusCode::CREATED, "send")?;
        Ok(())
    }

    async fn held(&self, session: &str) -> Result<Value> {
        Ok(self.app.read(session, "/api/v1/me/agent-heaps").await?["heaps"][0]["held"].clone())
    }
}

#[gtest]
#[tokio::test]
async fn held_counts_the_callers_open_turns_in_the_heap_and_not_a_teammates() -> Result<()> {
    // Arrange
    let s = two_heaps().await?;
    let grace = s.app.register_member(&s.team, "grace@example.test").await?;
    s.app.accept_heap(&s.session, &s.first).await?;
    let nothing_sent = s.held(&s.session).await?;

    // Act
    s.send_one(&s.session, "Rotate the certs").await?;
    s.send_one(&s.session, "Update the footer").await?;
    s.send_one(&grace, "Fix the header").await?;

    // Assert
    expect_that!(nothing_sent, eq(&json!(0)));
    expect_that!(s.held(&s.session).await?, eq(&json!(2)));
    expect_that!(s.held(&grace).await?, eq(&json!(1)));
    Ok(())
}
