//! Teams: creating and renaming them, adding, promoting and removing members, leaving, looking users up, and the
//! display name.

mod common;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use common::{CSRF, TestApp, TestResponse};
use googletest::prelude::*;
use serde_json::{Value, json};

async fn user_id(app: &TestApp, session: &str) -> Result<String> {
    let me = app.send(Method::GET, "/api/v1/me", Some(session), None).await?;
    Ok(me.body["user"]["id"].as_str().context("user has no id")?.to_owned())
}

async fn create_team(app: &TestApp, session: &str, name: &str) -> Result<Value> {
    let created = app
        .send(
            Method::POST,
            "/api/v1/teams",
            Some(session),
            Some(json!({ "name": name })),
        )
        .await?;
    anyhow::ensure!(
        created.status == StatusCode::CREATED,
        "create team failed: {}",
        created.body
    );
    Ok(created.body)
}

async fn get_team(app: &TestApp, session: &str, team: &str) -> Result<TestResponse> {
    app.send(Method::GET, &app.team_url(&team).await?, Some(session), None)
        .await
}

#[gtest]
#[tokio::test]
async fn a_new_team_has_a_root_heap() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (session, _) = app.register_as("ada@example.test", "Ada").await?;

    // Act
    let team = create_team(&app, &session, "  Platform  ").await?;
    let me = app.send(Method::GET, "/api/v1/me", Some(&session), None).await?;

    // Assert
    expect_that!(team["name"], eq(&json!("Platform")));
    // The team's root heap: named and slugged after it, with no parent, and not renamed or archived on its own.
    expect_that!(team["heaps"].as_array().map(Vec::len), some(eq(1)));
    expect_that!(team["heaps"][0]["name"], eq(&json!("Platform")));
    expect_that!(team["heaps"][0]["slug"], eq(&json!("platform")));
    expect_that!(team["heaps"][0]["parent_id"], eq(&Value::Null));
    expect_that!(
        team["heaps"][0]["allowed_actions"],
        eq(&json!([
            "edit_links",
            "edit_context",
            "edit_weights",
            "set_agents_prepare",
            "set_priority",
            "view_history"
        ]))
    );
    expect_that!(
        team["allowed_actions"],
        eq(&json!(["rename", "change_slug", "create_heap"]))
    );
    let names: Vec<&str> = me.body["teams"]
        .as_array()
        .map(|teams| teams.iter().filter_map(|t| t["name"].as_str()).collect())
        .unwrap_or_default();
    expect_that!(names, elements_are![eq(&"Ada"), eq(&"Platform")]);
    Ok(())
}

/// The team's heaps, as `GET` on the team lists them.
async fn heaps_of(app: &TestApp, session: &str, team: &str) -> Result<Vec<Value>> {
    let team = get_team(app, session, team).await?;
    Ok(team.body["heaps"].as_array().context("no heaps")?.clone())
}

