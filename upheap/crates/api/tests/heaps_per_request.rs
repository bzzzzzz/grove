//! One request ranks at most a fixed number of heaps: the list across heaps, Waiting for me
//! and a heap's list with its children keep those with the caller's highest heap priority and say how many they left
//! out.

mod common;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use common::TestApp;
use googletest::prelude::*;
use serde_json::{Value, json};
use service::across_heaps::MAX_HEAPS_PER_REQUEST;

/// The heaps besides the ones a test is about, so that two more fill the request.
const OTHERS: usize = MAX_HEAPS_PER_REQUEST - 2;

/// Ada, and three heaps beside her personal one that sort in the order of their names.
struct World {
    app: TestApp,
    session: String,
    personal: String,
    heaps: [String; 3],
}

async fn world(priorities: [i64; 3]) -> Result<World> {
    let app = TestApp::start().await?;
    let (session, personal) = app.register("ada@example.test").await?;
    let mut heaps = Vec::new();
    for (name, priority) in ["Aaa", "Bbb", "Ccc"].into_iter().zip(priorities) {
        let heap = app.child_heap(&session, &personal, name).await?;
        let set = app.set_priority(&session, &heap, priority).await?;
        anyhow::ensure!(set.status == StatusCode::OK, "priority failed: {}", set.body);
        heaps.push(heap);
    }
    let heaps = <[String; 3]>::try_from(heaps).map_err(|_| anyhow::anyhow!("three heaps"))?;
    Ok(World {
        app,
        session,
        personal,
        heaps,
    })
}

impl World {
    async fn child(&self, parent: &str, name: &str, priority: i64) -> Result<String> {
        let path = self.app.heap_url(parent).await?;
        let team = path.split("/heaps/").next().context("heap url")?;
        let heap = json!({ "name": name, "parent_id": parent });
        let made = self
            .app
            .send(Method::POST, &format!("{team}/heaps"), Some(&self.session), Some(heap))
            .await?;
        anyhow::ensure!(made.status == StatusCode::CREATED, "heap failed: {}", made.body);
        let child = made.body["id"].as_str().context("id")?;
        let set = self.app.set_priority(&self.session, child, priority).await?;
        anyhow::ensure!(set.status == StatusCode::OK, "priority failed: {}", set.body);
        Ok(child.to_owned())
    }

    /// Makes `OTHERS` heaps in `parent` with an item each. They have the highest priority, so none is left out.
    async fn add_others(&self, parent: &str) -> Result<Vec<Value>> {
        let mut items = Vec::new();
        for n in 0..OTHERS {
            let heap = self.child(parent, &format!("Other {n}"), 3).await?;
            let item = json!({ "title": "Another" });
            items.push(self.app.new_item(&self.session, &heap, item).await?);
        }
        Ok(items)
    }

    async fn ask(&self, item: &Value) -> Result<()> {
        let path = self.app.item_url(item["id"].as_str().context("id")?).await?;
        let question = json!({ "kind": "question", "text": "Which one?" });
        let asked = self
            .app
            .send(
                Method::POST,
                &format!("{path}/questions"),
                Some(&self.session),
                Some(question),
            )
            .await?;
        anyhow::ensure!(asked.status == StatusCode::CREATED, "ask failed: {}", asked.body);
        Ok(())
    }
}

async fn get(app: &TestApp, session: &str, path: &str) -> Result<Value> {
    let response = app.send(Method::GET, path, Some(session), None).await?;
    anyhow::ensure!(response.status == StatusCode::OK, "get failed: {}", response.body);
    Ok(response.body)
}

/// The titles in `group` but those of the other heaps' items, sorted.
fn titles(list: &Value, group: &str, title_of: impl Fn(&Value) -> &Value) -> Vec<String> {
    let mut titles: Vec<String> = list[group]
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|row| title_of(row).as_str().unwrap_or_default().to_owned())
                .collect()
        })
        .unwrap_or_default();
    titles.retain(|title| title != "Another");
    titles.sort();
    titles
}

