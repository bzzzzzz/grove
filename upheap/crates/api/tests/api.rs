//! End-to-end API behaviour over the real router and an in-memory database.

mod common;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode, header};
use common::TestApp;
use domain::Duration;
use googletest::prelude::*;
use serde_json::json;
use service::ServiceError;
use service::auth::{NewAccount, SessionToken};

#[gtest]
#[tokio::test]
async fn health_probes_answer_without_a_session() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;

    // Act
    let live = app.send(Method::GET, "/healthz", None, None).await?;
    let ready = app.send(Method::GET, "/readyz", None, None).await?;

    // Assert
    expect_that!(live.status, eq(StatusCode::OK));
    expect_that!(ready.status, eq(StatusCode::OK));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_request_id_is_kept_only_when_well_formed() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let longest = "a".repeat(64);
    let too_long = "a".repeat(65);
    let huge = "a".repeat(10_000);

    for id in ["abc-123_x.y", longest.as_str()] {
        // Act
        let kept = app
            .send_with(Method::GET, "/healthz", None, None, &[("x-request-id", id)])
            .await?;

        // Assert
        expect_that!(
            kept.headers.get("x-request-id").map(|v| v.as_bytes()),
            some(eq(id.as_bytes()))
        );
    }
    for id in [too_long.as_str(), huge.as_str(), "has space", "a<b", ""] {
        // Act
        let replaced = app
            .send_with(Method::GET, "/healthz", None, None, &[("x-request-id", id)])
            .await?;

        // Assert
        let fresh = replaced.headers.get("x-request-id").and_then(|v| v.to_str().ok());
        expect_that!(
            fresh.map(|id| uuid::Uuid::parse_str(id).is_ok()),
            some(eq(true)),
            "{id:?}"
        );
    }
    Ok(())
}

