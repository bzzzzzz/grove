//! Changes to a heap that agents suggest: which heaps a run may suggest them for, what accepting does when the heap has
//! changed since, and what a dismissal leaves for later runs.

mod common;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use common::{TestResponse, World, refusal, world};
use googletest::prelude::*;
use serde_json::{Value, json};

const CONTEXT: &str = "# Build\nRun make.\n\n# Review\nIn a pull request.\n\n# Release\nOn Fridays.";

/// Tasks > (Work > Website, Home), with a context on Work, and a run on an item of Website.
struct Scene {
    w: World,
    team: String,
    run: String,
    key: String,
}

async fn scene() -> Result<Scene> {
    let w = world().await?;
    let heap_url = w.app.heap_url(&w.heap).await?;
    let team = heap_url.split("/heaps/").next().context("a team")?.to_owned();
    let new_heap = async |name: &str, parent: &str| {
        let body = json!({ "name": name, "parent_id": parent });
        let made = w.app.post(&w.session, &format!("{team}/heaps"), body).await?;
        let made = made.ensure(StatusCode::CREATED, "heap")?;
        Ok::<_, anyhow::Error>(common::id_of(&made.body).to_owned())
    };
    let work = new_heap("Work", &w.heap).await?;
    let website = new_heap("Website", &work).await?;
    new_heap("Home", &w.heap).await?;
    w.app
        .accept_heap(&w.session, &website)
        .await?
        .ensure(StatusCode::OK, "own heap")?;
    let key = w
        .app
        .new_item_key(&w.session, &website, json!({ "title": "Rotate the certs" }))
        .await?;
    w.app
        .send_turn(&w.session, &website, &key, json!({ "reach": "one" }))
        .await?
        .ensure(StatusCode::CREATED, "send")?;
    let s = Scene {
        run: String::new(),
        team,
        key,
        w,
    };
    s.edit_work(json!({ "context": CONTEXT, "links": [{ "name": "Docs", "url": "https://old.example/" }] }))
        .await?;
    // The run starts after the heap was written.
    s.w.app.clock.advance(domain::Duration::from_minutes(1));
    let run = s.w.app.claimed(&s.w.session, &website).await?;
    s.w.app.clock.advance(domain::Duration::from_minutes(1));
    Ok(Scene { run, ..s })
}

impl Scene {
    fn heap(&self, slug: &str) -> String {
        format!("{}/heaps/{slug}", self.team)
    }

    async fn work(&self) -> Result<Value> {
        Ok(self.w.app.get(&self.w.session, &self.heap("work")).await?.body)
    }

    /// The person changes Work.
    async fn edit_work(&self, body: Value) -> Result<()> {
        let version = self.work().await?["version"].clone();
        self.w
            .app
            .patch(&self.w.session, &self.heap("work"), &version, body)
            .await?
            .ensure(StatusCode::OK, "edit")?;
        Ok(())
    }

    async fn suggest(&self, slug: &str, body: Value) -> Result<TestResponse> {
        let path = format!("{}/suggestions", self.heap(slug));
        self.w.in_run(&self.run, Method::POST, &path, Some(body)).await
    }

    /// Suggests that Work be built with Bazel. Returns the suggestion's path.
    async fn suggested(&self) -> Result<String> {
        let context = CONTEXT.replace("Run make.", "Run bazel test.");
        let made = self
            .suggest("work", json!({ "context": context, "why": "The tests moved to Bazel" }))
            .await?
            .ensure(StatusCode::CREATED, "suggest")?;
        let id = common::id_of(&made.body);
        Ok(format!("{}/suggestions/{id}", self.heap("work")))
    }

    async fn list(&self) -> Result<Value> {
        let path = format!("{}/suggestions", self.heap("work"));
        Ok(self.w.app.get(&self.w.session, &path).await?.body)
    }

    async fn accept(&self, path: &str, body: Value) -> Result<TestResponse> {
        self.w.app.post(&self.w.session, &format!("{path}/accept"), body).await
    }
}

/// The lines that are removed or added.
fn changed(suggestion: &Value) -> Vec<(String, String)> {
    let text = |line: &Value, field: &str| line[field].as_str().unwrap_or_default().to_owned();
    suggestion["lines"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|line| (text(line, "kind"), text(line, "text")))
        .filter(|(kind, _)| kind != "same")
        .collect()
}

fn pair(kind: &str, text: &str) -> (String, String) {
    (kind.to_owned(), text.to_owned())
}

