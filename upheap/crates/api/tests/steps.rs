//! A task's steps: adding, ticking, dropping, editing, and the rules around them.

mod common;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use common::{CSRF, TestApp, TestResponse, allowed_actions, note, registered};
use googletest::prelude::*;
use serde_json::{Value, json};

/// Ada's task, in her heap.
struct Task {
    app: TestApp,
    session: String,
    heap: String,
    key: String,
    /// `…/items/{key}`.
    path: String,
}

async fn task() -> Result<Task> {
    let (app, session, heap, key) = note().await?;
    app.edit_item(&session, &heap, &key, json!({ "kind": "task" }))
        .await?
        .ensure(StatusCode::OK, "make task")?;
    let path = app.item_path(&heap, &key).await?;
    Ok(Task {
        app,
        session,
        heap,
        key,
        path,
    })
}

impl Task {
    /// Adds a step from `body`.
    async fn add(&self, body: Value) -> Result<TestResponse> {
        self.app
            .post(&self.session, &format!("{}/steps", self.path), body)
            .await
    }

    /// Changes the step with number `step`, at `version` of it.
    async fn edit(&self, step: &str, version: u64, body: Value) -> Result<TestResponse> {
        self.app
            .patch(
                &self.session,
                &format!("{}/steps/{step}", self.path),
                &json!(version),
                body,
            )
            .await
    }

    async fn get(&self) -> Result<Value> {
        self.app.read(&self.session, &self.path).await
    }
}

/// The numbers of the item's steps, in order.
fn numbers(item: &Value) -> Vec<u64> {
    item["steps"]
        .as_array()
        .map(|steps| steps.iter().filter_map(|step| step["number"].as_u64()).collect())
        .unwrap_or_default()
}

/// The first step's `version`, as the API returns it.
fn step_version(item: &Value, number: u64) -> Value {
    item["steps"]
        .as_array()
        .and_then(|steps| steps.iter().find(|step| step["number"] == json!(number)))
        .map_or(Value::Null, |step| step["version"].clone())
}