#[gtest]
#[tokio::test]
async fn api_responses_are_not_cached_or_sniffed() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (session, _) = app.register("ada@example.test").await?;

    // Act
    let me = app.send(Method::GET, "/api/v1/me", Some(&session), None).await?;

    // Assert
    let header = |name: &str| me.headers.get(name).and_then(|v| v.to_str().ok());
    expect_that!(header("cache-control"), some(eq("no-store")));
    expect_that!(header("x-content-type-options"), some(eq("nosniff")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_new_account_has_a_personal_heap() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;

    // Act
    let (session, _) = app.register("ada@example.test").await?;
    let me = app.send(Method::GET, "/api/v1/me", Some(&session), None).await?;

    // Assert
    expect_that!(me.status, eq(StatusCode::OK));
    expect_that!(me.body["teams"][0]["heaps"].as_array().map(Vec::len), some(eq(1)));
    expect_that!(me.body["allowed_actions"], eq(&json!(["sign_out", "create_team"])));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn duplicate_email_is_rejected() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    app.register("ada@example.test").await?;

    // Act
    let again = app
        .services
        .create_account(NewAccount {
            email: "ADA@example.test",
            username: "ada2",
            display_name: "Ada",
        })
        .await;

    // Assert
    expect_that!(again, err(matches_pattern!(ServiceError::EmailTaken)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn items_are_ranked_with_contributors() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (session, heap) = app.register("ada@example.test").await?;
    let items = format!("{}/items", app.heap_url(&heap).await?);
    app.send(
        Method::POST,
        &items,
        Some(&session),
        Some(json!({ "need": "expected", "title": "Large", "effort": "xl", "impact": "l" })),
    )
    .await?;
    app.send(
        Method::POST,
        &items,
        Some(&session),
        Some(json!({ "need": "expected", "title": "Small", "effort": "s", "impact": "l" })),
    )
    .await?;

    // Act
    let list = app.send(Method::GET, &items, Some(&session), None).await?;

    // Assert
    expect_that!(list.status, eq(StatusCode::OK));
    expect_that!(list.body["ranked"][0]["item"]["title"], eq(&json!("Small")));
    expect_that!(list.body["ranked"][1]["item"]["title"], eq(&json!("Large")));
    expect_that!(
        list.body["ranked"][0]["contributors"][0]["label"],
        eq(&json!("L impact, S effort"))
    );
    expect_that!(list.body["as_of"].as_i64(), some(eq(common::START)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_new_item_with_a_field_the_server_does_not_have_is_refused_and_not_created() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (session, heap) = app.register("ada@example.test").await?;
    let note = app.new_item(&session, &heap, json!({ "title": "Certs" })).await?;
    let items = format!("{}/items", app.heap_url(&heap).await?);
    let task = json!({ "title": "Rotate the certs", "need": "critical", "kind": "task" });
    let with = |field: &str, value: serde_json::Value| {
        let mut body = task.clone();
        body[field] = value;
        body
    };

    // Act
    let top = app
        .send(
            Method::POST,
            &items,
            Some(&session),
            Some(with("step", json!(["Renew"]))),
        )
        .await?;
    let due = app
        .send(
            Method::POST,
            &items,
            Some(&session),
            Some(with(
                "due",
                json!({ "date": "2027-03-12", "firm": true, "time": "09:00" }),
            )),
        )
        .await?;
    let origin = app
        .send(
            Method::POST,
            &items,
            Some(&session),
            Some(with(
                "origin",
                json!({ "item_id": note["id"], "age": "keep", "why": "split" }),
            )),
        )
        .await?;
    let list = app.send(Method::GET, &items, Some(&session), None).await?;

    // Assert
    for refused in [&top, &due, &origin] {
        expect_that!(refused.status, eq(StatusCode::BAD_REQUEST));
        expect_that!(refused.body["code"], eq(&json!("invalid_body")));
    }
    expect_that!(list.body["ranked"].as_array().map(Vec::len), some(eq(1)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn items_say_who_added_them_and_how_long_ago() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (session, heap) = app.register_as("ada@example.test", "Ada").await?;
    let created = app
        .new_item(&session, &heap, json!({ "title": "Write the docs" }))
        .await?;
    let me = app.send(Method::GET, "/api/v1/me", Some(&session), None).await?;
    app.clock.advance(Duration::from_days(4));

    // Act
    let item = app
        .send(
            Method::GET,
            &app.item_url(created["id"].as_str().unwrap_or_default()).await?,
            Some(&session),
            None,
        )
        .await?;
    let list = app
        .send(
            Method::GET,
            &format!("{}/items", app.heap_url(&heap).await?),
            Some(&session),
            None,
        )
        .await?;

    // Assert
    expect_that!(created["created_label"], eq(&json!("today")));
    expect_that!(created["created_by"]["display_name"], eq(&json!("Ada")));
    expect_that!(created["created_by"]["id"], eq(&me.body["user"]["id"]));
    expect_that!(item.body["created_label"], eq(&json!("4 days ago")));
    expect_that!(item.body["created_by"]["display_name"], eq(&json!("Ada")));
    let listed = &list.body["ranked"][0]["item"];
    expect_that!(listed["created_label"], eq(&json!("4 days ago")));
    expect_that!(listed["created_by"]["display_name"], eq(&json!("Ada")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn edits_need_the_current_version() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (session, heap) = app.register("ada@example.test").await?;
    let created = app
        .send(
            Method::POST,
            &format!("{}/items", app.heap_url(&heap).await?),
            Some(&session),
            Some(json!({ "need": "expected", "title": "Task" })),
        )
        .await?;
    let item = app.item_url(created.body["id"].as_str().unwrap_or_default()).await?;
    let rename = json!({ "title": "Renamed" });
    let csrf = ("x-csrf-protection", "1");

    // Act
    let missing = app
        .send(Method::PATCH, &item, Some(&session), Some(rename.clone()))
        .await?;
    let first = app
        .send_with(
            Method::PATCH,
            &item,
            Some(&session),
            Some(rename.clone()),
            &[csrf, ("if-match", "\"1\"")],
        )
        .await?;
    let stale = app
        .send_with(
            Method::PATCH,
            &item,
            Some(&session),
            Some(json!({ "title": "Other" })),
            &[csrf, ("if-match", "\"1\"")],
        )
        .await?;

    // Assert
    expect_that!(missing.status, eq(StatusCode::PRECONDITION_REQUIRED));
    expect_that!(first.status, eq(StatusCode::OK));
    expect_that!(first.body["version"], eq(&json!(2)));
    expect_that!(stale.status, eq(StatusCode::CONFLICT));
    expect_that!(stale.body["code"], eq(&json!("version_conflict")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn closed_items_reopen_only_within_a_week() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (session, heap) = app.register("ada@example.test").await?;
    let csrf = ("x-csrf-protection", "1");
    let mut ids = Vec::new();
    for title in ["Early", "Late"] {
        let created = app
            .send(
                Method::POST,
                &format!("{}/items", app.heap_url(&heap).await?),
                Some(&session),
                Some(json!({ "need": "expected", "title": title })),
            )
            .await?;
        let id = created.body["id"].as_str().unwrap_or_default().to_owned();
        app.send_with(
            Method::PATCH,
            &app.item_url(&id).await?,
            Some(&session),
            Some(json!({ "state": "done" })),
            &[csrf, ("if-match", "1")],
        )
        .await?;
        ids.push(id);
    }

    // Act
    app.clock.advance(Duration::from_days(6));
    let inside = app
        .send_with(
            Method::POST,
            &format!("{}/reopen", app.item_url(&ids[0]).await?),
            Some(&session),
            None,
            &[csrf, ("if-match", "2")],
        )
        .await?;
    app.clock.advance(Duration::from_days(2));
    let outside = app
        .send_with(
            Method::POST,
            &format!("{}/reopen", app.item_url(&ids[1]).await?),
            Some(&session),
            None,
            &[csrf, ("if-match", "2")],
        )
        .await?;
    let closed = app
        .send(
            Method::GET,
            &format!("{}/items/closed", app.heap_url(&heap).await?),
            Some(&session),
            None,
        )
        .await?;

    // Assert
    expect_that!(inside.status, eq(StatusCode::OK));
    expect_that!(inside.body["state"], eq(&json!("open")));
    expect_that!(outside.status, eq(StatusCode::CONFLICT));
    expect_that!(outside.body["code"], eq(&json!("reopen_window_expired")));
    expect_that!(closed.body["items"][0]["allowed_actions"], eq(&json!(["comment"])));
    Ok(())
}

/// Closes the item `created`, as returned by the API, as the user of `session`, and returns the closed item.
async fn close_item(
    app: &TestApp,
    session: &str,
    created: &serde_json::Value,
    state: &str,
) -> Result<serde_json::Value> {
    let url = app.item_url(created["id"].as_str().unwrap_or_default()).await?;
    let closed = app
        .patch(session, &url, &created["version"], json!({ "state": state }))
        .await?;
    anyhow::ensure!(closed.status == StatusCode::OK, "close failed: {}", closed.body);
    Ok(closed.body)
}

#[gtest]
#[tokio::test]
async fn closed_items_say_who_closed_them_and_are_grouped_by_day() -> Result<()> {
    // Arrange: Ada closes "Old"; three days later Sam, another member, closes "Mid"; four days after that Ada
    // closes "New".
    let app = TestApp::start().await?;
    let (ada, _) = app.register_as("ada@example.test", "Ada").await?;
    let (sam, _) = app.register_as("sam@example.test", "Sam").await?;
    let sam_me = app.send(Method::GET, "/api/v1/me", Some(&sam), None).await?;
    let (team, heap) = app.shared_heap(&ada).await?;
    app.add_member(&team, sam_me.body["user"]["id"].as_str().unwrap_or_default())
        .await?;
    let mut created = Vec::new();
    for title in ["Old", "Mid", "New"] {
        created.push(app.new_item(&ada, &heap, json!({ "title": title })).await?);
    }
    close_item(&app, &ada, &created[0], "done").await?;
    app.clock.advance(Duration::from_days(3));
    close_item(&app, &sam, &created[1], "wont_do").await?;
    app.clock.advance(Duration::from_days(4));
    let new = close_item(&app, &ada, &created[2], "done").await?;

    // Act
    let closed = app
        .send(
            Method::GET,
            &format!("{}/items/closed", app.heap_url(&heap).await?),
            Some(&ada),
            None,
        )
        .await?;
    let mid = app
        .send(
            Method::GET,
            &app.item_url(created[1]["id"].as_str().unwrap_or_default()).await?,
            Some(&ada),
            None,
        )
        .await?;

    // Assert
    expect_that!(new["closed_by"]["display_name"], eq(&json!("Ada")));
    expect_that!(new["closed_group"], eq(&json!("today")));
    let items = &closed.body["items"];
    let summary = |i: usize| {
        (
            items[i]["title"].clone(),
            items[i]["closed_group"].clone(),
            items[i]["closed_by"]["display_name"].clone(),
        )
    };
    expect_that!(summary(0), eq(&(json!("New"), json!("today"), json!("Ada"))));
    expect_that!(summary(1), eq(&(json!("Mid"), json!("this_week"), json!("Sam"))));
    expect_that!(summary(2), eq(&(json!("Old"), json!("earlier"), json!("Ada"))));
    expect_that!(items[1]["closed_by"]["id"], eq(&sam_me.body["user"]["id"]));
    expect_that!(mid.body["closed_by"]["display_name"], eq(&json!("Sam")));
    expect_that!(mid.body["closed_group"], eq(&json!("this_week")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn reopening_clears_who_closed_an_item() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (session, heap) = app.register_as("ada@example.test", "Ada").await?;
    let created = app.new_item(&session, &heap, json!({ "title": "Ship it" })).await?;
    let closed = close_item(&app, &session, &created, "done").await?;
    let url = app.item_url(created["id"].as_str().unwrap_or_default()).await?;

    // Act
    let reopened = app
        .send_with(
            Method::POST,
            &format!("{url}/reopen"),
            Some(&session),
            None,
            &[common::CSRF, ("if-match", &closed["version"].to_string())],
        )
        .await?;
    let item = app.send(Method::GET, &url, Some(&session), None).await?;
    let list = app
        .send(
            Method::GET,
            &format!("{}/items", app.heap_url(&heap).await?),
            Some(&session),
            None,
        )
        .await?;

    // Assert
    expect_that!(reopened.status, eq(StatusCode::OK));
    for body in [&reopened.body, &item.body, &list.body["ranked"][0]["item"]] {
        expect_that!(body["closed_by"], eq(&json!(null)));
        expect_that!(body["closed_group"], eq(&json!(null)));
        expect_that!(body["closed_at"], eq(&json!(null)));
    }
    Ok(())
}

#[gtest]
#[tokio::test]
async fn outsiders_get_not_found() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (_, heap) = app.register("ada@example.test").await?;
    let (outsider, _) = app.register("eve@example.test").await?;

    // Act
    let list = app
        .send(
            Method::GET,
            &format!("{}/items", app.heap_url(&heap).await?),
            Some(&outsider),
            None,
        )
        .await?;
    let create = app
        .send(
            Method::POST,
            &format!("{}/items", app.heap_url(&heap).await?),
            Some(&outsider),
            Some(json!({ "need": "expected", "title": "x" })),
        )
        .await?;

    // Assert
    expect_that!(list.status, eq(StatusCode::NOT_FOUND));
    expect_that!(create.status, eq(StatusCode::NOT_FOUND));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn writes_without_the_csrf_header_are_refused() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (session, _) = app.register("ada@example.test").await?;

    // Act
    let response = app
        .send_with(
            Method::POST,
            "/api/v1/teams",
            Some(&session),
            Some(json!({ "name": "Ops" })),
            &[],
        )
        .await?;

    // Assert
    expect_that!(response.status, eq(StatusCode::FORBIDDEN));
    expect_that!(response.body["code"], eq(&json!("csrf_header_missing")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn sessions_expire_and_sign_out_ends_them() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (session, _) = app.register("ada@example.test").await?;
    let second = second_session(&app, &session).await?;

    // Act
    app.send(Method::POST, "/api/v1/auth/logout", Some(&session), None)
        .await?;
    let after_logout = app.send(Method::GET, "/api/v1/me", Some(&session), None).await?;
    app.clock.advance(Duration::from_days(31));
    let after_expiry = app.send(Method::GET, "/api/v1/me", Some(&second), None).await?;

    // Assert
    expect_that!(after_logout.status, eq(StatusCode::UNAUTHORIZED));
    expect_that!(after_expiry.status, eq(StatusCode::UNAUTHORIZED));
    Ok(())
}

/// A second session of the user `session` is signed in as, which only a one-time code gives in the real server.
async fn second_session(app: &TestApp, session: &str) -> Result<String> {
    let me = app.send(Method::GET, "/api/v1/me", Some(session), None).await?;
    let id = me.body["user"]["id"].as_str().context("no user id")?.parse()?;
    new_session(app, domain::UserId::from_uuid(id)).await
}

async fn new_session(app: &TestApp, user_id: domain::UserId) -> Result<String> {
    Ok(app.services.start_session(user_id).await?.token.expose().to_owned())
}

/// The `Set-Cookie` value that stores the session `token`, for cookies that are `Secure` or not.
fn session_cookie(token: &str, secure: bool) -> Result<String> {
    let settings = api::CookieSettings {
        secure,
        max_age: std::time::Duration::from_secs(3600),
    };
    let cookie = api::session_cookie(&SessionToken::from_client(token.to_owned()), &settings);
    Ok(cookie.context("no cookie")?.to_str()?.to_owned())
}

/// The username of whoever a request with the `Cookie` header `cookie` is signed in as.
async fn me(app: &TestApp, cookie: String) -> Result<serde_json::Value> {
    let response = app
        .send_with(Method::GET, "/api/v1/me", None, None, &[("cookie", &cookie)])
        .await?;
    Ok(response.body["user"]["username"].clone())
}

#[gtest]
#[tokio::test]
async fn secure_session_cookies_are_host_prefixed_and_unprefixed_ones_are_ignored() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (ada, _) = app.register("ada@example.test").await?;
    let (planted, _) = app.register("eve@example.test").await?;

    // Act
    let planted_first = me(&app, format!("heap_session={planted}; __Host-heap_session={ada}")).await?;
    let planted_last = me(&app, format!("__Host-heap_session={ada}; heap_session={planted}")).await?;
    let unprefixed_only = me(&app, format!("heap_session={ada}")).await?;
    let signed_out = app
        .send_with(
            Method::POST,
            "/api/v1/auth/logout",
            None,
            None,
            &[common::CSRF, ("cookie", &format!("__Host-heap_session={ada}"))],
        )
        .await?;

    // Assert
    expect_that!(
        session_cookie(&ada, true)?,
        eq(&format!(
            "__Host-heap_session={ada}; Path=/; HttpOnly; SameSite=Lax; Max-Age=3600; Secure"
        ))
    );
    expect_that!(planted_first, eq(&json!("ada")));
    expect_that!(planted_last, eq(&json!("ada")));
    expect_that!(unprefixed_only, eq(&serde_json::Value::Null));
    let cleared: Vec<_> = signed_out
        .headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .collect();
    expect_that!(
        cleared,
        elements_are![eq(
            &"__Host-heap_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0; Secure"
        )]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn plain_http_session_cookies_are_unprefixed() -> Result<()> {
    // Arrange
    let secure = TestApp::start().await?;
    let (ada, _) = secure.register("ada@example.test").await?;
    let app = secure.with_plain_http();

    // Act
    let unprefixed = me(&app, format!("heap_session={ada}")).await?;
    let prefixed = me(&app, format!("__Host-heap_session={ada}")).await?;
    let signed_out = app
        .send_with(
            Method::POST,
            "/api/v1/auth/logout",
            None,
            None,
            &[common::CSRF, ("cookie", &format!("heap_session={ada}"))],
        )
        .await?;

    // Assert
    expect_that!(
        session_cookie(&ada, false)?,
        eq(&format!(
            "heap_session={ada}; Path=/; HttpOnly; SameSite=Lax; Max-Age=3600"
        ))
    );
    expect_that!(unprefixed, eq(&json!("ada")));
    expect_that!(prefixed, eq(&serde_json::Value::Null));
    let cleared: Vec<_> = signed_out
        .headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .collect();
    expect_that!(
        cleared,
        elements_are![eq(&"heap_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0")]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn starting_a_session_sweeps_expired_sessions() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (session, _) = app.register("ada@example.test").await?;
    let me = app.send(Method::GET, "/api/v1/me", Some(&session), None).await?;
    let id = domain::UserId::from_uuid(me.body["user"]["id"].as_str().context("no user id")?.parse()?);
    app.clock.advance(Duration::from_days(31));

    // Act
    let second = new_session(&app, id).await;

    // Assert
    expect_that!(second, ok(anything()));
    expect_that!(app.count_rows("sessions").await?, eq(1));
    Ok(())
}
