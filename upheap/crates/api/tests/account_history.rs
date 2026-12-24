//! The account history on `GET /me/history`: the caller's own settings (heap priority, default heap, how items
//! open), worded by the server, newest first, and nobody else's.

mod common;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use common::{TestApp, TestResponse};
use domain::Duration;
use googletest::prelude::*;
use serde_json::{Value, json};

const EMAIL: &str = "ada@example.test";

async fn history(app: &TestApp, session: &str, query: &str) -> Result<TestResponse> {
    app.send(Method::GET, &format!("/api/v1/me/history{query}"), Some(session), None)
        .await
}

async fn put_item_opening(app: &TestApp, session: &str, way: &str) -> Result<TestResponse> {
    app.send(
        Method::PUT,
        "/api/v1/me/item-opening",
        Some(session),
        Some(json!({ "item_opening": way })),
    )
    .await
}

fn entries(response: &TestResponse) -> &[Value] {
    response.body["entries"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn field<'a>(entries: &'a [Value], name: &str) -> Vec<&'a str> {
    entries.iter().filter_map(|entry| entry[name].as_str()).collect()
}

#[gtest]
#[tokio::test]
async fn a_new_user_has_no_history() -> Result<()> {
    // Arrange: signing up and the profile are recorded in the same team, and aren't part of the history.
    let app = TestApp::start().await?;
    let (session, _) = app.register(EMAIL).await?;
    let me = app.send(Method::GET, "/api/v1/me", Some(&session), None).await?;
    app.patch(
        &session,
        "/api/v1/me",
        &me.body["user"]["version"],
        json!({ "display_name": "Ada" }),
    )
    .await?;

    // Act
    let listed = history(&app, &session, "").await?;

    // Assert
    expect_that!(listed.status, eq(StatusCode::OK));
    expect_that!(listed.body, eq(&json!({ "entries": [], "next_cursor": null })));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn another_users_events_are_not_listed() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (ada, _) = app.register(EMAIL).await?;
    let (bob, _) = app.register("bob@example.test").await?;
    put_item_opening(&app, &bob, "full_screen").await?;

    // Act
    let listed = history(&app, &ada, "").await?;

    // Assert
    expect_that!(listed.status, eq(StatusCode::OK));
    expect_that!(entries(&listed), is_empty());
    Ok(())
}