#[gtest]
#[tokio::test]
async fn steps_are_numbered_in_the_order_they_were_added_and_leave_the_items_version_alone() -> Result<()> {
    // Arrange
    let t = task().await?;
    let before = t.get().await?;

    // Act
    let first = t.add(json!({ "title": "Inventory the certs" })).await?;
    let second = t
        .add(json!({ "title": "Run in staging", "context": "Blue stack" }))
        .await?;

    // Assert
    expect_that!(first.status, eq(StatusCode::CREATED));
    expect_that!(numbers(&first.body), elements_are![eq(&1)]);
    expect_that!(numbers(&second.body), elements_are![eq(&1), eq(&2)]);
    expect_that!(second.body["steps"][1]["title"], eq(&json!("Run in staging")));
    expect_that!(second.body["steps"][1]["context"], eq(&json!("Blue stack")));
    expect_that!(second.body["steps"][0]["context"], eq(&Value::Null));
    expect_that!(second.body["steps"][1]["state"], eq(&json!("open")));
    expect_that!(second.body["steps"][1]["version"], eq(&json!(1)));
    expect_that!(second.body["steps"][1]["allowed_actions"], eq(&json!(["edit"])));
    expect_that!(second.body["step_progress"], eq(&json!({ "ticked": 0, "total": 2 })));
    expect_that!(second.body["version"], eq(&before["version"]));
    expect_that!(allowed_actions(&second.body), contains(eq(&"add_step")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_step_added_after_another_goes_right_behind_it() -> Result<()> {
    // Arrange
    let t = task().await?;
    t.add(json!({ "title": "One" })).await?;
    t.add(json!({ "title": "Two" })).await?;

    // Act
    let third = t.add(json!({ "title": "Three", "after": 1 })).await?;

    // Assert
    expect_that!(numbers(&third.body), elements_are![eq(&1), eq(&3), eq(&2)]);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn ticking_a_step_bumps_its_version_and_not_the_items() -> Result<()> {
    // Arrange
    let t = task().await?;
    let added = t.add(json!({ "title": "One" })).await?;
    t.add(json!({ "title": "Two" })).await?;

    // Act
    let ticked = t.edit("1", 1, json!({ "state": "ticked" })).await?;

    // Assert
    expect_that!(ticked.status, eq(StatusCode::OK));
    expect_that!(ticked.body["steps"][0]["state"], eq(&json!("ticked")));
    expect_that!(ticked.body["steps"][0]["version"], eq(&json!(2)));
    expect_that!(ticked.body["steps"][1]["version"], eq(&json!(1)));
    expect_that!(ticked.body["step_progress"], eq(&json!({ "ticked": 1, "total": 2 })));
    expect_that!(ticked.body["version"], eq(&added.body["version"]));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn editing_the_item_after_ticking_a_step_does_not_conflict() -> Result<()> {
    // Arrange
    let t = task().await?;
    let added = t.add(json!({ "title": "One" })).await?;
    t.edit("1", 1, json!({ "state": "ticked" })).await?;

    // Act
    let renamed = t
        .app
        .patch(
            &t.session,
            &t.path,
            &added.body["version"],
            json!({ "title": "Rotate all the certs" }),
        )
        .await?;

    // Assert
    expect_that!(renamed.status, eq(StatusCode::OK));
    expect_that!(renamed.body["steps"][0]["state"], eq(&json!("ticked")));
    expect_that!(renamed.body["steps"][0]["version"], eq(&json!(2)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_dropped_step_stays_but_leaves_the_count_and_can_be_restored() -> Result<()> {
    // Arrange
    let t = task().await?;
    t.add(json!({ "title": "One" })).await?;
    t.add(json!({ "title": "Two" })).await?;
    t.edit("1", 1, json!({ "state": "ticked" })).await?;

    // Act
    let dropped = t.edit("2", 1, json!({ "state": "dropped" })).await?;
    let restored = t.edit("2", 2, json!({ "state": "open" })).await?;

    // Assert
    expect_that!(dropped.body["steps"][1]["state"], eq(&json!("dropped")));
    expect_that!(dropped.body["step_progress"], eq(&json!({ "ticked": 1, "total": 1 })));
    expect_that!(restored.body["steps"][1]["state"], eq(&json!("open")));
    expect_that!(restored.body["step_progress"], eq(&json!({ "ticked": 1, "total": 2 })));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_task_whose_steps_are_all_dropped_has_no_progress() -> Result<()> {
    // Arrange
    let t = task().await?;
    t.add(json!({ "title": "One" })).await?;

    // Act
    let dropped = t.edit("1", 1, json!({ "state": "dropped" })).await?;

    // Assert
    expect_that!(dropped.body["step_progress"], eq(&Value::Null));
    expect_that!(dropped.body["steps"][0]["state"], eq(&json!("dropped")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_step_dropped_can_go_straight_to_ticked() -> Result<()> {
    // Arrange
    let t = task().await?;
    t.add(json!({ "title": "One" })).await?;
    t.edit("1", 1, json!({ "state": "dropped" })).await?;

    // Act
    let ticked = t.edit("1", 2, json!({ "state": "ticked" })).await?;

    // Assert
    expect_that!(ticked.status, eq(StatusCode::OK));
    expect_that!(ticked.body["steps"][0]["state"], eq(&json!("ticked")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn title_and_context_are_edited_and_null_clears_the_context() -> Result<()> {
    // Arrange
    let t = task().await?;
    t.add(json!({ "title": "One" })).await?;

    // Act
    let edited = t
        .edit("1", 1, json!({ "title": "  Uno  ", "context": "Some background" }))
        .await?;
    let cleared = t.edit("1", 2, json!({ "context": null })).await?;
    let blank = t.edit("1", 3, json!({ "context": "  " })).await?;

    // Assert
    expect_that!(edited.body["steps"][0]["title"], eq(&json!("Uno")));
    expect_that!(edited.body["steps"][0]["context"], eq(&json!("Some background")));
    expect_that!(cleared.body["steps"][0]["context"], eq(&Value::Null));
    expect_that!(cleared.body["steps"][0]["version"], eq(&json!(3)));
    // Clearing a context that is already cleared changes nothing.
    expect_that!(blank.body["steps"][0]["version"], eq(&json!(3)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_stale_step_version_conflicts_and_a_missing_one_is_required() -> Result<()> {
    // Arrange
    let t = task().await?;
    t.add(json!({ "title": "One" })).await?;
    t.edit("1", 1, json!({ "state": "ticked" })).await?;

    // Act
    let stale = t.edit("1", 1, json!({ "state": "open" })).await?;
    let missing = t
        .app
        .send(
            Method::PATCH,
            &format!("{}/steps/1", t.path),
            Some(&t.session),
            Some(json!({ "state": "open" })),
        )
        .await?;

    // Assert
    expect_that!(stale.status, eq(StatusCode::CONFLICT));
    expect_that!(stale.body["code"], eq(&json!("version_conflict")));
    expect_that!(missing.status, eq(StatusCode::PRECONDITION_REQUIRED));
    expect_that!(missing.body["code"], eq(&json!("version_required")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_step_the_item_does_not_have_is_not_found() -> Result<()> {
    // Arrange
    let t = task().await?;
    t.add(json!({ "title": "One" })).await?;
    let other = t
        .app
        .new_item(&t.session, &t.heap, json!({ "title": "Another" }))
        .await?;

    // Act
    let mut statuses = Vec::new();
    for step in ["9", "0", "-1", "abc"] {
        statuses.push(t.edit(step, 1, json!({ "state": "ticked" })).await?.status);
    }
    let other_key = other["key"].as_str().context("no key")?;
    let elsewhere = t
        .app
        .patch(
            &t.session,
            &format!("{}/steps/1", t.app.item_path(&t.heap, other_key).await?),
            &json!(1),
            json!({ "state": "ticked" }),
        )
        .await?;

    // Assert
    expect_that!(statuses, each(eq(&StatusCode::NOT_FOUND)));
    expect_that!(elsewhere.status, eq(StatusCode::NOT_FOUND));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_note_has_no_steps_and_does_not_offer_adding_one() -> Result<()> {
    // Arrange
    let (app, session, heap) = registered().await?;
    let note = app.new_item(&session, &heap, json!({ "title": "A note" })).await?;
    let key = note["key"].as_str().context("no key")?;

    // Act
    let refused = app
        .post(
            &session,
            &format!("{}/steps", app.item_path(&heap, key).await?),
            json!({ "title": "One" }),
        )
        .await?;

    // Assert
    expect_that!(refused.status, eq(StatusCode::CONFLICT));
    expect_that!(refused.body["code"], eq(&json!("steps_need_task")));
    expect_that!(note["steps"], eq(&json!([])));
    expect_that!(note["step_progress"], eq(&Value::Null));
    expect_that!(allowed_actions(&note), not(contains(eq(&"add_step"))));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_closed_task_keeps_its_steps_read_only_until_it_is_reopened() -> Result<()> {
    // Arrange
    let t = task().await?;
    let added = t.add(json!({ "title": "One" })).await?;
    let closed = t
        .app
        .patch(&t.session, &t.path, &added.body["version"], json!({ "state": "done" }))
        .await?;

    // Act
    let adding = t.add(json!({ "title": "Two" })).await?;
    let editing = t.edit("1", 1, json!({ "state": "ticked" })).await?;
    let reopened = t
        .app
        .patch(&t.session, &t.path, &closed.body["version"], json!({ "state": "open" }))
        .await?;
    let edited_after = t.edit("1", 1, json!({ "state": "ticked" })).await?;

    // Assert
    expect_that!(closed.body["steps"][0]["allowed_actions"], eq(&json!([])));
    expect_that!(allowed_actions(&closed.body), not(contains(eq(&"add_step"))));
    expect_that!(adding.status, eq(StatusCode::CONFLICT));
    expect_that!(adding.body["code"], eq(&json!("item_closed")));
    expect_that!(editing.status, eq(StatusCode::CONFLICT));
    expect_that!(editing.body["code"], eq(&json!("item_closed")));
    expect_that!(reopened.body["steps"][0]["allowed_actions"], eq(&json!(["edit"])));
    expect_that!(edited_after.status, eq(StatusCode::OK));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn after_a_step_the_item_does_not_have_is_refused_naming_the_field() -> Result<()> {
    // Arrange
    let t = task().await?;
    t.add(json!({ "title": "One" })).await?;

    // Act
    let unknown = t.add(json!({ "title": "Two", "after": 9 })).await?;
    let zero = t.add(json!({ "title": "Two", "after": 0 })).await?;

    // Assert
    expect_that!(unknown.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(unknown.body["code"], eq(&json!("step_not_in_item")));
    expect_that!(unknown.body["field"], eq(&json!("after")));
    expect_that!(zero.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(zero.body["field"], eq(&json!("after")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_step_moved_keeps_its_number_bumps_its_own_version_and_records_its_place() -> Result<()> {
    // Arrange
    let t = task().await?;
    let mut added = Value::Null;
    for title in ["One", "Two", "Three"] {
        added = t.add(json!({ "title": title })).await?.body;
    }
    let id = added["id"].as_str().context("no id")?.to_owned();

    // Act
    let to_first = t.edit("3", 1, json!({ "after": null })).await?;
    let after_two = t.edit("3", 2, json!({ "after": 2 })).await?;
    let in_place = t.edit("3", 3, json!({ "after": 2 })).await?;

    // Assert
    expect_that!(to_first.status, eq(StatusCode::OK));
    expect_that!(numbers(&to_first.body), eq(&vec![3, 1, 2]));
    expect_that!(step_version(&to_first.body, 3), eq(&json!(2)));
    expect_that!(step_version(&to_first.body, 1), eq(&json!(1)));
    expect_that!(numbers(&after_two.body), eq(&vec![1, 2, 3]));
    expect_that!(step_version(&after_two.body, 3), eq(&json!(3)));
    expect_that!(in_place.status, eq(StatusCode::OK));
    expect_that!(numbers(&in_place.body), eq(&vec![1, 2, 3]));
    expect_that!(step_version(&in_place.body, 3), eq(&json!(3)));
    let updates = t.app.audit_diffs(&id, "step_updated").await?;
    expect_that!(updates.len(), eq(2));
    expect_that!(updates[0]["step_place"], eq(&json!({ "before": 2, "after": 0 })));
    expect_that!(updates[1]["step_place"], eq(&json!({ "before": 0, "after": 2 })));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_place_can_come_with_other_fields_in_one_patch() -> Result<()> {
    // Arrange
    let t = task().await?;
    for title in ["One", "Two"] {
        t.add(json!({ "title": title })).await?;
    }

    // Act
    let patched = t.edit("2", 1, json!({ "after": null, "state": "ticked" })).await?;

    // Assert
    expect_that!(numbers(&patched.body), eq(&vec![2, 1]));
    expect_that!(patched.body["steps"][0]["state"], eq(&json!("ticked")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn moving_after_a_step_the_item_does_not_have_is_refused_naming_the_field() -> Result<()> {
    // Arrange
    let t = task().await?;
    t.add(json!({ "title": "One" })).await?;
    t.add(json!({ "title": "Two" })).await?;

    // Act
    let unknown = t.edit("1", 1, json!({ "after": 9 })).await?;
    let itself = t.edit("1", 1, json!({ "after": 1 })).await?;
    let zero = t.edit("1", 1, json!({ "after": 0 })).await?;

    // Assert
    expect_that!(unknown.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(unknown.body["code"], eq(&json!("step_not_in_item")));
    expect_that!(unknown.body["field"], eq(&json!("after")));
    expect_that!(itself.body["code"], eq(&json!("step_not_in_item")));
    expect_that!(zero.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(zero.body["code"], eq(&json!("value_unknown")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_hundred_and_first_step_is_refused() -> Result<()> {
    // Arrange
    let t = task().await?;
    for n in 1..=100 {
        let added = t.add(json!({ "title": format!("Step {n}") })).await?;
        anyhow::ensure!(added.status == StatusCode::CREATED, "step {n}: {}", added.body);
    }

    // Act
    let one_more = t.add(json!({ "title": "One more" })).await?;

    // Assert
    expect_that!(one_more.status, eq(StatusCode::CONFLICT));
    expect_that!(one_more.body["code"], eq(&json!("too_many_steps")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_patch_that_changes_nothing_succeeds_and_writes_no_audit_entry() -> Result<()> {
    // Arrange
    let t = task().await?;
    let added = t.add(json!({ "title": "One" })).await?;
    let id = added.body["id"].as_str().context("no id")?;
    let entries_before = t.app.audit_entries(id).await?.len();

    // Act
    let empty = t.edit("1", 1, json!({})).await?;
    let same = t.edit("1", 1, json!({ "title": "One", "state": "open" })).await?;

    // Assert
    expect_that!(empty.status, eq(StatusCode::OK));
    expect_that!(empty.body["steps"][0]["version"], eq(&json!(1)));
    expect_that!(same.status, eq(StatusCode::OK));
    expect_that!(same.body["steps"][0]["version"], eq(&json!(1)));
    expect_that!(t.app.audit_entries(id).await?.len(), eq(entries_before));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_state_the_server_does_not_know_and_a_field_it_does_not_have_are_refused() -> Result<()> {
    // Arrange
    let t = task().await?;
    t.add(json!({ "title": "One" })).await?;

    // Act
    let state = t.edit("1", 1, json!({ "state": "parked" })).await?;
    let field = t.edit("1", 1, json!({ "color": "red" })).await?;
    let blank = t.add(json!({ "title": "  " })).await?;
    let extra = t.add(json!({ "title": "Two", "color": "red" })).await?;

    // Assert
    expect_that!(state.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(state.body["code"], eq(&json!("value_unknown")));
    expect_that!(state.body["field"], eq(&json!("state")));
    expect_that!(field.status, eq(StatusCode::BAD_REQUEST));
    expect_that!(blank.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(blank.body["field"], eq(&json!("title")));
    expect_that!(extra.status, eq(StatusCode::BAD_REQUEST));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_lists_carry_each_tasks_progress_but_not_its_steps() -> Result<()> {
    // Arrange
    let t = task().await?;
    t.add(json!({ "title": "One" })).await?;
    t.edit("1", 1, json!({ "state": "ticked" })).await?;
    let note = t
        .app
        .new_item(&t.session, &t.heap, json!({ "title": "A note" }))
        .await?;

    // Act
    let ranked = t
        .app
        .get(&t.session, &format!("{}/items", t.app.heap_url(&t.heap).await?))
        .await?;
    let tasks = ranked.body["ranked"]
        .as_array()
        .context("no ranked items")?
        .iter()
        .map(|entry| entry["item"].clone())
        .collect::<Vec<_>>();
    let listed_task = tasks
        .iter()
        .find(|item| item["key"] == json!(t.key))
        .context("task not listed")?;
    let listed_note = tasks
        .iter()
        .find(|item| item["key"] == note["key"])
        .context("note not listed")?;

    // Assert
    expect_that!(listed_task["steps"], eq(&Value::Null));
    expect_that!(listed_task["step_progress"], eq(&json!({ "ticked": 1, "total": 1 })));
    expect_that!(allowed_actions(listed_task), contains(eq(&"add_step")));
    expect_that!(listed_note["steps"], eq(&Value::Null));
    expect_that!(listed_note["step_progress"], eq(&Value::Null));
    expect_that!(allowed_actions(listed_note), not(contains(eq(&"add_step"))));

    // Act: close the task and read the closed list.
    let fetched = t.get().await?;
    t.app
        .patch(&t.session, &t.path, &fetched["version"], json!({ "state": "done" }))
        .await?;
    let closed = t
        .app
        .read(&t.session, &format!("{}/items/closed", t.app.heap_url(&t.heap).await?))
        .await?;

    // Assert
    expect_that!(closed["items"][0]["steps"], eq(&Value::Null));
    expect_that!(
        closed["items"][0]["step_progress"],
        eq(&json!({ "ticked": 1, "total": 1 }))
    );

    // Act: the item itself carries the steps, read-only now.
    let item = t.get().await?;

    // Assert
    expect_that!(item["steps"][0]["state"], eq(&json!("ticked")));
    expect_that!(item["steps"][0]["allowed_actions"], eq(&json!([])));
    expect_that!(step_version(&item, 1), eq(&json!(2)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_archived_heap_refuses_step_writes() -> Result<()> {
    // Arrange
    let t = task().await?;
    t.add(json!({ "title": "One" })).await?;
    t.app.set_heap_archived(&t.heap, true).await?;

    // Act
    let adding = t.add(json!({ "title": "Two" })).await?;
    let editing = t.edit("1", 1, json!({ "state": "ticked" })).await?;
    let fetched = t.get().await?;

    // Assert
    expect_that!(adding.body["code"], eq(&json!("heap_archived")));
    expect_that!(editing.body["code"], eq(&json!("heap_archived")));
    expect_that!(fetched["steps"][0]["allowed_actions"], eq(&json!([])));
    expect_that!(allowed_actions(&fetched), not(contains(eq(&"add_step"))));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_task_created_with_steps_has_them_in_order_and_one_entry_each() -> Result<()> {
    // Arrange
    let (app, session, heap) = registered().await?;

    // Act
    let created = app
        .new_item(
            &session,
            &heap,
            json!({
                "title": "Rotate the certs",
                "kind": "task",
                "steps": [{ "title": "Order the cert", "context": "From the CA" }, { "title": "Install it" }],
            }),
        )
        .await?;
    let read = app
        .get_item(&session, &heap, created["key"].as_str().context("no key")?)
        .await?;
    let entries = app.audit_entries(created["id"].as_str().context("no id")?).await?;

    // Assert
    expect_that!(numbers(&created), elements_are![eq(&1), eq(&2)]);
    expect_that!(created["steps"][0]["title"], eq(&json!("Order the cert")));
    expect_that!(created["steps"][0]["context"], eq(&json!("From the CA")));
    expect_that!(created["steps"][1]["context"], eq(&Value::Null));
    expect_that!(created["steps"][1]["state"], eq(&json!("open")));
    expect_that!(created["step_progress"], eq(&json!({ "ticked": 0, "total": 2 })));
    expect_that!(read["steps"], eq(&created["steps"]));
    let kinds: Vec<&str> = entries.iter().map(|(action, _)| action.as_str()).collect();
    expect_that!(
        kinds,
        elements_are![eq(&"item_created"), eq(&"step_added"), eq(&"step_added")]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn steps_on_a_note_are_refused_and_nothing_is_added() -> Result<()> {
    // Arrange
    let (app, session, heap) = registered().await?;

    // Act
    let refused = app
        .create_item(
            &session,
            &heap,
            json!({ "title": "Rotate the certs", "steps": [{ "title": "Order the cert" }] }),
        )
        .await?;
    let list = app.items(&session, &heap, "").await?;

    // Assert
    expect_that!(refused.status, eq(StatusCode::CONFLICT));
    expect_that!(refused.body["code"], eq(&json!("steps_need_task")));
    expect_that!(list["ranked"], eq(&json!([])));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_edit_in_a_run_records_its_writer_and_run_and_a_tick_keeps_them() -> Result<()> {
    // Arrange: Ada adds a step, then sends the task to her agent and claims it in a run.
    let t = task().await?;
    let added = t.add(json!({ "title": "One" })).await?;
    let ada = added.body["steps"][0]["created_by"]["id"].clone();
    t.app.accept_heap(&t.session, &t.heap).await?;
    t.app
        .send_turn(&t.session, &t.heap, &t.key, json!({ "reach": "one" }))
        .await?
        .ensure(StatusCode::CREATED, "send")?;
    let run = t.app.claimed(&t.session, &t.heap).await?;
    let step = format!("{}/steps/1", t.path);
    // Act
    let edited = t
        .app
        .send_with(
            Method::PATCH,
            &step,
            Some(&t.session),
            Some(json!({ "title": "Uno" })),
            &[CSRF, ("if-match", "1"), ("upheap-run", &run)],
        )
        .await?;
    let ticked = t.edit("1", 2, json!({ "state": "ticked" })).await?;

    // Assert
    expect_that!(added.body["steps"][0]["edited_by"], eq(&Value::Null));
    expect_that!(edited.status, eq(StatusCode::OK));
    expect_that!(edited.body["steps"][0]["edited_by"]["id"], eq(&ada));
    expect_that!(edited.body["steps"][0]["edited_run_id"], eq(&json!(run)));
    expect_that!(ticked.body["steps"][0]["state"], eq(&json!("ticked")));
    expect_that!(ticked.body["steps"][0]["edited_run_id"], eq(&json!(run)));
    Ok(())
}
