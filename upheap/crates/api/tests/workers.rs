//! Workers: how one is let in, what its token may do, what its runs see, and what ends it.

mod common;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use common::{CSRF, TestApp, TestResponse, World, code, world};
use domain::Duration;
use domain::worker::{CODE_GOOD_FOR, IDLE_FOR};
use googletest::prelude::*;
use serde_json::{Value, json};

const JOIN: &str = "/api/v1/workers/join";

/// Asks to join as a worker does, without a sign-in.
async fn ask(app: &TestApp, name: &str) -> Result<TestResponse> {
    let body = json!({ "name": name, "version": "0.0.1" });
    app.send(Method::POST, JOIN, None, Some(body)).await
}

async fn wait(app: &TestApp, asked: &Value) -> Result<TestResponse> {
    let body = json!({ "secret": asked["secret"] });
    app.send(Method::POST, &format!("{JOIN}/wait"), None, Some(body)).await
}

fn waiting_path(asked: &Value) -> Result<String> {
    let code = asked["code"].as_str().context("a code")?;
    Ok(format!("/api/v1/workers/waiting/{code}"))
}

async fn let_in(app: &TestApp, session: &str, asked: &Value, device: Option<&str>) -> Result<TestResponse> {
    let mut headers = vec![CSRF];
    headers.extend(device.map(|device| ("grove-device", device)));
    let path = format!("{}/let-in", waiting_path(asked)?);
    app.send_with(Method::POST, &path, Some(session), None, &headers).await
}

/// Lets a worker called `name` in, and returns its token.
async fn worker(app: &TestApp, session: &str, name: &str, device: Option<&str>) -> Result<String> {
    let asked = ask(app, name).await?.ensure(StatusCode::CREATED, "join")?.body;
    let_in(app, session, &asked, device)
        .await?
        .ensure(StatusCode::NO_CONTENT, "let in")?;
    let joined = wait(app, &asked).await?.ensure(StatusCode::OK, "wait")?;
    Ok(joined.body["token"].as_str().context("a token")?.to_owned())
}

async fn status(app: &TestApp, token: &str) -> Result<StatusCode> {
    Ok(app
        .send_bearer(Method::GET, "/api/v1/worker", token, None)
        .await?
        .status)
}

/// The person's list, as the reach of a run is told by example: Root > (Family > Presents, Work > (Website > Launch,
/// Tools > CLI)). The worker takes work from Website.
struct Tree {
    w: World,
    team: String,
    token: String,
    /// The item sent, in Website.
    key: String,
    run_token: String,
    run: String,
}

impl Tree {
    async fn new_heap(w: &World, team: &str, name: &str, parent: &str) -> Result<String> {
        let body = json!({ "name": name, "parent_id": parent });
        let made = w.app.post(&w.session, &format!("{team}/heaps"), body).await?;
        Ok(common::id_of(&made.ensure(StatusCode::CREATED, "heap")?.body).to_owned())
    }

    async fn plant() -> Result<Tree> {
        let w = world().await?;
        let heap_url = w.app.heap_url(&w.heap).await?;
        let team = heap_url.split("/heaps/").next().context("a team")?.to_owned();
        let family = Tree::new_heap(&w, &team, "Family", &w.heap).await?;
        Tree::new_heap(&w, &team, "Presents", &family).await?;
        let work = Tree::new_heap(&w, &team, "Work", &w.heap).await?;
        let website = Tree::new_heap(&w, &team, "Website", &work).await?;
        Tree::new_heap(&w, &team, "Launch", &website).await?;
        let tools = Tree::new_heap(&w, &team, "Tools", &work).await?;
        Tree::new_heap(&w, &team, "CLI", &tools).await?;
        let path = format!("{team}/heaps/website/agent?agent=build-box");
        w.app
            .put_empty(&w.session, &path)
            .await?
            .ensure(StatusCode::OK, "own heap")?;
        for heap in ["family", "presents", "work", "website", "launch", "tools", "cli"] {
            let body = json!({ "title": format!("Rotate in {heap}"), "need": "expected" });
            let path = format!("{team}/heaps/{heap}/items");
            w.app
                .post(&w.session, &path, body)
                .await?
                .ensure(StatusCode::CREATED, "item")?;
        }
        let token = worker(&w.app, &w.session, "build-box", None).await?;
        let list = w.app.get(&w.session, &format!("{team}/heaps/website/items")).await?;
        let key = key_in(&list.body).context("an item")?;
        let turn = format!("{team}/heaps/website/items/{key}/turn");
        w.app
            .post(&w.session, &turn, json!({ "reach": "one" }))
            .await?
            .ensure(StatusCode::CREATED, "send")?;
        let claimed = w
            .app
            .send_bearer(
                Method::POST,
                "/api/v1/work/runs",
                &token,
                Some(json!({ "heaps": [], "agent": "somebody-else" })),
            )
            .await?
            .ensure(StatusCode::CREATED, "claim")?
            .body;
        let text = |value: &Value| value.as_str().map(str::to_owned).context("a text");
        Ok(Tree {
            run_token: text(&claimed["run_token"])?,
            run: text(&claimed["run"]["id"])?,
            w,
            team,
            token,
            key,
        })
    }

