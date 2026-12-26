//! Comments on an item: adding, numbering, who may, and the rules around them.

mod common;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use common::{CSRF, actions, allowed_actions, own_note};
use googletest::prelude::*;
use serde_json::{Value, json};

#[gtest]
#[tokio::test]
async fn comments_are_numbered_in_order_and_leave_the_items_version_alone() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    let before = note.get().await?;

    // Act
    let first = note
        .comment(json!({ "body": "  Use the internal CA\nfor staging.  " }))
        .await?;
    note.app.clock.advance(domain::Duration::from_days(2));
    let second = note.comment(json!({ "body": "Done." })).await?;
    let after = note.get().await?;

    // Assert
    expect_that!(first.status, eq(StatusCode::CREATED));
    expect_that!(first.body["comments"].as_array().map(Vec::len), some(eq(1)));
    let one = &first.body["comments"][0];
    expect_that!(one["number"], eq(&json!(1)));
    expect_that!(one["body"], eq(&json!("Use the internal CA\nfor staging.")));
    expect_that!(one["created_by"]["display_name"], eq(&json!("Tester")));
    expect_that!(one["created_at"].is_i64(), eq(true));
    expect_that!(one["created_label"].is_string(), eq(true));
    expect_that!(second.status, eq(StatusCode::CREATED));
    expect_that!(second.body["comments"][1]["number"], eq(&json!(2)));
    expect_that!(second.body["comments"][1]["body"], eq(&json!("Done.")));
    expect_that!(second.body["version"], eq(&before["version"]));
    expect_that!(after["version"], eq(&before["version"]));
    expect_that!(after["comments"], eq(&second.body["comments"]));
    expect_that!(before["comments"], eq(&json!([])));
    // The label is worded when the item is read: the first comment is two days old by then.
    expect_that!(
        after["comments"][0]["created_label"],
        not(eq(&after["comments"][1]["created_label"]))
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_closed_item_takes_a_comment_and_offers_it() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    let item = note.get().await?;
    note.app
        .patch(
            &note.session,
            &note.app.item_path(&note.heap, &note.key).await?,
            &item["version"],
            json!({ "state": "done" }),
        )
        .await?
        .ensure(StatusCode::OK, "close")?;

    // Act
    let added = note.comment(json!({ "body": "Rotated on Friday." })).await?;

    // Assert
    expect_that!(added.status, eq(StatusCode::CREATED));
    expect_that!(added.body["state"], eq(&json!("done")));
    expect_that!(added.body["comments"][0]["body"], eq(&json!("Rotated on Friday.")));
    expect_that!(
        allowed_actions(&added.body),
        elements_are![eq(&"reopen"), eq(&"comment")]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_open_item_offers_the_comment_action() -> Result<()> {
    // Arrange
    let note = own_note().await?;

    // Act
    let item = note.get().await?;

    // Assert
    expect_that!(allowed_actions(&item), contains(eq(&"comment")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_comment_in_an_archived_heap_is_refused() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    note.app.set_heap_archived(&note.heap, true).await?;

    // Act
    let refused = note.comment(json!({ "body": "Too late" })).await?;
    let item = note.get().await?;

    // Assert
    expect_that!(refused.status, eq(StatusCode::CONFLICT));
    expect_that!(refused.body["code"], eq(&json!("heap_archived")));
    expect_that!(allowed_actions(&item), not(contains(eq(&"comment"))));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_blank_or_too_long_body_is_refused_on_the_body_field() -> Result<()> {
    // Arrange
    let note = own_note().await?;

    // Act
    let blank = note.comment(json!({ "body": " \n\t " })).await?;
    let too_long = note.comment(json!({ "body": "x".repeat(20_001) })).await?;
    let longest = note.comment(json!({ "body": "é".repeat(20_000) })).await?;

    // Assert
    expect_that!(blank.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(blank.body["field"], eq(&json!("body")));
    expect_that!(too_long.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(too_long.body["field"], eq(&json!("body")));
    expect_that!(longest.status, eq(StatusCode::CREATED));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_unknown_field_or_a_missing_body_is_an_invalid_body() -> Result<()> {
    // Arrange
    let note = own_note().await?;

    // Act
    let unknown = note.comment(json!({ "body": "Hi", "text": "extra" })).await?;
    let missing = note.comment(json!({})).await?;

    // Assert
    expect_that!(unknown.status, eq(StatusCode::BAD_REQUEST));
    expect_that!(unknown.body["code"], eq(&json!("invalid_body")));
    expect_that!(missing.status, eq(StatusCode::BAD_REQUEST));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_item_has_at_most_two_hundred_comments() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    for n in 1..=200 {
        let added = note.comment(json!({ "body": format!("Comment {n}") })).await?;
        anyhow::ensure!(added.status == StatusCode::CREATED, "comment {n}: {}", added.body);
    }

    // Act
    let one_more = note.comment(json!({ "body": "One more" })).await?;
    let item = note.get().await?;

    // Assert
    expect_that!(one_more.status, eq(StatusCode::CONFLICT));
    expect_that!(one_more.body["code"], eq(&json!("too_many_comments")));
    expect_that!(item["comments"].as_array().map(Vec::len), some(eq(200)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn list_rows_carry_no_comments() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    note.comment(json!({ "body": "Hello" })).await?;

    // Act
    let listed = note
        .app
        .get(
            &note.session,
            &format!("{}/items", note.app.heap_url(&note.heap).await?),
        )
        .await?;

    // Assert
    expect_that!(listed.status, eq(StatusCode::OK));
    let rows = listed.body["ranked"].as_array().context("no rows")?;
    expect_that!(rows.is_empty(), eq(false));
    for row in rows {
        expect_that!(row["item"]["comments"], eq(&Value::Null));
    }
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_items_history_says_who_commented_and_what() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    note.app.clock.advance(domain::Duration::from_millis(1));
    note.comment(json!({ "body": "Use the internal CA." })).await?;

    // Act
    let history = note.history().await?;
    let entries = note.entries().await?;

    // Assert
    let entry = &history["entries"][0];
    expect_that!(entry["action"], eq(&json!("comment_added")));
    expect_that!(entry["phrase"], eq(&json!("commented on")));
    expect_that!(
        entry["changes"],
        eq(&json!([
            { "field": "comment", "label": "Comment", "before": null, "after": "c1", "text_diff": null },
            { "field": "comment_text", "label": "Comment text", "before": null, "after": "Use the internal CA.", "text_diff": null },
        ]))
    );
    expect_that!(
        actions(&entries),
        elements_are![eq(&"item_created"), eq(&"comment_added")]
    );
    expect_that!(
        entries[1].1,
        eq(&json!({ "comment": 1, "comment_text": "Use the internal CA." }))
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_comment_written_in_a_run_names_the_run_and_a_persons_names_none() -> Result<()> {
    // Arrange: the note is sent to an agent, and a run claims it.
    let note = own_note().await?;
    note.app.accept_heap(&note.session, &note.heap).await?;
    let path = note.app.item_path(&note.heap, &note.key).await?;
    let sent = note
        .app
        .post(&note.session, &format!("{path}/turn"), json!({ "reach": "one" }))
        .await?;
    assert_that!(sent.status, eq(StatusCode::CREATED));
    let heap_ref = note
        .app
        .heap_url(&note.heap)
        .await?
        .strip_prefix("/api/v1/teams/")
        .context("heap url")?
        .replace("/heaps/", "/");
    note.app.accept_heap(&note.session, &note.heap).await?;
    let claimed = note
        .app
        .post(&note.session, "/api/v1/work/runs", json!({ "heaps": [heap_ref] }))
        .await?;
    assert_that!(claimed.status, eq(StatusCode::CREATED));
    let run = claimed.body["run"]["id"].clone();
    let run_header = run.as_str().context("no run")?;

    // Act: the agent comments in its run, as the CLI does, and then the person does.
    let by_agent = note
        .app
        .send_with(
            Method::POST,
            &format!("{path}/comments"),
            Some(&note.session),
            Some(json!({ "body": "Wrote the context." })),
            &[CSRF, ("upheap-run", run_header)],
        )
        .await?;
    let by_person = note.comment(json!({ "body": "Thanks." })).await?;

    // Assert
    assert_that!(by_agent.status, eq(StatusCode::CREATED));
    assert_that!(by_person.status, eq(StatusCode::CREATED));
    let read = note.get().await?;
    expect_that!(read["comments"][0]["run_id"], eq(&run));
    expect_that!(read["comments"][1]["run_id"], eq(&Value::Null));
    Ok(())
}