#[gtest]
#[tokio::test]
async fn the_list_across_heaps_leaves_out_the_heap_with_the_lowest_priority() -> Result<()> {
    // Arrange
    let w = world([3, 1, 2]).await?;
    w.add_others(&w.personal).await?;
    for (heap, title) in w.heaps.iter().zip(["In Aaa", "In Bbb", "In Ccc"]) {
        w.app.new_item(&w.session, heap, json!({ "title": title })).await?;
    }

    // Act
    let list = get(&w.app, &w.session, "/api/v1/me/items").await?;

    // Assert
    expect_that!(
        titles(&list, "ranked", |row| &row["entry"]["item"]["title"]),
        elements_are![eq("In Aaa"), eq("In Ccc")]
    );
    expect_that!(list["count"], eq(&json!(MAX_HEAPS_PER_REQUEST)));
    expect_that!(list["heaps_left_out"], eq(&json!(1)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_list_across_heaps_leaves_nothing_out_under_the_cap() -> Result<()> {
    // Arrange
    let w = world([3, 1, 2]).await?;
    w.add_others(&w.personal).await?;
    for heap in &w.heaps[..2] {
        w.app.new_item(&w.session, heap, json!({ "title": "An item" })).await?;
    }

    // Act
    let list = get(&w.app, &w.session, "/api/v1/me/items").await?;

    // Assert
    expect_that!(list["count"], eq(&json!(MAX_HEAPS_PER_REQUEST)));
    expect_that!(list["heaps_left_out"], eq(&json!(0)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn equal_priorities_keep_the_earlier_heap() -> Result<()> {
    // Arrange
    let w = world([1, 1, 1]).await?;
    w.add_others(&w.personal).await?;
    for (heap, title) in w.heaps.iter().zip(["In Aaa", "In Bbb", "In Ccc"]) {
        w.app.new_item(&w.session, heap, json!({ "title": title })).await?;
    }

    // Act
    let list = get(&w.app, &w.session, "/api/v1/me/items").await?;

    // Assert
    expect_that!(
        titles(&list, "ranked", |row| &row["entry"]["item"]["title"]),
        elements_are![eq("In Aaa"), eq("In Bbb")]
    );
    expect_that!(list["heaps_left_out"], eq(&json!(1)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn waiting_for_me_leaves_out_the_rows_of_the_heap_with_the_lowest_priority() -> Result<()> {
    // Arrange
    let w = world([3, 1, 2]).await?;
    for item in w.add_others(&w.personal).await? {
        w.ask(&item).await?;
    }
    for (heap, title) in w.heaps.iter().zip(["In Aaa", "In Bbb", "In Ccc"]) {
        let item = w.app.new_item(&w.session, heap, json!({ "title": title })).await?;
        w.ask(&item).await?;
    }

    // Act
    let waiting = get(&w.app, &w.session, "/api/v1/me/waiting").await?;

    // Assert
    expect_that!(
        titles(&waiting, "rows", |row| &row["item"]["title"]),
        elements_are![eq("In Aaa"), eq("In Ccc")]
    );
    expect_that!(waiting["count"], eq(&json!(MAX_HEAPS_PER_REQUEST)));
    expect_that!(waiting["heaps_left_out"], eq(&json!(1)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_heap_with_children_keeps_itself_and_the_child_with_the_higher_priority() -> Result<()> {
    // Arrange
    let w = world([1, 1, 1]).await?;
    let parent = &w.heaps[0];
    w.add_others(parent).await?;
    for (name, priority) in [("Low child", 1), ("High child", 3)] {
        let child = w.child(parent, name, priority).await?;
        w.app.new_item(&w.session, &child, json!({ "title": name })).await?;
    }
    w.app
        .new_item(&w.session, parent, json!({ "title": "In parent" }))
        .await?;

    // Act
    let list = get(
        &w.app,
        &w.session,
        &format!("{}/items?children=direct", w.app.heap_url(parent).await?),
    )
    .await?;

    // Assert
    expect_that!(
        titles(&list, "ranked", |row| &row["item"]["title"]),
        elements_are![eq("High child"), eq("In parent")]
    );
    expect_that!(list["child_heaps"].as_array().map(Vec::len), some(eq(OTHERS + 1)));
    expect_that!(list["heaps_left_out"], eq(&json!(1)));
    Ok(())
}