    async fn in_run(&self, method: Method, path: &str, body: Option<Value>) -> Result<TestResponse> {
        self.w.app.send_bearer(method, path, &self.run_token, body).await
    }
}

/// The key of the first item of a list, wherever its groups have it.
fn key_in(list: &Value) -> Option<String> {
    match list {
        Value::Object(map) => match map.get("key") {
            Some(Value::String(key)) => Some(key.clone()),
            _ => map.values().find_map(key_in),
        },
        Value::Array(all) => all.iter().find_map(key_in),
        _ => None,
    }
}

#[gtest]
#[tokio::test]
async fn a_worker_is_let_in_by_its_code_and_gets_its_token_for_a_few_minutes() -> Result<()> {
    // Arrange
    let w = world().await?;
    let asked = ask(&w.app, "build-box")
        .await?
        .ensure(StatusCode::CREATED, "join")?
        .body;

    // Act
    let before = wait(&w.app, &asked).await?;
    let shown = w.app.get(&w.session, &waiting_path(&asked)?.to_lowercase()).await?;
    let let_in = let_in(&w.app, &w.session, &asked, None).await?;
    let joined = wait(&w.app, &asked).await?;
    let again = wait(&w.app, &asked).await?;
    w.app.clock.advance(Duration::from_minutes(3));
    let late = wait(&w.app, &asked).await?;

    // Assert
    expect_that!(before.body["token"], eq(&Value::Null));
    expect_that!(shown.status, eq(StatusCode::OK));
    expect_that!(shown.body["name"], eq("build-box"));
    expect_that!(shown.body["asked_label"], eq("just now"));
    expect_that!(shown.body["heaps"].as_array().map(Vec::len), some(eq(1)));
    expect_that!(shown.body["reaches_everything"], eq(true));
    expect_that!(shown.body["replaces"], eq(false));
    expect_that!(let_in.status, eq(StatusCode::NO_CONTENT));
    let token = joined.body["token"].as_str().context("a token")?;
    expect_that!(token, starts_with("upw_"));
    expect_that!(again.body["token"], eq(token));
    expect_that!(late.status, eq(StatusCode::NOT_FOUND));
    let own = w.app.send_bearer(Method::GET, "/api/v1/worker", token, None).await?;
    expect_that!(own.body["name"], eq("build-box"));
    expect_that!(own.body["expires_at"], eq(&Value::Null));
    let agents = w.app.get(&w.session, "/api/v1/me/agents").await?;
    expect_that!(agents.body["agents"][0]["name"], eq("build-box"));
    expect_that!(agents.body["agents"][0]["worker"]["heard_label"], eq("just now"));
    expect_that!(agents.body["agents"][0]["worker"]["other_version"], eq("0.0.1"));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn nobody_is_let_in_by_a_token_or_a_code_that_is_too_old() -> Result<()> {
    // Arrange
    let w = world().await?;
    let asked = ask(&w.app, "build-box").await?.body;
    let made = w.app.make_personal_token(&w.session, "ci", None).await?;
    let personal = made.body["secret"].as_str().context("a secret")?;
    let path = format!("{}/let-in", waiting_path(&asked)?);

    // Act
    let by_token = w.app.send_bearer(Method::POST, &path, personal, None).await?;
    let unknown = w.app.get(&w.session, "/api/v1/workers/waiting/BBBB-2222").await?;
    w.app.clock.advance(CODE_GOOD_FOR);
    let late = let_in(&w.app, &w.session, &asked, None).await?;
    let waited = wait(&w.app, &asked).await?;

    // Assert
    expect_that!(by_token.status, eq(StatusCode::UNAUTHORIZED));
    expect_that!(unknown.status, eq(StatusCode::NOT_FOUND));
    expect_that!(late.status, eq(StatusCode::NOT_FOUND));
    expect_that!(waited.status, eq(StatusCode::NOT_FOUND));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn at_most_five_wait_at_a_time() -> Result<()> {
    let w = world().await?;
    for n in 0..5 {
        ask(&w.app, &format!("box-{n}"))
            .await?
            .ensure(StatusCode::CREATED, "join")?;
    }

    let sixth = ask(&w.app, "box-5").await?;

    expect_that!(sixth.status, eq(StatusCode::SERVICE_UNAVAILABLE));
    expect_true!(sixth.headers.contains_key("retry-after"));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_worker_does_only_what_a_loop_does_and_under_its_own_name() -> Result<()> {
    // Arrange
    let t = Tree::plant().await?;
    let item = format!("{}/heaps/website/items/{}", t.team, t.key);
    let heartbeat = format!("/api/v1/work/runs/{}/heartbeat", t.run);
    let send = async |method: Method, path: &str, body: Value| {
        let sent = t.w.app.send_bearer(method, path, &t.token, Some(body)).await?;
        Ok::<_, anyhow::Error>(sent)
    };

    // Act and assert: what it may
    for path in [
        "/api/v1/worker",
        "/api/v1/me",
        "/api/v1/work/queue",
        "/api/v1/work/watches",
        &item,
        &format!("{}/heaps/tools", t.team),
    ] {
        let read = t.w.app.send_bearer(Method::GET, path, &t.token, None).await?;
        expect_that!(read.status, eq(StatusCode::OK), "{path}");
    }
    expect_that!(
        send(Method::POST, &heartbeat, json!({})).await?.status,
        eq(StatusCode::NO_CONTENT)
    );

    // What it may not
    let family = format!("{}/heaps/family", t.team);
    let hidden = t.w.app.send_bearer(Method::GET, &family, &t.token, None).await?;
    expect_that!(hidden.status, eq(StatusCode::NOT_FOUND));
    for (method, path) in [
        (Method::GET, "/api/v1/me/agents".to_owned()),
        (Method::GET, "/api/v1/me/items".to_owned()),
        (Method::GET, "/api/v1/me/history".to_owned()),
        (Method::POST, format!("{item}/comments")),
        (Method::PATCH, item.clone()),
        (Method::PUT, format!("{}/heaps/tools/agent?agent=build-box", t.team)),
        (Method::DELETE, "/api/v1/me/agents/build-box/worker".to_owned()),
    ] {
        let refused = send(method.clone(), &path, json!({})).await?;
        expect_that!(refused.status, eq(StatusCode::FORBIDDEN), "{method} {path}");
        expect_that!(code(&refused), some(eq("worker_forbidden")), "{method} {path}");
    }

    // The claim named somebody else.
    let agents = t.w.app.get(&t.w.session, "/api/v1/me/agents").await?;
    let names: Vec<_> = agents.body["agents"]
        .as_array()
        .context("agents")?
        .iter()
        .filter_map(|agent| agent["name"].as_str())
        .collect();
    expect_that!(names, elements_are![eq(&"build-box")]);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_worker_has_only_the_runs_it_claimed() -> Result<()> {
    // Arrange
    let t = Tree::plant().await?;
    let other = worker(&t.w.app, &t.w.session, "other-box", None).await?;
    let finish = format!("/api/v1/work/runs/{}/finish", t.run);

    // Act
    let by_other =
        t.w.app
            .send_bearer(Method::POST, &finish, &other, Some(json!({})))
            .await?;
    let leave = format!("{}/heaps/website/agent?agent=build-box&take_back=true", t.team);
    t.w.app
        .delete(&t.w.session, &leave)
        .await?
        .ensure(StatusCode::OK, "leave")?;
    let by_itself =
        t.w.app
            .send_bearer(Method::POST, &finish, &t.token, Some(json!({})))
            .await?;

    // Assert
    expect_that!(by_other.status, eq(StatusCode::NOT_FOUND));
    expect_that!(by_itself.status, eq(StatusCode::OK), "{}", by_itself.body);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_run_cannot_act_on_another_run_of_the_person() -> Result<()> {
    // Arrange: another run in reach, on an item of Tools.
    let t = Tree::plant().await?;
    let app = &t.w.app;
    let tools = app.get(&t.w.session, &format!("{}/heaps/tools", t.team)).await?.body;
    let tools = common::id_of(&tools).to_owned();
    app.accept_heap(&t.w.session, &tools)
        .await?
        .ensure(StatusCode::OK, "own heap")?;
    let key = app
        .new_item_key(&t.w.session, &tools, json!({ "title": "Oil the saw" }))
        .await?;
    app.send_turn(&t.w.session, &tools, &key, json!({ "reach": "one" }))
        .await?
        .ensure(StatusCode::CREATED, "send")?;
    let other = app.claimed(&t.w.session, &tools).await?;

    // Act and assert
    for (what, body) in [
        ("finish", json!({})),
        ("reached", json!({ "result": "Done" })),
        ("hand-back", json!({ "reason": "Tired" })),
        ("heartbeat", json!({})),
        ("new-comments", json!({})),
    ] {
        let path = format!("/api/v1/work/runs/{other}/{what}");
        let refused = t.in_run(Method::POST, &path, Some(body)).await?;
        expect_that!(
            refused.status,
            any![eq(StatusCode::NOT_FOUND), eq(StatusCode::FORBIDDEN)],
            "{what}: {}",
            refused.body
        );
    }
    let still = app
        .post(&t.w.session, &format!("/api/v1/work/runs/{other}/heartbeat"), json!({}))
        .await?;
    expect_that!(still.status.is_success(), eq(true), "{}", still.body);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_run_sees_the_heaps_in_its_reach_and_no_trace_of_the_others() -> Result<()> {
    // Arrange
    let t = Tree::plant().await?;

    // Act
    let me = t.in_run(Method::GET, "/api/v1/me", None).await?;
    let found = t.in_run(Method::GET, "/api/v1/me/search?q=rotate", None).await?;
    let team = t.in_run(Method::GET, &t.team, None).await?;
    let all = t.in_run(Method::GET, "/api/v1/me/items", None).await?;

    // Assert
    for (name, read) in [("me", &me), ("search", &found), ("team", &team), ("items", &all)] {
        expect_that!(read.status, eq(StatusCode::OK), "{name}");
        let text = read.body.to_string().to_lowercase();
        expect_false!(text.contains("family"), "{name}: {text}");
        expect_false!(text.contains("presents"), "{name}: {text}");
    }
    let titles = found.body.to_string();
    for heap in ["work", "website", "launch", "tools", "cli"] {
        expect_true!(titles.contains(&format!("Rotate in {heap}")), "{heap}");
        let read = t
            .in_run(Method::GET, &format!("{}/heaps/{heap}/items", t.team), None)
            .await?;
        expect_that!(read.status, eq(StatusCode::OK), "{heap}");
    }
    for heap in ["family", "presents"] {
        let read = t.in_run(Method::GET, &format!("{}/heaps/{heap}", t.team), None).await?;
        expect_that!(read.status, eq(StatusCode::NOT_FOUND), "{heap}");
        let add = json!({ "title": "Sneak", "need": "expected", "description": "In" });
        let added = t
            .in_run(Method::POST, &format!("{}/heaps/{heap}/items", t.team), Some(add))
            .await?;
        expect_that!(added.status, eq(StatusCode::NOT_FOUND), "{heap}");
    }
    for path in [
        "/api/v1/me/agents",
        "/api/v1/me/audit",
        "/api/v1/me/history",
        "/api/v1/me/results",
        "/api/v1/work/queue",
        &format!("{}/audit", t.team),
        &format!("{}/heaps/website/audit", t.team),
    ] {
        let refused = t.in_run(Method::GET, path, None).await?;
        expect_that!(code(&refused), some(eq("worker_forbidden")), "{path}");
    }
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_blocker_out_of_reach_is_not_named() -> Result<()> {
    // Arrange
    let t = Tree::plant().await?;
    let session = &t.w.session;
    let list = t.w.app.get(session, &format!("{}/heaps/tools/items", t.team)).await?;
    let blocker = key_in(&list.body).context("an item")?;
    let add = json!({ "title": "Waits", "need": "expected" });
    let waits =
        t.w.app
            .post(session, &format!("{}/heaps/tools/items", t.team), add)
            .await?
            .body;
    let path = format!("{}/heaps/tools/items", t.team);
    let blocker_item = t.w.app.get(session, &format!("{path}/{blocker}")).await?.body;
    let key = waits["key"].as_str().context("a key")?;
    let blocked = json!({ "state": "blocked", "blocked_by_item_id": blocker_item["id"] });
    t.w.app
        .patch(session, &format!("{path}/{key}"), &waits["version"], blocked)
        .await?
        .ensure(StatusCode::OK, "block")?;
    let family = t.w.app.get(session, &format!("{}/heaps/family", t.team)).await?.body;
    let version = blocker_item["version"].to_string();
    t.w.app
        .send_with(
            Method::POST,
            &format!("{path}/{blocker}/move"),
            Some(session),
            Some(json!({ "heap_id": family["id"] })),
            &[CSRF, ("if-match", &version)],
        )
        .await?
        .ensure(StatusCode::OK, "move")?;

    // Act
    let seen = t.in_run(Method::GET, &format!("{path}/{key}"), None).await?;
    let by_person = t.w.app.get(session, &format!("{path}/{key}")).await?;
    let followed = t.in_run(Method::GET, &format!("{path}/{blocker}"), None).await?;

    // Assert
    expect_that!(seen.status, eq(StatusCode::OK));
    expect_false!(seen.body.to_string().contains(&blocker), "{}", seen.body);
    expect_false!(seen.body.to_string().to_lowercase().contains("family"), "{}", seen.body);
    expect_true!(by_person.body.to_string().contains(&blocker));
    expect_that!(followed.status, eq(StatusCode::NOT_FOUND));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_run_at_home_sees_everything() -> Result<()> {
    let s = common::held().await?;
    s.new_heap("Family").await?;

    let me = s
        .app
        .send_bearer(Method::GET, "/api/v1/me/agents", &s.token, None)
        .await?;
    let run = s.app.send_bearer(Method::GET, "/api/v1/run", &s.token, None).await?;

    expect_that!(me.status, eq(StatusCode::OK));
    expect_that!(run.body["id"], eq(s.run.as_str()));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn signing_a_worker_out_ends_its_runs_token_too() -> Result<()> {
    // Arrange
    let t = Tree::plant().await?;
    let run = t.in_run(Method::GET, "/api/v1/run", None).await?;
    expect_that!(run.status, eq(StatusCode::OK));

    // Act
    t.w.app
        .delete(&t.w.session, "/api/v1/me/agents/build-box/worker")
        .await?
        .ensure(StatusCode::NO_CONTENT, "sign out")?;

    // Assert
    expect_that!(status(&t.w.app, &t.token).await?, eq(StatusCode::UNAUTHORIZED));
    let run = t.in_run(Method::GET, "/api/v1/run", None).await?;
    expect_that!(run.status, eq(StatusCode::UNAUTHORIZED));
    let agents = t.w.app.get(&t.w.session, "/api/v1/me/agents").await?;
    expect_that!(agents.body["agents"][0]["worker"], eq(&Value::Null));
    expect_that!(agents.body["agents"][0]["heaps"].as_array().map(Vec::len), some(eq(1)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_worker_signs_itself_out_and_a_new_one_of_its_name_takes_its_place() -> Result<()> {
    // Arrange
    let w = world().await?;
    let first = worker(&w.app, &w.session, "build-box", None).await?;
    let asked = ask(&w.app, "build-box").await?.body;

    // Act
    let shown = w.app.get(&w.session, &waiting_path(&asked)?).await?;
    let still = status(&w.app, &first).await?;
    let second = worker(&w.app, &w.session, "build-box", None).await?;

    // Assert
    expect_that!(shown.body["replaces"], eq(true));
    expect_that!(still, eq(StatusCode::OK));
    expect_that!(status(&w.app, &first).await?, eq(StatusCode::UNAUTHORIZED));
    let left = w
        .app
        .send_bearer(Method::DELETE, "/api/v1/worker", &second, None)
        .await?;
    expect_that!(left.status, eq(StatusCode::NO_CONTENT));
    expect_that!(status(&w.app, &second).await?, eq(StatusCode::UNAUTHORIZED));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn removing_the_agent_signs_its_worker_out() -> Result<()> {
    let w = world().await?;
    let token = worker(&w.app, &w.session, "build-box", None).await?;

    w.app
        .delete(&w.session, "/api/v1/me/agents/build-box?take_back=true")
        .await?
        .ensure(StatusCode::OK, "remove")?;

    expect_that!(status(&w.app, &token).await?, eq(StatusCode::UNAUTHORIZED));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_worker_ends_after_a_week_without_a_word_but_not_for_the_time_the_server_was_off() -> Result<()> {
    // Arrange
    let w = world().await?;
    let token = worker(&w.app, &w.session, "build-box", None).await?;
    let hours = |count| Duration::from_hours(count);

    // Act: off for ten days, then on for six with nothing heard, each time looking at the clock as a server does.
    let (tokens, kept_at) = w.app.services.kept_tokens().await?;
    w.app.clock.advance(hours(10 * 24));
    w.app.services.restore_tokens(tokens, kept_at);
    for _ in 0..(6 * 24 * 4) {
        w.app.clock.advance(Duration::from_minutes(15));
        w.app.services.kept_tokens().await?;
    }
    let after_six_days = status(&w.app, &token).await?;
    let mut waited = Duration::from_minutes(0);
    while waited < IDLE_FOR {
        w.app.clock.advance(Duration::from_minutes(15));
        w.app.services.kept_tokens().await?;
        waited = Duration::from_millis(waited.as_seconds_ceil() * 1000 + 15 * 60 * 1000);
    }

    // Assert
    expect_that!(after_six_days, eq(StatusCode::OK));
    expect_that!(status(&w.app, &token).await?, eq(StatusCode::UNAUTHORIZED));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_token_for_the_environment_ends_at_its_date_and_has_to_end() -> Result<()> {
    // Arrange
    let w = world().await?;
    let make = async |expires_in: &str| {
        let body = json!({ "name": "build-box", "expires_in": expires_in });
        w.app.post(&w.session, "/api/v1/me/worker-tokens", body).await
    };

    // Act
    let never = make("never").await?;
    let made = make("30_days").await?.ensure(StatusCode::CREATED, "token")?;
    let token = made.body["secret"].as_str().context("a secret")?;
    w.app.clock.advance(Duration::from_days(29));
    let before = status(&w.app, token).await?;
    w.app.clock.advance(Duration::from_days(1));

    // Assert
    expect_that!(never.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(never.body["field"], eq("expires_in"));
    expect_that!(token, starts_with("upw_"));
    expect_that!(before, eq(StatusCode::OK));
    expect_that!(status(&w.app, token).await?, eq(StatusCode::UNAUTHORIZED));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_worker_let_in_on_a_device_is_out_once_the_device_is() -> Result<()> {
    // Arrange
    let w = world().await?;
    let token = worker(&w.app, &w.session, "build-box", Some("phone")).await?;
    let here = worker(&w.app, &w.session, "home-box", None).await?;
    let secret = |token: &str| service::auth::TokenSecret::from_client(token.to_owned());

    // Act
    let with_it = w
        .app
        .services
        .sign_out_without_device(&secret(&token), &["laptop", "phone"]);
    let without = w.app.services.sign_out_without_device(&secret(&token), &["laptop"]);
    let let_in_here = w.app.services.sign_out_without_device(&secret(&here), &["laptop"]);

    // Assert
    expect_that!((with_it, without, let_in_here), eq((false, true, false)));
    expect_that!(status(&w.app, &token).await?, eq(StatusCode::UNAUTHORIZED));
    expect_that!(status(&w.app, &here).await?, eq(StatusCode::OK));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_worker_says_which_sign_in_is_gone() -> Result<()> {
    let w = world().await?;
    let token = worker(&w.app, &w.session, "build-box", None).await?;
    let report = json!({ "version": "<b>", "signed_out_of": ["github"] });

    w.app
        .send_bearer(Method::PUT, "/api/v1/worker", &token, Some(report))
        .await?
        .ensure(StatusCode::NO_CONTENT, "report")?;

    let agents = w.app.get(&w.session, "/api/v1/me/agents").await?;
    let worker = &agents.body["agents"][0]["worker"];
    expect_that!(worker["signed_out_of"], eq(&json!(["github"])));
    expect_that!(worker["other_version"], eq(&Value::Null));
    Ok(())
}