#[gtest]
#[tokio::test]
async fn a_suggestion_waits_and_changes_nothing_until_it_is_accepted() -> Result<()> {
    // Arrange
    let s = scene().await?;

    // Act
    let path = s.suggested().await?;
    let before = s.work().await?;
    let waiting = s.w.waiting().await?;
    let accepted = s.accept(&path, json!({})).await?;
    let again = s.accept(&path, json!({})).await?;

    // Assert
    expect_that!(before["context"], eq(CONTEXT));
    let suggestion = &waiting["suggestions"][0];
    expect_that!(waiting["count"], eq(&json!(0)));
    expect_that!(suggestion["heap"]["slug"], eq("work"));
    expect_that!(suggestion["item"]["key"], eq(&json!(s.key)));
    expect_that!(suggestion["why"], eq("The tests moved to Bazel"));
    expect_that!(suggestion["conflict"], eq(false));
    expect_that!(
        changed(suggestion),
        elements_are![eq(&pair("removed", "Run make.")), eq(&pair("added", "Run bazel test."))]
    );
    expect_that!(accepted.status, eq(StatusCode::OK));
    expect_that!(
        accepted.body["context"],
        eq(&json!(CONTEXT.replace("Run make.", "Run bazel test.")))
    );
    expect_that!(refusal(&again), eq((StatusCode::CONFLICT, "suggestion_ended")));
    expect_that!(s.w.waiting().await?["suggestions"], eq(&json!([])));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn accepting_keeps_what_the_person_changed_elsewhere_since() -> Result<()> {
    // Arrange: one change after the run began and before it suggests, and one after.
    let s = scene().await?;
    let edited = CONTEXT.replace("On Fridays.", "On Mondays.");
    s.edit_work(json!({ "context": edited })).await?;
    let path = s.suggested().await?;
    let edited = format!("{edited}\n\n# Chat\nIn the usual place.");
    s.edit_work(json!({ "context": edited })).await?;

    // Act
    let shown = s.list().await?;
    let accepted = s.accept(&path, json!({})).await?;

    // Assert
    expect_that!(changed(&shown["suggestions"][0]), len(eq(2)));
    expect_that!(
        accepted.body["context"],
        eq(&json!(edited.replace("Run make.", "Run bazel test.")))
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_suggestion_against_a_context_the_server_no_longer_knows_conflicts() -> Result<()> {
    // Arrange: the person edits after the claim, and a restart loses the record of it, as an edit in the files has none.
    let s = scene().await?;
    let edited = CONTEXT.replace("On Fridays.", "On Mondays.");
    s.edit_work(json!({ "context": edited })).await?;
    s.w.app.lose_audit_log().await?;

    // Act
    let path = s.suggested().await?;
    let accepted = s.accept(&path, json!({})).await?;

    // Assert
    expect_that!(refusal(&accepted), eq((StatusCode::CONFLICT, "suggestion_conflict")));
    expect_that!(s.work().await?["context"], eq(&json!(edited)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_archived_heap_that_isnt_the_items_does_not_end_the_run() -> Result<()> {
    // Arrange
    let s = scene().await?;
    let home = s.w.app.get(&s.w.session, &s.heap("home")).await?.body;
    let home = common::id_of(&home).to_owned();
    let key =
        s.w.app
            .new_item_key(&s.w.session, &home, json!({ "title": "Water the plants" }))
            .await?;
    s.w.app
        .post_empty(&s.w.session, &format!("{}/archive", s.heap("home")))
        .await?
        .ensure(StatusCode::OK, "archive")?;

    // Act
    let comment = format!("{}/items/{key}/comments", s.heap("home"));
    let refused =
        s.w.in_run(&s.run, Method::POST, &comment, Some(json!({ "body": "Seen" })))
            .await?;

    // Assert
    expect_that!(refusal(&refused), eq((StatusCode::CONFLICT, "heap_archived")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_change_to_the_same_part_can_only_be_accepted_edited() -> Result<()> {
    // Arrange
    let s = scene().await?;
    let path = s.suggested().await?;
    s.edit_work(json!({ "context": CONTEXT.replace("Run make.", "Run just.") }))
        .await?;
    let shown = s.list().await?["suggestions"][0].clone();
    let edited = json!({ "edited": { "context": "Run both.", "links": [] } });
    let version = shown["heap_version"].to_string();

    // Act
    let plain = s.accept(&path, json!({})).await?;
    let without_version = s.accept(&path, edited.clone()).await?;
    let accepted =
        s.w.app
            .send_with(
                Method::POST,
                &format!("{path}/accept"),
                Some(&s.w.session),
                Some(edited),
                &[common::CSRF, ("if-match", &version)],
            )
            .await?;

    // Assert
    expect_that!(shown["conflict"], eq(true));
    expect_that!(
        shown["context"],
        eq(&json!(CONTEXT.replace("Run make.", "Run bazel test.")))
    );
    expect_that!(
        shown["current_context"],
        eq(&json!(CONTEXT.replace("Run make.", "Run just.")))
    );
    expect_that!(refusal(&plain), eq((StatusCode::CONFLICT, "suggestion_conflict")));
    expect_that!(
        refusal(&without_version),
        eq((StatusCode::PRECONDITION_REQUIRED, "version_required"))
    );
    expect_that!(accepted.status, eq(StatusCode::OK));
    expect_that!(accepted.body["context"], eq("Run both."));
    expect_that!(accepted.body["links"], eq(&json!([])));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_link_is_added_or_gets_a_new_address() -> Result<()> {
    let s = scene().await?;
    let links = json!([
        { "name": "Docs", "url": "https://new.example/" },
        { "name": "Board", "url": "https://board.example/" },
    ]);
    let made = s
        .suggest("work", json!({ "links": links, "why": "They moved" }))
        .await?
        .ensure(StatusCode::CREATED, "suggest")?;

    let path = format!("{}/suggestions/{}", s.heap("work"), common::id_of(&made.body));
    let accepted = s.accept(&path, json!({})).await?;

    expect_that!(made.body["link_changes"][0]["was"], eq("https://old.example/"));
    expect_that!(made.body["link_changes"][1]["was"], eq(&Value::Null));
    expect_that!(made.body["lines"], eq(&json!([])));
    expect_that!(accepted.body["links"], eq(&links));
    expect_that!(accepted.body["context"], eq(CONTEXT));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_run_suggests_for_its_items_heap_and_those_above_and_only_a_run_does() -> Result<()> {
    // Arrange
    let s = scene().await?;
    let body = json!({ "context": "New", "why": "It is" });
    let root = s.w.app.heap_url(&s.w.heap).await?;
    let root = root.rsplit('/').next().context("a slug")?;

    // Act
    let own = s.suggest("website", body.clone()).await?;
    let top = s.suggest(root, body.clone()).await?;
    let beside = s.suggest("home", body.clone()).await?;
    let same = s.suggest("work", json!({ "context": CONTEXT, "why": "It is" })).await?;
    let no_why = s.suggest("work", json!({ "context": "New", "why": " " })).await?;
    let path = format!("{}/suggestions", s.heap("work"));
    let person = s.w.app.post(&s.w.session, &path, body).await?;

    // Assert
    expect_that!(own.status, eq(StatusCode::CREATED));
    expect_that!(top.status, eq(StatusCode::CREATED));
    expect_that!(refusal(&beside), eq((StatusCode::FORBIDDEN, "run_suggest_elsewhere")));
    expect_that!(
        refusal(&same),
        eq((StatusCode::UNPROCESSABLE_ENTITY, "nothing_suggested"))
    );
    expect_that!(no_why.body["field"], eq("why"));
    expect_that!(refusal(&person), eq((StatusCode::CONFLICT, "not_in_run")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_second_suggestion_replaces_the_first_and_the_reviews_stands_beside_it() -> Result<()> {
    // Arrange
    let s = scene().await?;
    s.suggested().await?;
    s.suggest("work", json!({ "context": "Second", "why": "Better" }))
        .await?
        .ensure(StatusCode::CREATED, "suggest")?;
    let run = format!("/api/v1/work/runs/{}", s.run);
    s.w.app
        .post(&s.w.session, &format!("{run}/finish"), json!({}))
        .await?
        .ensure(StatusCode::OK, "finish")?;
    s.w.app
        .post(&s.w.session, &format!("{run}/review"), json!({}))
        .await?
        .ensure(StatusCode::OK, "review")?;

    // Act
    let after_the_run = s.suggest("work", json!({ "context": "Third", "why": "Late" })).await?;
    let in_review =
        s.w.app
            .send_with(
                Method::POST,
                &format!("{}/suggestions", s.heap("work")),
                Some(&s.w.session),
                Some(json!({ "context": "Reviewed", "why": "Learned" })),
                &[common::CSRF, ("upheap-review", &s.run)],
            )
            .await?;

    // Assert
    expect_that!(refusal(&after_the_run), eq((StatusCode::CONFLICT, "run_over")));
    expect_that!(in_review.status, eq(StatusCode::CREATED), "{}", in_review.body);
    let shown = s.list().await?;
    expect_that!(
        common::texts(&shown["suggestions"], "/why"),
        elements_are![eq(&"Better"), eq(&"Learned")]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_dismissal_says_why_to_later_runs_and_an_agent_answers_nothing() -> Result<()> {
    // Arrange
    let s = scene().await?;
    let path = s.suggested().await?;
    let body = json!({ "because": "Bazel is only a trial" });

    // Act
    let by_agent =
        s.w.in_run(&s.run, Method::POST, &format!("{path}/dismiss"), Some(body.clone()))
            .await?;
    let dismissed = s.w.app.post(&s.w.session, &format!("{path}/dismiss"), body).await?;

    // Assert
    expect_that!(by_agent.status, eq(StatusCode::FORBIDDEN));
    expect_that!(dismissed.status, eq(StatusCode::NO_CONTENT));
    let shown = s.list().await?;
    expect_that!(shown["suggestions"], eq(&json!([])));
    expect_that!(shown["dismissed"][0]["why"], eq("The tests moved to Bazel"));
    expect_that!(shown["dismissed"][0]["because"], eq("Bazel is only a trial"));
    expect_that!(s.work().await?["context"], eq(CONTEXT));
    Ok(())
}