#[gtest]
#[tokio::test]
async fn renaming_a_team_renames_its_root_heap_and_a_taken_slug_gets_a_suffix() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (ada, _) = app.register("ada@example.test").await?;
    let team = create_team(&app, &ada, "Platform").await?;
    let id = team["id"].as_str().context("no id")?.to_owned();
    let path = app.team_url(&id).await?;
    let root = heaps_of(&app, &ada, &id).await?[0]["id"]
        .as_str()
        .context("no root")?
        .to_owned();
    let child = app
        .send(
            Method::POST,
            &format!("{path}/heaps"),
            Some(&ada),
            Some(json!({ "name": "Infra" })),
        )
        .await?;
    anyhow::ensure!(child.status == StatusCode::CREATED, "child: {}", child.body);

    // Act
    let renamed = app
        .patch(&ada, &path, &team["version"], json!({ "name": "Ops" }))
        .await?;
    let reslugged = app
        .patch(&ada, &path, &renamed.body["version"], json!({ "slug": "infra" }))
        .await?;
    let heaps = heaps_of(&app, &ada, &id).await?;
    let entries = app.audit_entries(&root).await?;

    // Assert
    expect_that!(renamed.status, eq(StatusCode::OK));
    expect_that!(reslugged.status, eq(StatusCode::OK));
    let root_now = heaps.iter().find(|heap| heap["id"] == json!(root)).context("root")?;
    expect_that!(root_now["name"], eq(&json!("Ops")));
    // Another heap of the team has `infra`.
    expect_that!(root_now["slug"], eq(&json!("infra-2")));
    expect_that!(
        entries,
        elements_are![
            eq(&(
                "heap_created".to_owned(),
                json!({ "slug": "platform", "name": "Platform" })
            )),
            eq(&(
                "heap_updated".to_owned(),
                json!({ "name": { "before": "Platform", "after": "Ops" } })
            )),
            eq(&(
                "heap_updated".to_owned(),
                json!({ "slug": { "before": "platform", "after": "infra-2" } })
            )),
        ]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn renaming_a_team_needs_its_current_version() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (ada, _) = app.register("ada@example.test").await?;
    let team = create_team(&app, &ada, "Platform").await?;
    let id = team["id"].as_str().context("no id")?.to_owned();
    let path = app.team_url(&id).await?;

    // Act
    let renamed = app
        .patch(&ada, &path, &team["version"], json!({ "name": "Infra" }))
        .await?;
    let stale = app
        .patch(&ada, &path, &team["version"], json!({ "name": "Ops" }))
        .await?;
    let empty = app
        .patch(&ada, &path, &renamed.body["version"], json!({ "name": "  " }))
        .await?;

    // Assert
    expect_that!(renamed.status, eq(StatusCode::OK));
    expect_that!(renamed.body["name"], eq(&json!("Infra")));
    expect_that!(stale.status, eq(StatusCode::CONFLICT));
    expect_that!(stale.body["code"], eq(&json!("version_conflict")));
    expect_that!(empty.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(empty.body["field"], eq(&json!("name")));
    expect_that!(
        app.audit_entries(&id).await?.last(),
        some(eq(&(
            "team_updated".to_owned(),
            json!({ "name": { "before": "Platform", "after": "Infra" } })
        )))
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn changing_the_display_name_shows_in_every_team() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (ada, _) = app.register_as("ada@example.test", "Ada").await?;
    create_team(&app, &ada, "Platform").await?;
    let me = app.send(Method::GET, "/api/v1/me", Some(&ada), None).await?;
    let version = me.body["user"]["version"].clone();
    let ada_id = user_id(&app, &ada).await?;

    // Act
    let changed = app
        .patch(&ada, "/api/v1/me", &version, json!({ "display_name": "Countess" }))
        .await?;
    let stale = app
        .patch(&ada, "/api/v1/me", &version, json!({ "display_name": "Ada L." }))
        .await?;
    let without_version = app
        .send_with(
            Method::PATCH,
            "/api/v1/me",
            Some(&ada),
            Some(json!({ "display_name": "Ada L." })),
            &[CSRF],
        )
        .await?;

    // Assert
    expect_that!(changed.status, eq(StatusCode::OK));
    expect_that!(changed.body["display_name"], eq(&json!("Countess")));
    expect_that!(stale.body["code"], eq(&json!("version_conflict")));
    expect_that!(without_version.status, eq(StatusCode::PRECONDITION_REQUIRED));
    let renames = app
        .audit_entries(&ada_id)
        .await?
        .into_iter()
        .filter(|(action, _)| action == "user_updated")
        .count();
    // Once in her personal team and once in Platform.
    expect_that!(renames, eq(2));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_field_the_team_requests_do_not_have_is_refused() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (admin, _) = app.register_as("ada@example.test", "Ada").await?;
    let team = create_team(&app, &admin, "Platform").await?;
    let id = team["id"].as_str().context("no id")?.to_owned();
    let path = app.team_url(&id).await?;
    let extra = |body: Value| {
        let mut body = body;
        body["colour"] = json!("red");
        Some(body)
    };

    // Act
    let new_team = app
        .send(
            Method::POST,
            "/api/v1/teams",
            Some(&admin),
            extra(json!({ "name": "Infra" })),
        )
        .await?;
    let new_heap = app
        .send(
            Method::POST,
            &format!("{path}/heaps"),
            Some(&admin),
            extra(json!({ "name": "Work" })),
        )
        .await?;
    let renamed = app
        .patch(
            &admin,
            &path,
            &team["version"],
            json!({ "name": "Ops", "colour": "red" }),
        )
        .await?;
    let after = get_team(&app, &admin, &id).await?;
    let me = app.send(Method::GET, "/api/v1/me", Some(&admin), None).await?;

    // Assert
    expect_that!(new_team.status, eq(StatusCode::BAD_REQUEST));
    expect_that!(new_heap.status, eq(StatusCode::BAD_REQUEST));
    expect_that!(renamed.status, eq(StatusCode::BAD_REQUEST));
    expect_that!(after.body["name"], eq(&json!("Platform")));
    // Only the team's root heap: the refused heap request made none.
    expect_that!(after.body["heaps"].as_array().map(Vec::len), some(eq(1)));
    // Her personal team and Platform: the refused request made no team.
    expect_that!(me.body["teams"].as_array().map(Vec::len), some(eq(2)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_field_the_profile_patch_does_not_have_is_refused_and_nothing_is_saved() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (ada, _) = app.register_as("ada@example.test", "Ada").await?;
    let me = app.send(Method::GET, "/api/v1/me", Some(&ada), None).await?;
    let version = me.body["user"]["version"].clone();

    // Act
    let changed = app
        .patch(
            &ada,
            "/api/v1/me",
            &version,
            json!({ "display_name": "Countess", "nickname": "Countess" }),
        )
        .await?;
    let after = app.send(Method::GET, "/api/v1/me", Some(&ada), None).await?;

    // Assert
    expect_that!(changed.status, eq(StatusCode::BAD_REQUEST));
    expect_that!(after.body["user"]["display_name"], eq(&json!("Ada")));
    expect_that!(after.body["user"]["version"], eq(&version));
    Ok(())
}
