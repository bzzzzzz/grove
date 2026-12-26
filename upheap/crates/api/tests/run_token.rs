//! A run's own token: what a request with it is, whatever headers it has, and when it stops working.

mod common;

use anyhow::Result;
use axum::http::{Method, StatusCode};
use common::{Held, TestResponse, code, held, id_of};
use domain::Duration;
use googletest::prelude::*;
use serde_json::{Value, json};

impl Held {
    /// `method` `path` with the run token as the only credential, and `headers`.
    async fn with_token(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        headers: &[(&str, &str)],
    ) -> Result<TestResponse> {
        let authorization = format!("Bearer {}", self.token);
        let mut all = vec![("authorization", authorization.as_str())];
        all.extend_from_slice(headers);
        self.app.send_with(method, path, None, body, &all).await
    }

    async fn comment(&self, headers: &[(&str, &str)]) -> Result<TestResponse> {
        let path = format!("{}/comments", self.item_path(&self.held).await?);
        self.with_token(Method::POST, &path, Some(json!({ "body": "Done a part" })), headers)
            .await
    }

    /// Ends the run, as the loop does, with the owner's credential.
    async fn finish(&self) -> Result<()> {
        let path = format!("/api/v1/work/runs/{}/finish", self.run);
        self.app
            .post(&self.session, &path, json!({ "failure": "Gave up" }))
            .await?
            .ensure(StatusCode::OK, "finish")?;
        Ok(())
    }

    async fn start_review(&self) -> Result<()> {
        let path = format!("/api/v1/work/runs/{}/review", self.run);
        self.app
            .post_empty(&self.session, &path)
            .await?
            .ensure(StatusCode::OK, "start")?;
        Ok(())
    }
}

#[gtest]
#[tokio::test]
async fn a_claim_gives_the_run_a_token_and_an_empty_queue_gives_none() -> Result<()> {
    // Arrange
    let s = held().await?;

    // Act
    let again = s.claim().await?;

    // Assert
    expect_that!(s.token.starts_with("uph_"), eq(true));
    expect_that!(again.status, eq(StatusCode::OK));
    expect_that!(again.body["run_token"], eq(&Value::Null));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_write_a_run_may_do_works_with_the_token_alone_and_is_the_runs() -> Result<()> {
    // Arrange
    let s = held().await?;

    // Act
    let added = s.comment(&[]).await?;

    // Assert
    expect_that!(added.status, eq(StatusCode::CREATED));
    let runs = s.app.audit_runs(&s.item_id).await?;
    expect_that!(runs.last().and_then(|(_, run)| run.as_deref()), some(eq(&s.run)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn what_only_the_person_does_is_refused_with_the_token_and_no_header() -> Result<()> {
    // Arrange
    let s = held().await?;
    let turn = format!("{}/turn", s.item_path(&s.held).await?);

    // Act
    let sent = s
        .with_token(Method::POST, &turn, Some(json!({ "reach": "one" })), &[])
        .await?;
    let claimed = s
        .with_token(Method::POST, "/api/v1/work/runs", Some(json!({ "heaps": [] })), &[])
        .await?;

    // Assert
    expect_that!(sent.status, eq(StatusCode::FORBIDDEN));
    expect_that!(code(&sent), some(eq("run_forbidden")));
    expect_that!(claimed.status, eq(StatusCode::FORBIDDEN));
    expect_that!(code(&claimed), some(eq("run_forbidden")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_token_with_another_runs_header_is_refused() -> Result<()> {
    // Arrange
    let s = held().await?;
    let other = "019b0000-0000-7000-8000-000000000000";

    // Act
    let as_other_run = s.comment(&[("upheap-run", other)]).await?;
    let as_other_review = s.comment(&[("upheap-review", other)]).await?;
    let as_own_run = s.comment(&[("upheap-run", &s.run)]).await?;

    // Assert
    expect_that!(as_other_run.status, eq(StatusCode::FORBIDDEN));
    expect_that!(code(&as_other_run), some(eq("run_forbidden")));
    expect_that!(as_other_review.status, eq(StatusCode::FORBIDDEN));
    expect_that!(as_own_run.status, eq(StatusCode::CREATED));
    Ok(())
}

/// Checks that the run's token no longer adds a comment.
async fn expect_token_refused(s: &Held) -> Result<()> {
    let added = s.comment(&[]).await?;
    expect_that!(added.status, eq(StatusCode::UNAUTHORIZED));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_token_is_refused_once_the_run_has_ended() -> Result<()> {
    // Arrange
    let s = held().await?;
    s.finish().await?;

    // Act and assert
    expect_token_refused(&s).await
}

#[gtest]
#[tokio::test]
async fn the_token_of_a_lapsed_run_is_refused() -> Result<()> {
    // Arrange
    let s = held().await?;
    s.app.clock.advance(Duration::from_minutes(31));

    // Act and assert
    expect_token_refused(&s).await
}

#[gtest]
#[tokio::test]
async fn the_token_adds_an_item_in_the_runs_review_until_it_ends() -> Result<()> {
    // Arrange
    let s = held().await?;
    s.finish().await?;
    s.start_review().await?;
    let items = format!("{}/items", s.app.heap_url(&s.heap).await?);
    let item = json!({ "title": "Rotate the certs", "need": "expected", "description": "Found while working" });

    // Act
    let added = s
        .with_token(Method::POST, &items, Some(item.clone()), &[("upheap-review", &s.run)])
        .await?;
    let without_header = s.with_token(Method::POST, &items, Some(item.clone()), &[]).await?;
    let finish_path = format!("/api/v1/work/runs/{}/review/finish", s.run);
    let finished = s.app.post(&s.session, &finish_path, json!({})).await?;
    let after = s
        .with_token(Method::POST, &items, Some(item), &[("upheap-review", &s.run)])
        .await?;

    // Assert
    expect_that!(added.status, eq(StatusCode::CREATED));
    expect_that!(added.body["added_in_run"], eq(&json!(true)));
    let id = id_of(&added.body);
    let runs = s.app.audit_runs(id).await?;
    expect_that!(runs, eq(&vec![("item_created".to_owned(), Some(s.run.clone()))]));
    expect_that!(without_header.status, not(eq(StatusCode::CREATED)));
    expect_that!(finished.status, eq(StatusCode::OK));
    expect_that!(after.status, eq(StatusCode::UNAUTHORIZED));
    Ok(())
}
