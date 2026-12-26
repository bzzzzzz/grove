//! Tags: creating and renaming them, and putting them on items.

mod common;

use anyhow::Result;
use axum::http::StatusCode;
use common::{TestApp, TestResponse, field_refusal, id_of, names, refusal, registered};
use googletest::prelude::*;
use serde_json::{Value, json};

/// Makes an item called "Task" with `tags`. Returns it and its path.
async fn task(app: &TestApp, session: &str, heap: &str, tags: &[&str]) -> Result<(Value, String)> {
    let item = app
        .new_item(session, heap, json!({ "title": "Task", "tag_ids": tags }))
        .await?;
    let path = app.item_url(id_of(&item)).await?;
    Ok((item, path))
}

/// The path of the heap's tags.
async fn tags_path(app: &TestApp, heap: &str) -> Result<String> {
    Ok(format!("{}/tags", app.heap_url(heap).await?))
}

/// Ada's heap with a tag called "ops". Returns the app, her session, the heap and the tag's ID.
async fn heap_with_ops() -> Result<(TestApp, String, String, String)> {
    let (app, session, heap) = registered().await?;
    let ops = app.new_tag_id(&session, &heap, "ops").await?;
    Ok((app, session, heap, ops))
}

/// Changes `tag`, as the API returned it, with `body`.
async fn edit_tag(app: &TestApp, session: &str, heap: &str, tag: &Value, body: Value) -> Result<TestResponse> {
    let path = format!("{}/{}", tags_path(app, heap).await?, id_of(tag));
    app.patch(session, &path, &tag["version"], body).await
}

