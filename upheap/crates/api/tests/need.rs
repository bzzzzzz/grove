//! Need: required on every new item, changed but never cleared, and counted in the ranking.

mod common;

use anyhow::Result;
use axum::http::StatusCode;
use common::{own_item, refusal, registered};
use googletest::prelude::*;
use serde_json::{Value, json};

#[gtest]
#[tokio::test]
async fn a_new_item_must_say_how_much_it_is_needed() -> Result<()> {
    // Arrange
    let (app, session, heap) = registered().await?;
    let items = format!("{}/items", app.heap_url(&heap).await?);

    // Act
    let missing = app.post(&session, &items, json!({ "title": "Task" })).await?;
    let unknown = app
        .post(&session, &items, json!({ "title": "Task", "need": "urgent" }))
        .await?;
    let created = app
        .post(&session, &items, json!({ "title": "Task", "need": "nice_to_have" }))
        .await?;

    // Assert
    expect_that!(missing.status, eq(StatusCode::BAD_REQUEST));
    expect_that!(missing.body["code"], eq(&json!("invalid_body")));
    expect_that!(unknown.status, eq(StatusCode::BAD_REQUEST));
    expect_that!(unknown.body["code"], eq(&json!("invalid_body")));
    expect_that!(created.status, eq(StatusCode::CREATED));
    expect_that!(created.body["need"], eq(&json!("nice_to_have")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn need_can_be_changed_but_not_cleared() -> Result<()> {
    // Arrange
    let item = own_item(json!({ "title": "Task", "need": "idea" })).await?;
    let version = item.get().await?["version"].clone();

    // Act
    let null = item.patch(&version, json!({ "need": null })).await?;
    let changed = item.patch(&version, json!({ "need": "critical" })).await?;

    // Assert
    expect_that!(refusal(&null), eq((StatusCode::BAD_REQUEST, "invalid_body")));
    expect_that!(changed.status, eq(StatusCode::OK));
    expect_that!(changed.body["need"], eq(&json!("critical")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_critical_item_ranks_above_an_idea_and_says_why() -> Result<()> {
    // Arrange
    let (app, session, heap) = registered().await?;
    app.new_item(
        &session,
        &heap,
        json!({ "title": "Dark mode", "need": "idea", "effort": "s", "impact": "xl" }),
    )
    .await?;
    app.clock.advance(domain::Duration::from_days(10));
    app.new_item(
        &session,
        &heap,
        json!({ "title": "Renew the certificate", "need": "critical" }),
    )
    .await?;

    // Act
    let list = app.items(&session, &heap, "").await?;

    // Assert
    expect_that!(list["ranked"][0]["item"]["title"], eq(&json!("Renew the certificate")));
    expect_that!(
        list["ranked"][0]["contributors"][0],
        eq(&json!({ "factor": "need", "label": "Need: Critical", "share_percent": 100 }))
    );
    Ok(())
}

/// The list with `query` of a heap with the item that comes first in it, and after that an idea from each of `ideas`.
async fn list_of_top_and(ideas: &[Value], query: &str) -> Result<Value> {
    let (app, session, heap) = registered().await?;
    let top = json!({ "title": "Renew the certificate", "need": "critical", "effort": "s", "impact": "xl" });
    app.new_item(&session, &heap, top).await?;
    for idea in ideas {
        let mut body = idea.clone();
        body["need"] = json!("idea");
        app.new_item(&session, &heap, body).await?;
    }
    app.items(&session, &heap, query).await
}

/// Checks that nothing holds the first item of `list` back, and that the second, an idea without a due date, is held
/// back by those and by its size, as `size` words it.
fn expect_second_held_back(list: &Value, size: &str) {
    expect_that!(list["ranked"][0]["held_back_by"], eq(&json!([])));
    expect_that!(
        list["ranked"][1]["held_back_by"],
        eq(&json!([
            { "gap": "need", "label": "Need: Idea" },
            { "gap": "due", "label": "No due date" },
            { "gap": "size", "label": size },
        ]))
    );
}

#[gtest]
#[tokio::test]
async fn a_ranked_item_says_what_holds_it_back_and_the_first_one_says_nothing() -> Result<()> {
    // Act
    let list = list_of_top_and(&[json!({ "title": "Dark mode" })], "").await?;

    // Assert
    expect_second_held_back(&list, "Effort and impact not set");
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_first_item_listed_says_nothing_even_when_it_is_not_the_top_of_the_heap() -> Result<()> {
    // Act: a filter leaves out the heap's top item, so the two left are first and second in the list.
    let ideas = ["Dark mode", "Export"].map(|title| json!({ "title": title, "effort": "m" }));
    let list = list_of_top_and(&ideas, "?effort=m").await?;

    // Assert
    expect_that!(list["ranked"][0]["position"], eq(&json!(1)));
    expect_second_held_back(&list, "Impact not set, counts as S");
    Ok(())
}

#[gtest]
#[tokio::test]
async fn under_another_sort_nothing_holds_an_item_back() -> Result<()> {
    // Act: sorted by due date, the fields the gaps name don't move an item in the list.
    let list = list_of_top_and(&[json!({ "title": "Dark mode" })], "?sort=due").await?;

    // Assert
    expect_that!(list["ranked"].as_array().map(Vec::len), some(eq(2)));
    expect_that!(list["ranked"][0]["held_back_by"], eq(&json!([])));
    expect_that!(list["ranked"][1]["held_back_by"], eq(&json!([])));
    Ok(())
}
