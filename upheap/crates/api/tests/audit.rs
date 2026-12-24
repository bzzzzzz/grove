//! Reading the audit log: a heap's and a team's history, one entity's history, who sees what, and paging.

mod common;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use common::TestApp;
use googletest::prelude::*;
use serde_json::{Value, json};

fn actions(log: &Value) -> Vec<&str> {
    log["entries"]
        .as_array()
        .map(|entries| entries.iter().filter_map(|e| e["action"].as_str()).collect())
        .unwrap_or_default()
}

/// The caller's first team and their user ID, from `/me`.
async fn team_and_user(app: &TestApp, session: &str) -> Result<(String, String)> {
    let me = app.send(Method::GET, "/api/v1/me", Some(session), None).await?;
    let team = me.body["teams"][0]["id"].as_str().context("no team")?.to_owned();
    let user = me.body["user"]["id"].as_str().context("no user")?.to_owned();
    Ok((team, user))
}

#[gtest]
#[tokio::test]
async fn an_items_history_reads_newest_first_with_names_for_ids() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (session, heap) = app.register_as("ada@example.test", "Ada").await?;
    let ops = app.new_tag_id(&session, &heap, "ops").await?;
    let item = app
        .new_item(&session, &heap, json!({ "title": "Rotate keys", "effort": "m" }))
        .await?;
    let id = item["id"].as_str().context("no id")?;
    app.patch(
        &session,
        &app.item_url(&id).await?,
        &item["version"],
        json!({ "title": "Rotate all keys", "state": "in_progress", "need": "critical", "tag_ids": [ops] }),
    )
    .await?;
    app.new_item(&session, &heap, json!({ "title": "Something else" }))
        .await?;

    // Act
    let history = app
        .send(
            Method::GET,
            &format!("{}/audit?entity_id={id}", app.heap_url(&heap).await?),
            Some(&session),
            None,
        )
        .await?;

    // Assert
    expect_that!(history.status, eq(StatusCode::OK));
    expect_that!(
        actions(&history.body),
        elements_are![eq(&"item_updated"), eq(&"item_created")]
    );
    let edit = &history.body["entries"][0];
    expect_that!(edit["actor"]["display_name"], eq(&json!("Ada")));
    expect_that!(
        edit["entity"],
        eq(&json!({ "type": "item", "id": id, "label": "Rotate all keys" }))
    );
    expect_that!(
        edit["changes"],
        eq(&json!([
            { "field": "title", "label": "Title", "before": "Rotate keys", "after": "Rotate all keys", "text_diff": {
                "pieces": [
                    { "kind": "same", "text": "Rotate " },
                    { "kind": "added", "text": "all " },
                    { "kind": "same", "text": "keys" },
                ],
                "spacing_only": false,
            } },
            { "field": "state", "label": "State", "before": "Open", "after": "In progress", "text_diff": null },
            { "field": "need", "label": "Need", "before": "Expected", "after": "Critical", "text_diff": null },
            { "field": "tags", "label": "Tags", "before": null, "after": "ops", "text_diff": null },
        ]))
    );
    expect_that!(edit["diff"]["tags"]["after"], eq(&json!([ops])));
    expect_that!(
        history.body["entries"][1]["changes"],
        eq(&json!([
            { "field": "title", "label": "Title", "before": null, "after": "Rotate keys", "text_diff": null },
            { "field": "state", "label": "State", "before": null, "after": "Open", "text_diff": null },
            { "field": "need", "label": "Need", "before": null, "after": "Expected", "text_diff": null },
            { "field": "effort", "label": "Effort", "before": null, "after": "M", "text_diff": null },
        ]))
    );
    expect_that!(history.body["next_cursor"], eq(&Value::Null));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn pages_follow_on_without_gaps_or_repeats() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (session, heap) = app.register("ada@example.test").await?;
    for n in 0..4 {
        app.new_item(&session, &heap, json!({ "title": format!("Item {n}") }))
            .await?;
    }

    // Act
    let mut labels = Vec::new();
    let mut cursor: Option<String> = None;
    let mut pages = 0;
    loop {
        let after = cursor.as_ref().map(|c| format!("&cursor={c}")).unwrap_or_default();
        let page = app
            .send(
                Method::GET,
                &format!("{}/audit?limit=2{after}", app.heap_url(&heap).await?),
                Some(&session),
                None,
            )
            .await?;
        anyhow::ensure!(page.status == StatusCode::OK, "page: {}", page.body);
        pages += 1;
        for entry in page.body["entries"].as_array().context("no entries")? {
            labels.push(entry["entity"]["label"].as_str().unwrap_or_default().to_owned());
        }
        match page.body["next_cursor"].as_str() {
            Some(next) => cursor = Some(next.to_owned()),
            None => break,
        }
    }
    let invalid = app
        .send(
            Method::GET,
            &format!("{}/audit?cursor=nonsense", app.heap_url(&heap).await?),
            Some(&session),
            None,
        )
        .await?;

    // Assert
    expect_that!(pages, eq(3));
    expect_that!(
        labels,
        elements_are![eq("Item 3"), eq("Item 2"), eq("Item 1"), eq("Item 0"), eq("Personal")]
    );
    expect_that!(invalid.status, eq(StatusCode::BAD_REQUEST));
    expect_that!(invalid.body["code"], eq(&json!("invalid_cursor")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_teams_log_has_its_heaps_as_wholes_but_not_what_is_in_them() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (session, root) = app.register("ada@example.test").await?;
    let heap = app.child_heap(&session, &root, "Notes").await?;
    let (team, _) = team_and_user(&app, &session).await?;
    app.new_item(&session, &heap, json!({ "title": "Item" })).await?;
    let current = app
        .send(Method::GET, &app.heap_url(&heap).await?, Some(&session), None)
        .await?;
    app.patch(
        &session,
        &app.heap_url(&heap).await?,
        &current.body["version"],
        json!({ "name": "Work" }),
    )
    .await?;

    // Act
    let heap_history = app
        .send(
            Method::GET,
            &format!("{}/audit?entity_id={heap}", app.team_url(&team).await?),
            Some(&session),
            None,
        )
        .await?;

    // Assert
    expect_that!(
        actions(&heap_history.body),
        elements_are![eq(&"heap_updated"), eq(&"heap_created")]
    );
    expect_that!(heap_history.body["entries"][0]["entity"]["label"], eq(&json!("Work")));
    expect_that!(
        heap_history.body["entries"][0]["changes"],
        eq(&json!([{ "field": "name", "label": "Name", "before": "Notes", "after": "Work", "text_diff": null }]))
    );
    Ok(())
}

async fn get(app: &TestApp, session: &str, path: &str) -> Result<Value> {
    let response = app.send(Method::GET, path, Some(session), None).await?;
    anyhow::ensure!(response.status == StatusCode::OK, "GET {path}: {}", response.body);
    Ok(response.body)
}

#[gtest]
#[tokio::test]
async fn pages_follow_on_across_different_times() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (session, heap) = app.register("ada@example.test").await?;
    for n in 0..3 {
        app.clock.advance(domain::Duration::from_hours(1));
        app.new_item(&session, &heap, json!({ "title": format!("Item {n}") }))
            .await?;
    }

    // Act
    let first = get(&app, &session, &format!("{}/audit?limit=2", app.heap_url(&heap).await?)).await?;
    let cursor = first["next_cursor"].as_str().context("no cursor")?;
    let second = get(
        &app,
        &session,
        &format!("{}/audit?limit=2&cursor={cursor}", app.heap_url(&heap).await?),
    )
    .await?;

    // Assert
    let labels = |log: &Value| -> Vec<String> {
        log["entries"]
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .map(|e| e["entity"]["label"].as_str().unwrap_or_default().to_owned())
                    .collect()
            })
            .unwrap_or_default()
    };
    expect_that!(labels(&first), elements_are![eq("Item 2"), eq("Item 1")]);
    expect_that!(labels(&second), elements_are![eq("Item 0"), eq("Personal")]);
    expect_that!(second["next_cursor"], eq(&Value::Null));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_items_history_names_kind_and_stage_changes_and_leaves_the_defaults_out_of_its_creation() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (session, heap) = app.register("ada@example.test").await?;
    let item = app.new_item(&session, &heap, json!({ "title": "Rotate keys" })).await?;
    let id = item["id"].as_str().context("no id")?;
    app.clock.advance(domain::Duration::from_millis(1));
    let task = app
        .patch(
            &session,
            &app.item_url(&id).await?,
            &item["version"],
            json!({ "kind": "task" }),
        )
        .await?;
    app.clock.advance(domain::Duration::from_millis(1));
    app.patch(
        &session,
        &app.item_url(&id).await?,
        &task.body["version"],
        json!({ "stage": "with_context" }),
    )
    .await?;

    // Act
    let history = app
        .send(
            Method::GET,
            &format!("{}/audit?entity_id={id}", app.heap_url(&heap).await?),
            Some(&session),
            None,
        )
        .await?;

    // Assert
    expect_that!(
        history.body["entries"][0]["changes"],
        eq(
            &json!([{ "field": "stage", "label": "Stage", "before": "As written", "after": "With context", "text_diff": null }])
        )
    );
    expect_that!(
        history.body["entries"][1]["changes"],
        eq(&json!([{ "field": "kind", "label": "Kind", "before": "Note", "after": "Task", "text_diff": null }]))
    );
    let created: Vec<&str> = history.body["entries"][2]["changes"]
        .as_array()
        .context("no changes")?
        .iter()
        .filter_map(|change| change["field"].as_str())
        .collect();
    expect_that!(created, not(contains(eq(&"kind"))));
    expect_that!(created, not(contains(eq(&"stage"))));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_items_history_names_the_steps_added_and_ticked() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (session, heap) = app.register("ada@example.test").await?;
    let item = app.new_item(&session, &heap, json!({ "title": "Rotate keys" })).await?;
    let id = item["id"].as_str().context("no id")?;
    let item_url = app.item_url(&id).await?;
    app.clock.advance(domain::Duration::from_millis(1));
    app.patch(&session, &item_url, &item["version"], json!({ "kind": "task" }))
        .await?;
    app.clock.advance(domain::Duration::from_millis(1));
    app.send(
        Method::POST,
        &format!("{item_url}/steps"),
        Some(&session),
        Some(json!({ "title": "Run in staging" })),
    )
    .await?;
    app.clock.advance(domain::Duration::from_millis(1));
    app.patch(
        &session,
        &format!("{item_url}/steps/1"),
        &json!(1),
        json!({ "state": "ticked" }),
    )
    .await?;

    // Act
    let history = app
        .send(
            Method::GET,
            &format!("{}/audit?entity_id={id}", app.heap_url(&heap).await?),
            Some(&session),
            None,
        )
        .await?;

    // Assert
    let ticked = &history.body["entries"][0];
    expect_that!(ticked["phrase"], eq(&json!("changed a step of")));
    expect_that!(ticked["entity"]["label"], eq(&json!("Rotate keys")));
    expect_that!(
        ticked["changes"],
        eq(&json!([
            { "field": "step", "label": "Step", "before": null, "after": "Run in staging", "text_diff": null },
            { "field": "step_state", "label": "Step state", "before": "Open", "after": "Ticked", "text_diff": null },
        ]))
    );
    let added = &history.body["entries"][1];
    expect_that!(added["phrase"], eq(&json!("added a step to")));
    expect_that!(
        added["changes"],
        eq(
            &json!([{ "field": "step", "label": "Step", "before": null, "after": "Run in staging", "text_diff": null }])
        )
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_context_change_is_visible_to_members_and_described_as_context() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (admin, _) = app.register("admin@example.test").await?;
    let (member, _) = app.register("member@example.test").await?;
    let (team, heap) = app.shared_heap(&admin).await?;
    let (_, member_id) = team_and_user(&app, &member).await?;
    app.add_member(&team, &member_id).await?;
    let path = app.heap_url(&heap).await?;
    let current = app.send(Method::GET, &path, Some(&admin), None).await?;
    app.patch(
        &admin,
        &path,
        &current.body["version"],
        json!({ "context": "Docs in the wiki" }),
    )
    .await?;
    let item = app.new_item(&admin, &heap, json!({ "title": "Item" })).await?;
    let item_id = item["id"].as_str().context("no id")?;
    app.patch(
        &admin,
        &app.item_url(item_id).await?,
        &item["version"],
        json!({ "description": "Why it matters" }),
    )
    .await?;

    // Act
    let member_log = app
        .send(Method::GET, &format!("{path}/audit"), Some(&member), None)
        .await?;
    let item_log = app
        .send(
            Method::GET,
            &format!("{path}/audit?entity_id={item_id}"),
            Some(&admin),
            None,
        )
        .await?;

    // Assert
    expect_that!(actions(&member_log.body), contains(eq(&"heap_context_updated")));
    let entry = member_log.body["entries"]
        .as_array()
        .and_then(|entries| entries.iter().find(|e| e["action"] == "heap_context_updated"))
        .context("no entry")?;
    expect_that!(entry["phrase"], eq(&json!("changed the context of heap")));
    expect_that!(
        entry["changes"],
        eq(
            &json!([{ "field": "context", "label": "Context", "before": null, "after": "Docs in the wiki", "text_diff": null }])
        )
    );
    expect_that!(
        item_log.body["entries"][0]["changes"],
        eq(
            &json!([{ "field": "description", "label": "Context", "before": null, "after": "Why it matters", "text_diff": null }])
        )
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_task_created_directly_says_so_in_its_creation_entry() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (session, heap) = app.register("ada@example.test").await?;
    let item = app
        .new_item(&session, &heap, json!({ "title": "Rotate keys", "kind": "task" }))
        .await?;
    let id = item["id"].as_str().context("no id")?;

    // Act
    let entries = app.audit_entries(id).await?;

    // Assert
    expect_that!(entries[0].0, eq("item_created"));
    expect_that!(entries[0].1["kind"], eq(&json!("task")));
    Ok(())
}
