//! The patches the Edit item view sends: every changed field in one request, so one save is one version and one
//! audit entry.

mod common;

use anyhow::Result;
use axum::http::StatusCode;
use common::{TestResponse, World, id_of, world};
use domain::Duration;
use googletest::prelude::*;
use serde_json::{Value, json};

impl World {
    /// Creates an item from `body` and returns its ID.
    async fn create(&self, body: Value) -> Result<String> {
        let item = self.app.new_item(&self.session, &self.heap, body).await?;
        Ok(id_of(&item).to_owned())
    }

    /// Adds an item called `title` and closes it as done.
    async fn closed_item(&self, title: &str) -> Result<String> {
        let item = self.create(json!({ "title": title })).await?;
        self.patch(&item, 1, json!({ "state": "done" }))
            .await?
            .ensure(StatusCode::OK, "close")?;
        Ok(item)
    }

    /// Sends a `PATCH` for item `item` at `version`.
    async fn patch(&self, item: &str, version: u64, body: Value) -> Result<TestResponse> {
        self.app
            .patch(&self.session, &self.app.item_url(item).await?, &json!(version), body)
            .await
    }
}

#[gtest]
#[tokio::test]
async fn one_save_changes_every_field_in_one_version_and_one_audit_entry() -> Result<()> {
    // Arrange
    let w = world().await?;
    let blocker = w.create(json!({ "title": "Upgrade the database" })).await?;
    let item = w.create(json!({ "title": "Migrate" })).await?;
    let tag = w.app.new_tag_id(&w.session, &w.heap, "infra").await?;
    // Audit entries in the same millisecond have no fixed order, so the save happens later.
    w.app.clock.advance(Duration::from_millis(1));

    // Act
    let saved = w
        .patch(
            &item,
            1,
            json!({
                "title": "Migrate the reports",
                "description": "After the upgrade.",
                "effort": "l",
                "impact": "xl",
                "due": { "date": "2027-02-01", "firm": true },
                "tag_ids": [tag],
                "state": "blocked",
                "blocked_by_item_id": blocker,
            }),
        )
        .await?;
    let fetched = w.app.read(&w.session, &w.app.item_url(&item).await?).await?;
    let audit = w.app.audit_entries(&item).await?;

    // Assert
    expect_that!(saved.status, eq(StatusCode::OK));
    expect_that!(saved.body["version"], eq(&json!(2)));
    expect_that!(fetched, eq(&saved.body));
    expect_that!(fetched["title"], eq(&json!("Migrate the reports")));
    expect_that!(fetched["description"], eq(&json!("After the upgrade.")));
    expect_that!(fetched["effort"], eq(&json!("l")));
    expect_that!(fetched["impact"], eq(&json!("xl")));
    expect_that!(fetched["due"]["date"], eq(&json!("2027-02-01")));
    expect_that!(fetched["due"]["firm"], eq(&json!(true)));
    expect_that!(fetched["tags"][0]["id"], eq(&json!(tag)));
    expect_that!(fetched["state"], eq(&json!("blocked")));
    expect_that!(fetched["blocked_by"]["id"], eq(&json!(blocker)));
    let actions: Vec<&str> = audit.iter().map(|(action, _)| action.as_str()).collect();
    expect_that!(actions, elements_are![eq(&"item_created"), eq(&"item_updated")]);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn null_unsets_the_optional_fields() -> Result<()> {
    // Arrange
    let w = world().await?;
    let item = w
        .create(json!({
            "title": "Task",
            "description": "Details",
            "effort": "s",
            "impact": "m",
            "due": { "date": "2027-02-01", "firm": false },
        }))
        .await?;

    // Act
    let saved = w
        .patch(
            &item,
            1,
            json!({ "description": null, "effort": null, "impact": null, "due": null, "tag_ids": [] }),
        )
        .await?;

    // Assert
    expect_that!(saved.status, eq(StatusCode::OK));
    expect_that!(saved.body["description"], eq(&Value::Null));
    expect_that!(saved.body["effort"], eq(&Value::Null));
    expect_that!(saved.body["impact"], eq(&Value::Null));
    expect_that!(saved.body["due"], eq(&Value::Null));
    expect_that!(saved.body["tags"], eq(&json!([])));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_closed_item_refuses_edits_while_it_stays_closed() -> Result<()> {
    // Arrange
    let w = world().await?;
    let item = w.closed_item("Task").await?;

    // Act
    let edited = w.patch(&item, 2, json!({ "title": "Edited" })).await?;

    // Assert
    expect_that!(edited.status, eq(StatusCode::CONFLICT));
    expect_that!(edited.body["code"], eq(&json!("item_closed")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn one_save_reopens_a_closed_item_and_edits_it() -> Result<()> {
    // Arrange
    let w = world().await?;
    let item = w.closed_item("Task").await?;

    // Act
    let reopened = w.patch(&item, 2, json!({ "state": "open", "title": "Edited" })).await?;

    // Assert
    expect_that!(reopened.status, eq(StatusCode::OK));
    expect_that!(reopened.body["state"], eq(&json!("open")));
    expect_that!(reopened.body["title"], eq(&json!("Edited")));
    expect_that!(reopened.body["version"], eq(&json!(3)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn one_save_reopens_a_closed_item_as_blocked_with_its_blocker() -> Result<()> {
    // Arrange
    let w = world().await?;
    let blocker = w.create(json!({ "title": "Upgrade the database" })).await?;
    let item = w.closed_item("Migrate").await?;

    // Act
    let reopened = w
        .patch(&item, 2, json!({ "state": "blocked", "blocked_by_item_id": blocker }))
        .await?;

    // Assert
    expect_that!(reopened.status, eq(StatusCode::OK));
    expect_that!(reopened.body["state"], eq(&json!("blocked")));
    expect_that!(reopened.body["blocked_by"]["id"], eq(&json!(blocker)));
    Ok(())
}

/// The item's `allowed_actions` as strings.
fn actions(item: &Value) -> Vec<&str> {
    item["allowed_actions"]
        .as_array()
        .map(|actions| actions.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

#[gtest]
#[tokio::test]
async fn a_new_item_is_a_note_as_written_that_can_become_a_task() -> Result<()> {
    // Arrange
    let w = world().await?;

    // Act
    let item = w
        .app
        .new_item(&w.session, &w.heap, json!({ "title": "Rotate the certs" }))
        .await?;

    // Assert
    expect_that!(item["kind"], eq(&json!("note")));
    expect_that!(item["stage"], eq(&json!("as_written")));
    expect_that!(item["stage_choices"], eq(&json!(["as_written", "with_context"])));
    expect_that!(actions(&item), contains(eq(&"make_task")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_note_becomes_a_task_in_place() -> Result<()> {
    // Arrange
    let w = world().await?;
    let note = w
        .app
        .new_item(&w.session, &w.heap, json!({ "title": "Rotate the certs" }))
        .await?;
    let id = note["id"].as_str().unwrap_or_default();

    // Act
    let task = w.patch(id, 1, json!({ "kind": "task" })).await?;

    // Assert
    expect_that!(task.status, eq(StatusCode::OK));
    expect_that!(task.body["kind"], eq(&json!("task")));
    expect_that!(task.body["key"], eq(&note["key"]));
    expect_that!(task.body["created_at"], eq(&note["created_at"]));
    expect_that!(
        task.body["stage_choices"],
        eq(&json!(["as_written", "with_context", "defined"]))
    );
    expect_that!(actions(&task.body), not(contains(eq(&"make_task"))));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_task_never_goes_back_to_a_note() -> Result<()> {
    // Arrange
    let w = world().await?;
    let id = w.create(json!({ "title": "Rotate the certs" })).await?;
    w.patch(&id, 1, json!({ "kind": "task" })).await?;

    // Act
    let back = w.patch(&id, 2, json!({ "kind": "note" })).await?;

    // Assert
    expect_that!(back.status, eq(StatusCode::CONFLICT));
    expect_that!(back.body["code"], eq(&json!("kind_change_not_allowed")));
    expect_that!(back.body["field"], eq(&json!("kind")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn only_a_task_can_be_defined() -> Result<()> {
    // Arrange
    let w = world().await?;
    let note = w.create(json!({ "title": "A note" })).await?;
    let other = w.create(json!({ "title": "Another" })).await?;

    // Act
    let refused = w.patch(&note, 1, json!({ "stage": "defined" })).await?;
    let with_context = w.patch(&note, 1, json!({ "stage": "with_context" })).await?;
    let both = w
        .patch(&other, 1, json!({ "kind": "task", "stage": "defined" }))
        .await?;

    // Assert
    expect_that!(refused.status, eq(StatusCode::CONFLICT));
    expect_that!(refused.body["code"], eq(&json!("stage_needs_task")));
    expect_that!(refused.body["field"], eq(&json!("stage")));
    expect_that!(with_context.status, eq(StatusCode::OK));
    expect_that!(with_context.body["stage"], eq(&json!("with_context")));
    expect_that!(both.status, eq(StatusCode::OK));
    expect_that!(both.body["kind"], eq(&json!("task")));
    expect_that!(both.body["stage"], eq(&json!("defined")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_kind_or_stage_the_server_doesnt_know_is_refused_naming_the_field() -> Result<()> {
    // Arrange
    let w = world().await?;
    let item = w.create(json!({ "title": "A note" })).await?;

    // Act
    let kind = w.patch(&item, 1, json!({ "kind": "habit" })).await?;
    let stage = w.patch(&item, 1, json!({ "stage": "reviewed" })).await?;

    // Assert
    expect_that!(kind.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(kind.body["code"], eq(&json!("value_unknown")));
    expect_that!(kind.body["field"], eq(&json!("kind")));
    expect_that!(stage.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(stage.body["field"], eq(&json!("stage")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_closed_item_shows_no_stage_refuses_kind_changes_and_keeps_both_when_reopened() -> Result<()> {
    // Arrange
    let w = world().await?;
    let item = w.create(json!({ "title": "Task" })).await?;
    w.patch(&item, 1, json!({ "kind": "task", "stage": "defined" })).await?;
    let closed = w.patch(&item, 2, json!({ "state": "done" })).await?;

    // Act
    let refused = w.patch(&item, 3, json!({ "kind": "task" })).await?;
    let reopened = w.patch(&item, 3, json!({ "state": "open" })).await?;

    // Assert
    expect_that!(closed.body["kind"], eq(&json!("task")));
    expect_that!(closed.body["stage"], eq(&Value::Null));
    expect_that!(closed.body["stage_choices"], eq(&json!([])));
    expect_that!(refused.status, eq(StatusCode::CONFLICT));
    expect_that!(refused.body["code"], eq(&json!("item_closed")));
    expect_that!(reopened.body["kind"], eq(&json!("task")));
    expect_that!(reopened.body["stage"], eq(&json!("defined")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_item_is_created_as_a_task_when_the_kind_says_so() -> Result<()> {
    // Arrange
    let w = world().await?;

    // Act
    let task = w
        .app
        .create_item(&w.session, &w.heap, json!({ "title": "Rotate keys", "kind": "task" }))
        .await?;
    let note = w
        .app
        .create_item(&w.session, &w.heap, json!({ "title": "Maybe", "kind": "note" }))
        .await?;
    let unset = w
        .app
        .create_item(&w.session, &w.heap, json!({ "title": "Plain" }))
        .await?;
    let null = w
        .app
        .create_item(&w.session, &w.heap, json!({ "title": "Null", "kind": null }))
        .await?;

    // Assert
    expect_that!(task.status, eq(StatusCode::CREATED));
    expect_that!(task.body["kind"], eq(&json!("task")));
    expect_that!(task.body["stage"], eq(&json!("as_written")));
    expect_that!(task.body["state"], eq(&json!("open")));
    expect_that!(note.body["kind"], eq(&json!("note")));
    expect_that!(unset.body["kind"], eq(&json!("note")));
    expect_that!(null.status, eq(StatusCode::CREATED));
    expect_that!(null.body["kind"], eq(&json!("note")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_unknown_kind_on_create_is_refused_and_adds_nothing() -> Result<()> {
    // Arrange
    let w = world().await?;

    // Act
    let refused = w
        .app
        .create_item(&w.session, &w.heap, json!({ "title": "Remind me", "kind": "habit" }))
        .await?;
    let list = w.app.items(&w.session, &w.heap, "").await?;

    // Assert
    expect_that!(refused.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(refused.body["code"], eq(&json!("value_unknown")));
    expect_that!(list["ranked"], eq(&json!([])));
    expect_that!(list["pinned"], eq(&json!([])));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_field_the_item_patch_does_not_have_is_refused_and_nothing_is_saved() -> Result<()> {
    // Arrange
    let w = world().await?;
    let item = w.create(json!({ "title": "A note" })).await?;

    // Act
    let edited = w
        .patch(&item, 1, json!({ "title": "Renamed", "titel": "Renamed" }))
        .await?;
    let fetched = w.app.read(&w.session, &w.app.item_url(&item).await?).await?;

    // Assert
    expect_that!(edited.status, eq(StatusCode::BAD_REQUEST));
    expect_that!(fetched["title"], eq(&json!("A note")));
    expect_that!(fetched["version"], eq(&json!(1)));
    Ok(())
}
