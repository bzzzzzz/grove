//! Document reviews: a review of the latest version of one of an item's documents, asked by an agent doing the task
//! and answered with Approve or Request changes.

mod common;

use anyhow::Result;
use axum::http::StatusCode;
use common::{TestResponse, World, question, refusal, world};
use googletest::prelude::*;
use serde_json::{Value, json};

impl World {
    /// Publishes a document with `versions` versions on the item. The document is number 1 on a fresh item.
    async fn publish(&self, key: &str, versions: usize) -> Result<()> {
        let base = format!("{}/documents", self.item_path(key).await?);
        for n in 1..=versions {
            let path = if n == 1 {
                base.clone()
            } else {
                format!("{base}/1/versions")
            };
            self.app
                .post(
                    &self.session,
                    &path,
                    json!({ "title": "The plan", "source": format!("# Plan\n\nVersion {n}.\n") }),
                )
                .await?
                .ensure(StatusCode::CREATED, "publish")?;
        }
        Ok(())
    }

    async fn doc_review(&self, run: &str, key: &str, document: u32) -> Result<TestResponse> {
        self.ask_in_run(
            run,
            key,
            json!({ "kind": "document_review", "text": "The plan", "document": document }),
        )
        .await
    }
}

/// A task in a done run, with a document of `versions` versions. Returns the world, the task's key and the run.
async fn task_with_a_document(versions: usize) -> Result<(World, String, String)> {
    let w = world().await?;
    let (key, run) = w.task_in_a_done_run(1).await?;
    w.publish(&key, versions).await?;
    Ok((w, key, run))
}

#[gtest]
#[tokio::test]
async fn a_document_review_is_of_the_latest_version_with_the_documents_name_as_its_piece() -> Result<()> {
    // Arrange
    let (w, key, run) = task_with_a_document(2).await?;

    // Act
    let asked = w.doc_review(&run, &key, 1).await?;

    // Assert
    expect_that!(asked.status, eq(StatusCode::CREATED));
    let review = question(&asked.body, 1);
    expect_that!(review["kind"], eq(&json!("document_review")));
    expect_that!(review["choices"], eq(&json!(["Approve", "Request changes"])));
    expect_that!(
        review["review"],
        eq(
            &json!({ "link": format!("https://upheap.example/h/ada/personal/{key}/d1"), "piece": format!("{key}.d1"), "round": 1 })
        )
    );
    expect_that!(review["document"], eq(&json!({ "number": 1, "version": 2 })));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_document_review_is_refused_by_hand_for_an_unknown_document_and_with_a_piece_or_link() -> Result<()> {
    // Arrange
    let (w, key, run) = task_with_a_document(1).await?;
    let by_hand = w
        .app
        .ask(
            &w.session,
            &w.heap,
            &key,
            json!({ "kind": "document_review", "text": "x", "document": 1 }),
        )
        .await?;

    // Act
    let unknown = w.doc_review(&run, &key, 7).await?;

    // Assert
    expect_that!(refusal(&by_hand), eq((StatusCode::CONFLICT, "question_needs_do_turn")));
    expect_that!(unknown.status, eq(StatusCode::NOT_FOUND));
    for fields in [
        json!({}),
        json!({ "document": 1, "piece": "p" }),
        json!({ "document": 1, "link": "https://example.com/d1" }),
        json!({ "document": 1, "choices": ["a", "b"] }),
    ] {
        let mut body = json!({ "kind": "document_review", "text": "x" });
        for (name, value) in fields.as_object().into_iter().flatten() {
            body[name] = value.clone();
        }
        let refused = w.ask_in_run(&run, &key, body).await?;
        expect_that!(refused.status, eq(StatusCode::UNPROCESSABLE_ENTITY), "{fields}");
    }
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_second_document_review_waits_for_the_first_and_is_the_next_round_once_answered() -> Result<()> {
    // Arrange
    let (w, key, run) = task_with_a_document(1).await?;
    w.doc_review(&run, &key, 1).await?;

    // Act
    let while_open = w.doc_review(&run, &key, 1).await?;
    let changes = w.reply(&key, 1, 1, Some("The scope is too wide")).await?;
    let again = w.doc_review(&run, &key, 1).await?;

    // Assert
    expect_that!(refusal(&while_open), eq((StatusCode::CONFLICT, "review_open")));
    expect_that!(changes.status, eq(StatusCode::OK));
    expect_that!(question(&changes.body, 1)["reply"]["picked"], eq(&json!([1])));
    expect_that!(
        question(&changes.body, 1)["reply"]["comment"],
        eq(&json!("The scope is too wide"))
    );
    expect_that!(again.status, eq(StatusCode::CREATED));
    expect_that!(question(&again.body, 2)["review"]["round"], eq(&json!(2)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn any_question_may_point_at_a_document() -> Result<()> {
    // Arrange
    let w = world().await?;
    let key = w.defined_task("Paint the fence", 1).await?;
    w.publish(&key, 1).await?;
    let path = format!("{}/questions", w.item_path(&key).await?);

    // Act
    let asked = w
        .app
        .post(
            &w.session,
            &path,
            json!({ "kind": "question", "text": "Which colour?", "document": 1 }),
        )
        .await?;
    let unknown = w
        .app
        .post(
            &w.session,
            &path,
            json!({ "kind": "question", "text": "Which colour?", "document": 4 }),
        )
        .await?;

    // Assert
    expect_that!(asked.status, eq(StatusCode::CREATED));
    expect_that!(
        question(&asked.body, 1)["document"],
        eq(&json!({ "number": 1, "version": null }))
    );
    expect_that!(question(&asked.body, 1)["review"], eq(&Value::Null));
    expect_that!(unknown.status, eq(StatusCode::NOT_FOUND));
    Ok(())
}
