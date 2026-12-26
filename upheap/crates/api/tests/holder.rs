//! Whose agent has an item: `holder` on every item, the item's `turns` with who held and ended each.

mod common;

use anyhow::{Context, Result};
use axum::http::StatusCode;
use common::TestApp;
use googletest::prelude::*;
use serde_json::{Value, json};

/// Ada and Ben in one shared team with one heap, which is among both their agent heaps.
struct World {
    app: TestApp,
    ada: String,
    ben: String,
    ada_id: String,
    ben_id: String,
    heap: String,
}

async fn world() -> Result<World> {
    let app = TestApp::start().await?;
    let (ada, _) = app.register("ada@example.test").await?;
    let (team, heap) = app.shared_heap(&ada).await?;
    let ben = app.register_member(&team, "ben@example.test").await?;
    let ada_id = app.user_id(&ada).await?;
    let ben_id = app.user_id(&ben).await?;
    for session in [&ada, &ben] {
        app.accept_heap(session, &heap)
            .await?
            .ensure(StatusCode::OK, "accept")?;
    }
    Ok(World {
        app,
        ada,
        ben,
        ada_id,
        ben_id,
        heap,
    })
}

impl World {
    async fn add(&self, title: &str) -> Result<String> {
        self.app
            .new_item_key(&self.ada, &self.heap, json!({ "title": title, "description": "Why" }))
            .await
    }

    /// Ada sends the item.
    async fn send(&self, key: &str) -> Result<()> {
        self.app
            .send_turn(&self.ada, &self.heap, key, json!({ "reach": "one" }))
            .await?
            .ensure(StatusCode::CREATED, "send")?;
        Ok(())
    }

    async fn take_back(&self, session: &str, key: &str) -> Result<()> {
        self.app
            .take_back(session, &self.heap, key)
            .await?
            .ensure(StatusCode::OK, "take back")?;
        Ok(())
    }

    async fn get(&self, session: &str, key: &str) -> Result<Value> {
        self.app.get_item(session, &self.heap, key).await
    }

    /// The item with `key` as the heap's list shows it to `session`.
    async fn listed(&self, session: &str, key: &str) -> Result<Value> {
        self.app.listed_item(session, &self.heap, key).await
    }
}

#[gtest]
#[tokio::test]
async fn everyone_sees_whose_agent_has_an_item_and_an_unsent_item_has_no_holder() -> Result<()> {
    // Arrange
    let w = world().await?;
    let sent = w.add("Rotate the certs").await?;
    let unsent = w.add("Water the plants").await?;
    w.send(&sent).await?;

    // Act
    let read = w.get(&w.ben, &sent).await?;
    let listed = w.listed(&w.ben, &sent).await?;
    let unsent_read = w.get(&w.ben, &unsent).await?;
    let unsent_listed = w.listed(&w.ben, &unsent).await?;

    // Assert
    for item in [&read, &listed] {
        expect_that!(item["holder"]["id"], eq(&json!(w.ada_id)));
        expect_that!(item["holder"]["display_name"], eq(&json!("Tester")));
    }
    expect_that!(read["holder"], eq(&read["turn"]["opened_by"]));
    expect_that!(unsent_read["holder"], eq(&Value::Null));
    expect_that!(unsent_listed["holder"], eq(&Value::Null));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_item_lists_its_ended_turns_with_who_held_and_who_ended_each() -> Result<()> {
    // Arrange: Ada sends the item and Ben takes it back.
    let w = world().await?;
    let key = w.add("Rotate the certs").await?;
    w.send(&key).await?;
    w.take_back(&w.ben, &key).await?;

    // Act
    let by_ada = w.get(&w.ada, &key).await?;
    let by_ben = w.get(&w.ben, &key).await?;
    let listed = w.listed(&w.ada, &key).await?;

    // Assert
    for read in [&by_ada, &by_ben] {
        let turns = read["turns"].as_array().context("no turns")?;
        expect_that!(turns.len(), eq(1));
        expect_that!(turns[0]["held_by"]["id"], eq(&json!(w.ada_id)));
        expect_that!(turns[0]["end"], eq("taken_back"));
        expect_that!(turns[0]["ended_by"]["id"], eq(&json!(w.ben_id)));
        expect_that!(turns[0]["opened_label"].as_str(), some(not(eq(""))));
        expect_that!(turns[0]["ended_label"].as_str(), some(not(eq(""))));
        expect_that!(turns[0]["ended_at"].as_i64(), some(anything()));
    }
    expect_that!(by_ada["holder"], eq(&Value::Null));
    expect_that!(listed["turns"], eq(&Value::Null));
    Ok(())
}
