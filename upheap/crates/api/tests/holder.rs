//! Whose agent has an item: `holder` on every item, the item's `turns` with who held and ended each.

mod common;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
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
    let (ben, _) = app.register("ben@example.test").await?;
    let (team, heap) = app.shared_heap(&ada).await?;
    let ada_id = user_id(&app, &ada).await?;
    let ben_id = user_id(&app, &ben).await?;
    app.add_member(&team, &ben_id).await?;
    for session in [&ada, &ben] {
        let accepted = app.accept_heap(session, &heap).await?;
        anyhow::ensure!(accepted.status == StatusCode::OK, "accept failed: {}", accepted.body);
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

async fn user_id(app: &TestApp, session: &str) -> Result<String> {
    let me = app.send(Method::GET, "/api/v1/me", Some(session), None).await?;
    Ok(me.body["user"]["id"].as_str().context("no user id")?.to_owned())
}

impl World {
    async fn item_path(&self, key: &str) -> Result<String> {
        Ok(format!("{}/items/{key}", self.app.heap_url(&self.heap).await?))
    }

    async fn add(&self, title: &str) -> Result<String> {
        let item = self
            .app
            .new_item(&self.ada, &self.heap, json!({ "title": title, "description": "Why" }))
            .await?;
        Ok(item["key"].as_str().context("no key")?.to_owned())
    }

    /// Ada sends the item.
    async fn send(&self, key: &str) -> Result<()> {
        let sent = self
            .app
            .send(
                Method::POST,
                &format!("{}/turn", self.item_path(key).await?),
                Some(&self.ada),
                Some(json!({ "reach": "one" })),
            )
            .await?;
        anyhow::ensure!(sent.status == StatusCode::CREATED, "send failed: {}", sent.body);
        Ok(())
    }

    async fn take_back(&self, session: &str, key: &str) -> Result<()> {
        let taken = self
            .app
            .send(
                Method::DELETE,
                &format!("{}/turn", self.item_path(key).await?),
                Some(session),
                None,
            )
            .await?;
        anyhow::ensure!(taken.status == StatusCode::OK, "take back failed: {}", taken.body);
        Ok(())
    }

    async fn get(&self, session: &str, key: &str) -> Result<Value> {
        let path = self.item_path(key).await?;
        Ok(self.app.send(Method::GET, &path, Some(session), None).await?.body)
    }

    /// The item with `key` as the heap's list shows it to `session`.
    async fn listed(&self, session: &str, key: &str) -> Result<Value> {
        let listed = self
            .app
            .send(
                Method::GET,
                &format!("{}/items", self.app.heap_url(&self.heap).await?),
                Some(session),
                None,
            )
            .await?;
        ["pinned", "ranked", "blocked"]
            .iter()
            .filter_map(|group| listed.body[group].as_array())
            .flatten()
            .find(|row| row["item"]["key"] == json!(key))
            .map(|row| row["item"].clone())
            .context("the item isn't listed")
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