#[gtest]
#[tokio::test]
async fn items_carry_their_tags_by_name() -> Result<()> {
    // Arrange
    let (app, session, heap, ops) = heap_with_ops().await?;
    let backend = app.new_tag_id(&session, &heap, "Backend").await?;

    // Act
    let created = app
        .create_item(
            &session,
            &heap,
            json!({ "title": "Rotate keys", "tag_ids": [ops, backend, ops] }),
        )
        .await?;
    let list = app.items(&session, &heap, "").await?;
    let tags = app.read(&session, &tags_path(&app, &heap).await?).await?;

    // Assert
    expect_that!(created.status, eq(StatusCode::CREATED));
    expect_that!(names(&created.body, "tags"), elements_are![eq(&"Backend"), eq(&"ops")]);
    expect_that!(
        names(&list["ranked"][0]["item"], "tags"),
        elements_are![eq(&"Backend"), eq(&"ops")]
    );
    expect_that!(tags["tags"].as_array().map(Vec::len), some(eq(2)));
    expect_that!(tags["allowed_actions"], eq(&json!(["create"])));
    expect_that!(tags["tags"][0]["allowed_actions"], eq(&json!(["edit"])));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn tag_names_are_unique_per_heap_ignoring_case() -> Result<()> {
    // Arrange
    let (app, session, heap) = registered().await?;
    let (other_session, other_heap) = app.register("bob@example.test").await?;
    app.new_tag_id(&session, &heap, "Infra").await?;
    let ops = app.create_tag(&session, &heap, "ops").await?;

    // Act
    let same_heap = app.create_tag(&session, &heap, "  infra ").await?;
    let other_heap = app.create_tag(&other_session, &other_heap, "Infra").await?;
    let rename_onto = edit_tag(&app, &session, &heap, &ops.body, json!({ "name": "INFRA" })).await?;
    let recase_self = edit_tag(&app, &session, &heap, &ops.body, json!({ "name": "Ops" })).await?;

    // Assert
    expect_that!(same_heap.status, eq(StatusCode::CONFLICT));
    expect_that!(same_heap.body["code"], eq(&json!("tag_name_taken")));
    expect_that!(other_heap.status, eq(StatusCode::CREATED));
    expect_that!(rename_onto.body["code"], eq(&json!("tag_name_taken")));
    expect_that!(recase_self.status, eq(StatusCode::OK));
    expect_that!(recase_self.body["name"], eq(&json!("Ops")));
    expect_that!(recase_self.body["version"], eq(&json!(2)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn renaming_a_tag_renames_it_on_every_item() -> Result<()> {
    // Arrange
    let (app, session, heap) = registered().await?;
    let tag = app.create_tag(&session, &heap, "infra").await?;
    let tag_id = id_of(&tag.body);
    let (_, path) = task(&app, &session, &heap, &[tag_id]).await?;

    // Act
    let renamed = edit_tag(
        &app,
        &session,
        &heap,
        &tag.body,
        json!({ "name": "platform", "description": "Shared services" }),
    )
    .await?;
    let reloaded = app.read(&session, &path).await?;

    // Assert
    expect_that!(renamed.body["description"], eq(&json!("Shared services")));
    expect_that!(names(&reloaded, "tags"), elements_are![eq(&"platform")]);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn tags_can_be_removed_from_an_item_and_added_back() -> Result<()> {
    // Arrange
    let (app, session, heap, ops) = heap_with_ops().await?;
    let docs = app.new_tag_id(&session, &heap, "docs").await?;
    let (item, path) = task(&app, &session, &heap, &[&ops]).await?;

    // Act
    let swapped = app
        .patch(&session, &path, &item["version"], json!({ "tag_ids": [docs] }))
        .await?;
    let cleared = app
        .patch(&session, &path, &swapped.body["version"], json!({ "tag_ids": [] }))
        .await?;
    let restored = app
        .patch(
            &session,
            &path,
            &cleared.body["version"],
            json!({ "tag_ids": [ops, docs] }),
        )
        .await?;
    let unchanged = app
        .patch(
            &session,
            &path,
            &restored.body["version"],
            json!({ "tag_ids": [docs, ops] }),
        )
        .await?;

    // Assert
    expect_that!(names(&swapped.body, "tags"), elements_are![eq(&"docs")]);
    expect_that!(names(&cleared.body, "tags"), is_empty());
    expect_that!(names(&restored.body, "tags"), elements_are![eq(&"docs"), eq(&"ops")]);
    expect_that!(unchanged.body["version"], eq(&restored.body["version"]));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn tags_from_another_heap_are_refused() -> Result<()> {
    // Arrange
    let (app, session, heap) = registered().await?;
    let (other_session, other_heap) = app.register("bob@example.test").await?;
    let foreign = app.new_tag_id(&other_session, &other_heap, "theirs").await?;
    let (item, path) = task(&app, &session, &heap, &[]).await?;

    // Act
    let on_create = app
        .create_item(&session, &heap, json!({ "title": "x", "tag_ids": [foreign] }))
        .await?;
    let on_edit = app
        .patch(&session, &path, &item["version"], json!({ "tag_ids": [foreign] }))
        .await?;
    let unknown = app
        .create_item(
            &session,
            &heap,
            json!({ "title": "x", "tag_ids": ["00000000-0000-7000-8000-000000000000"] }),
        )
        .await?;

    // Assert
    for response in [&on_create, &on_edit, &unknown] {
        expect_that!(
            field_refusal(response),
            eq((StatusCode::UNPROCESSABLE_ENTITY, "tag_not_in_heap", "tag_ids"))
        );
    }
    Ok(())
}

/// Ada's item with the tag "ops".
struct Tagged {
    app: TestApp,
    session: String,
    heap: String,
    /// The tag's ID.
    ops: String,
    /// The item as it was made.
    item: Value,
    path: String,
}

async fn tagged() -> Result<Tagged> {
    let (app, session, heap, ops) = heap_with_ops().await?;
    let (item, path) = task(&app, &session, &heap, &[&ops]).await?;
    Ok(Tagged {
        app,
        session,
        heap,
        ops,
        item,
        path,
    })
}

impl Tagged {
    /// Changes the item at `version`.
    async fn patch(&self, version: &Value, body: Value) -> Result<TestResponse> {
        self.app.patch(&self.session, &self.path, version, body).await
    }
}

#[gtest]
#[tokio::test]
async fn closed_items_keep_their_tags_until_reopened() -> Result<()> {
    // Arrange
    let t = tagged().await?;
    let done = t.patch(&t.item["version"], json!({ "state": "done" })).await?;

    // Act
    let retag = t.patch(&done.body["version"], json!({ "tag_ids": [] })).await?;
    let closed = t.app.closed_items(&t.session, &t.heap).await?;

    // Assert
    expect_that!(retag.status, eq(StatusCode::CONFLICT));
    expect_that!(retag.body["code"], eq(&json!("item_closed")));
    expect_that!(names(&closed["items"][0], "tags"), elements_are![eq(&"ops")]);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn taking_a_tag_off_an_item_is_audited() -> Result<()> {
    // Arrange
    let t = tagged().await?;

    // Act
    t.patch(&t.item["version"], json!({ "tag_ids": [] })).await?;
    let updated = t.app.audit_diffs(id_of(&t.item), "item_updated").await?;

    // Assert
    expect_that!(
        updated,
        elements_are![eq(&json!({ "tags": { "before": [t.ops], "after": [] } }))]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn null_tag_ids_are_refused_rather_than_ignored() -> Result<()> {
    // Arrange
    let t = tagged().await?;

    // Act
    let null = t.patch(&t.item["version"], json!({ "tag_ids": null })).await?;

    // Assert
    expect_that!(refusal(&null), eq((StatusCode::BAD_REQUEST, "invalid_body")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_new_tag_gets_a_colour_a_given_one_is_kept_and_items_carry_it() -> Result<()> {
    // Arrange
    let (app, session, heap) = registered().await?;
    let path = tags_path(&app, &heap).await?;

    // Act
    let first = app.create_tag(&session, &heap, "infra").await?;
    let second = app.create_tag(&session, &heap, "ops").await?;
    let given = app
        .post(&session, &path, json!({ "name": "docs", "color": "rose" }))
        .await?;
    let item = app
        .create_item(
            &session,
            &heap,
            json!({ "title": "Task", "tag_ids": [first.body["id"]] }),
        )
        .await?;

    // Assert
    expect_that!(first.body["color"].is_string(), eq(true));
    expect_that!(second.body["color"].is_string(), eq(true));
    expect_that!(second.body["color"], not(eq(&first.body["color"])));
    expect_that!(given.body["color"], eq(&json!("rose")));
    expect_that!(item.body["tags"][0]["color"], eq(&first.body["color"]));
    Ok(())
}

/// The tag "infra" in a person's heap. Returns the app, the session, the heap's ID, the path of its tags and the tag.
async fn infra_tag() -> Result<(TestApp, String, String, String, TestResponse)> {
    let (app, session, heap) = registered().await?;
    let path = tags_path(&app, &heap).await?;
    let tag = app.create_tag(&session, &heap, "infra").await?;
    Ok((app, session, heap, path, tag))
}

#[gtest]
#[tokio::test]
async fn a_colour_outside_the_palette_is_refused() -> Result<()> {
    // Arrange
    let (app, session, heap, path, tag) = infra_tag().await?;

    // Act
    let created = app
        .post(&session, &path, json!({ "name": "ops", "color": "mauve" }))
        .await?;
    let edited = edit_tag(&app, &session, &heap, &tag.body, json!({ "color": "mauve" })).await?;

    let cleared = edit_tag(&app, &session, &heap, &tag.body, json!({ "color": null })).await?;

    // Assert
    expect_that!(cleared.status, eq(StatusCode::BAD_REQUEST));
    expect_that!(
        field_refusal(&created),
        eq((StatusCode::UNPROCESSABLE_ENTITY, "value_unknown", "color"))
    );
    expect_that!(
        refusal(&edited),
        eq((StatusCode::UNPROCESSABLE_ENTITY, "value_unknown"))
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn changing_a_colour_bumps_the_version_and_shows_in_the_history() -> Result<()> {
    // Arrange
    let (app, session, heap) = registered().await?;
    let path = tags_path(&app, &heap).await?;
    let tag = app
        .post(&session, &path, json!({ "name": "infra", "color": "rose" }))
        .await?;
    let tag_id = id_of(&tag.body);

    // Act
    let same = edit_tag(&app, &session, &heap, &tag.body, json!({ "color": "rose" })).await?;
    let edited = edit_tag(&app, &session, &heap, &tag.body, json!({ "color": "teal" })).await?;
    let history = app.history(&session, &heap, tag_id).await?;

    // Assert
    expect_that!(same.body["version"], eq(&tag.body["version"]));
    expect_that!(edited.body["color"], eq(&json!("teal")));
    expect_that!(
        edited.body["version"].as_u64(),
        some(gt(tag.body["version"].as_u64().unwrap_or_default()))
    );
    expect_that!(
        history["entries"][0]["changes"],
        eq(&json!([
            { "field": "color", "label": "Colour", "before": "Rose", "after": "Teal", "text_diff": null },
        ]))
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_field_the_tag_requests_do_not_have_is_refused_and_nothing_is_saved() -> Result<()> {
    // Arrange
    let (app, session, heap, tags, tag) = infra_tag().await?;

    // Act
    let created = app
        .post(&session, &tags, json!({ "name": "ops", "shade": "dark" }))
        .await?;
    let renamed = edit_tag(
        &app,
        &session,
        &heap,
        &tag.body,
        json!({ "name": "platform", "shade": "dark" }),
    )
    .await?;
    let listed = app.read(&session, &tags).await?;

    // Assert
    expect_that!(created.status, eq(StatusCode::BAD_REQUEST));
    expect_that!(renamed.status, eq(StatusCode::BAD_REQUEST));
    expect_that!(
        listed["tags"]
            .as_array()
            .map(|tags| tags.iter().filter_map(|t| t["name"].as_str()).collect::<Vec<_>>()),
        some(elements_are![eq(&"infra")])
    );
    Ok(())
}
