//! A heap holds a bounded number of items that aren't closed, reminders to come counted: adding, reopening and
//! moving an item into a full heap is refused with `heap_full`.

mod common;

use anyhow::Result;
use axum::http::{Method, StatusCode};
use common::{TestApp, TestResponse, id_of, refusal, registered};
use domain::item::MAX_HEAP_OPEN_ITEMS;
use googletest::prelude::*;
use serde_json::{Value, json};

struct World {
    app: TestApp,
    session: String,
    heap: String,
}

async fn world() -> Result<World> {
    let (app, session, heap) = registered().await?;
    app.accept_heap(&session, &heap).await?;
    Ok(World { app, session, heap })
}

impl World {
    async fn add(&self, heap: &str, title: &str) -> Result<TestResponse> {
        self.app
            .create_item(&self.session, heap, json!({ "title": title }))
            .await
    }

    /// Fills `heap` to the cap with notes and a reminder that hasn't arrived. Returns the first note.
    async fn fill(&self, heap: &str) -> Result<Value> {
        let first = self
            .app
            .new_item(&self.session, heap, json!({ "title": "One" }))
            .await?;
        self.app
            .new_item(
                &self.session,
                heap,
                json!({ "title": "Later", "kind": "reminder", "due": { "date": "2999-01-01", "firm": false } }),
            )
            .await?;
        self.app.copy_item(&first, MAX_HEAP_OPEN_ITEMS - 2).await?;
        Ok(first)
    }

    async fn close(&self, item: &Value) -> Result<()> {
        self.app
            .change_item(&self.session, item, json!({ "state": "done" }))
            .await?;
        Ok(())
    }

    /// `POST …/{action}` on the item, at the version it has now.
    async fn act(&self, item: &Value, action: &str, body: Option<Value>) -> Result<TestResponse> {
        let url = self.app.item_url(id_of(item)).await?;
        let version = self.app.read(&self.session, &url).await?["version"].clone();
        self.app
            .send_at(Method::POST, &self.session, &format!("{url}/{action}"), &version, body)
            .await
    }

    async fn reopen(&self, item: &Value) -> Result<TestResponse> {
        self.act(item, "reopen", None).await
    }

    async fn move_to(&self, item: &Value, heap: &str) -> Result<TestResponse> {
        self.act(item, "move", Some(json!({ "heap_id": heap }))).await
    }
}

#[gtest]
#[tokio::test]
async fn adding_to_a_full_heap_is_refused_until_an_item_closes() -> Result<()> {
    // Arrange
    let w = world().await?;
    let first = w.fill(&w.heap).await?;

    // Act
    let refused = w.add(&w.heap, "Four").await?;
    w.close(&first).await?;
    let allowed = w.add(&w.heap, "Four").await?;

    // Assert
    expect_that!(refusal(&refused), eq((StatusCode::CONFLICT, "heap_full")));
    expect_that!(allowed.status, eq(StatusCode::CREATED));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn reopening_into_a_full_heap_is_refused() -> Result<()> {
    // Arrange
    let w = world().await?;
    let closed = w.app.new_item(&w.session, &w.heap, json!({ "title": "Old" })).await?;
    w.close(&closed).await?;
    w.fill(&w.heap).await?;

    // Act
    let refused = w.reopen(&closed).await?;

    // Assert
    expect_that!(refusal(&refused), eq((StatusCode::CONFLICT, "heap_full")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn moving_into_a_full_heap_is_refused_and_the_item_stays() -> Result<()> {
    // Arrange
    let w = world().await?;
    let target = w.app.child_heap(&w.session, &w.heap, "Full").await?;
    w.fill(&target).await?;
    let item = w.app.new_item(&w.session, &w.heap, json!({ "title": "Mover" })).await?;

    // Act
    let refused = w.move_to(&item, &target).await?;
    let read = w.app.read(&w.session, &w.app.item_url(id_of(&item)).await?).await?;

    // Assert
    expect_that!(refusal(&refused), eq((StatusCode::CONFLICT, "heap_full")));
    expect_that!(read["heap_id"], eq(&json!(w.heap)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn splitting_a_note_in_a_full_heap_is_refused() -> Result<()> {
    // Arrange
    let w = world().await?;
    let note = w.fill(&w.heap).await?;

    // Act
    let refused = w
        .app
        .create_item(
            &w.session,
            &w.heap,
            json!({ "title": "Part", "kind": "task", "origin": { "item_id": id_of(&note), "age": "keep" } }),
        )
        .await?;

    // Assert
    expect_that!(refusal(&refused), eq((StatusCode::CONFLICT, "heap_full")));
    Ok(())
}