#[gtest]
#[tokio::test]
async fn pages_continue_with_the_cursor_without_repeats() -> Result<()> {
    // Arrange: three events at different times.
    let app = TestApp::start().await?;
    let (session, _) = app.register(EMAIL).await?;
    put_item_opening(&app, &session, "full_screen").await?;
    app.clock.advance(Duration::from_minutes(1));
    put_item_opening(&app, &session, "pane").await?;
    app.clock.advance(Duration::from_minutes(1));
    put_item_opening(&app, &session, "full_screen").await?;

    // Act
    let first = history(&app, &session, "?limit=1").await?;
    let cursor = |page: &TestResponse| page.body["next_cursor"].as_str().map(str::to_owned);
    let second = history(
        &app,
        &session,
        &format!("?limit=1&cursor={}", cursor(&first).unwrap_or_default()),
    )
    .await?;
    let third = history(
        &app,
        &session,
        &format!("?limit=1&cursor={}", cursor(&second).unwrap_or_default()),
    )
    .await?;
    let bad = history(&app, &session, "?cursor=garbage").await?;

    // Assert
    for page in [&first, &second, &third] {
        expect_that!(field(entries(page), "kind"), elements_are![eq(&"item_opening_changed")]);
    }
    expect_that!(cursor(&first), some(anything()));
    let ids = [&first, &second, &third].map(|page| field(entries(page), "id").join(""));
    expect_that!(ids[0], not(eq(&ids[1])));
    expect_that!(ids[1], not(eq(&ids[2])));
    expect_that!(third.body["next_cursor"], eq(&Value::Null));
    expect_that!(bad.status, eq(StatusCode::BAD_REQUEST));
    expect_that!(bad.body["code"], eq(&json!("invalid_cursor")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn it_needs_a_sign_in_and_a_personal_token_may_read_it() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (session, _) = app.register(EMAIL).await?;
    put_item_opening(&app, &session, "full_screen").await?;
    let made = app.make_personal_token(&session, "laptop", None).await?;
    let access = made.body["secret"].as_str().context("no secret")?.to_owned();

    // Act
    let signed_out = app.send(Method::GET, "/api/v1/me/history", None, None).await?;
    let with_token = app
        .send_bearer(Method::GET, "/api/v1/me/history", &access, None)
        .await?;

    // Assert
    expect_that!(signed_out.status, eq(StatusCode::UNAUTHORIZED));
    expect_that!(with_token.status, eq(StatusCode::OK));
    expect_that!(entries(&with_token).len(), eq(1));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_time_label_is_in_the_requests_time_zone() -> Result<()> {
    // Arrange: the test clock starts at 12:00 UTC on 1 Jan 2027; the harness sends Europe/Berlin.
    let app = TestApp::start().await?;
    let (session, _) = app.register(EMAIL).await?;
    put_item_opening(&app, &session, "full_screen").await?;

    // Act
    let listed = history(&app, &session, "").await?;

    // Assert
    expect_that!(
        field(entries(&listed), "created_label"),
        elements_are![eq(&"1 Jan 2027, 13:00")]
    );
    Ok(())
}

async fn user_id(app: &TestApp, session: &str) -> Result<String> {
    let me = app.send(Method::GET, "/api/v1/me", Some(session), None).await?;
    Ok(me.body["user"]["id"].as_str().context("no user")?.to_owned())
}

#[gtest]
#[tokio::test]
async fn a_priority_change_is_listed_for_the_person_who_made_it_only() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (ada, _) = app.register(EMAIL).await?;
    let (bob, _) = app.register("bob@example.test").await?;
    let (team, heap) = app.shared_heap(&ada).await?;
    app.add_member(&team, &user_id(&app, &bob).await?).await?;
    app.clock.advance(Duration::from_minutes(1));

    // Act
    app.clock.advance(Duration::from_minutes(1));
    let set = app.set_priority(&ada, &heap, 3).await?;
    let listed = history(&app, &ada, "").await?;
    let teammate = history(&app, &bob, "").await?;

    // Assert
    expect_that!(set.status, eq(StatusCode::OK));
    expect_that!(
        field(entries(&listed), "kind"),
        elements_are![eq(&"heap_priority_changed")]
    );
    expect_that!(
        field(entries(&listed), "description")[0],
        eq("You changed your priority for Shared from 1 to 3.")
    );
    expect_that!(entries(&teammate), is_empty());
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_entry_without_a_name_reads_the_heaps_current_name() -> Result<()> {
    // Arrange: an entry written before the name was recorded.
    let app = TestApp::start().await?;
    let (ada, _) = app.register(EMAIL).await?;
    let (_, heap) = app.shared_heap(&ada).await?;
    app.set_priority(&ada, &heap, 3).await?;
    app.strip_audit_names(&user_id(&app, &ada).await?).await?;
    let heap_path = app.heap_url(&heap).await?;
    let read = app.send(Method::GET, &heap_path, Some(&ada), None).await?;

    // Act
    let before_rename = history(&app, &ada, "").await?;
    app.patch(&ada, &heap_path, &read.body["version"], json!({ "name": "Renamed" }))
        .await?;
    let after_rename = history(&app, &ada, "").await?;

    // Assert
    expect_that!(
        field(entries(&before_rename), "description"),
        elements_are![eq(&"You changed your priority for Shared from 1 to 3.")]
    );
    expect_that!(
        field(entries(&after_rename), "description"),
        elements_are![eq(&"You changed your priority for Renamed from 1 to 3.")]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn default_heap_changes_are_listed_with_the_heaps_names() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (ada, _) = app.register(EMAIL).await?;
    let (team, first) = app.shared_heap(&ada).await?;
    let team_url = app.team_url(&team).await?;
    let made = app
        .send(
            Method::POST,
            &format!("{team_url}/heaps"),
            Some(&ada),
            Some(json!({ "name": "Second" })),
        )
        .await?;
    let second = made.body["id"].as_str().context("no heap id")?.to_owned();

    // Act
    app.set_default(&ada, &first).await?;
    app.clock.advance(Duration::from_minutes(1));
    app.set_default(&ada, &second).await?;
    app.clock.advance(Duration::from_minutes(1));
    app.clear_default(&ada, &second).await?;
    let listed = history(&app, &ada, "").await?;

    // Assert
    expect_that!(field(entries(&listed), "kind"), each(eq(&"default_heap_changed")));
    expect_that!(
        field(entries(&listed), "description"),
        elements_are![
            eq(&"You cleared your default heap."),
            eq(&"You changed your default heap from Shared to Second."),
            eq(&"You made Shared your default heap."),
        ]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_default_heap_entry_without_names_reads_the_heaps_current_name() -> Result<()> {
    // Arrange: an entry written before the names were recorded, then the heap renamed.
    let app = TestApp::start().await?;
    let (ada, _) = app.register(EMAIL).await?;
    let (_, heap) = app.shared_heap(&ada).await?;
    app.set_default(&ada, &heap).await?;
    app.strip_audit_names(&user_id(&app, &ada).await?).await?;
    let heap_path = app.heap_url(&heap).await?;
    let read = app.send(Method::GET, &heap_path, Some(&ada), None).await?;
    app.patch(&ada, &heap_path, &read.body["version"], json!({ "name": "Renamed" }))
        .await?;

    // Act
    let listed = history(&app, &ada, "").await?;

    // Assert
    expect_that!(
        field(entries(&listed), "description"),
        elements_are![eq(&"You made Renamed your default heap.")]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn item_opening_changes_are_listed() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (ada, _) = app.register(EMAIL).await?;
    let put = async |way: &str| {
        app.send(
            Method::PUT,
            "/api/v1/me/item-opening",
            Some(&ada),
            Some(json!({ "item_opening": way })),
        )
        .await
    };

    // Act
    put("full_screen").await?;
    app.clock.advance(Duration::from_minutes(1));
    put("pane").await?;
    let listed = history(&app, &ada, "").await?;

    // Assert
    expect_that!(field(entries(&listed), "kind"), each(eq(&"item_opening_changed")));
    expect_that!(
        field(entries(&listed), "description"),
        elements_are![
            eq(&"You set items to open beside the list."),
            eq(&"You set items to open full screen."),
        ]
    );
    Ok(())
}
