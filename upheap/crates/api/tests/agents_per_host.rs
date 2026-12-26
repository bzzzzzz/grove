//! A person's agents, named by host: a claim makes one, `GET /me/agents` lists them, and a run records the agent.

mod common;

use std::ops::Deref;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use common::{START, TestResponse, World, field_refusal, id_of, key_of, refusal, texts, world};
use domain::Duration;
use googletest::prelude::*;
use serde_json::{Value, json};

/// Ada with a heap called "Blog", which only her agent "laptop" takes work from.
struct Blog {
    world: World,
    blog: String,
    /// The response to adding the heap to the agent's own.
    added: Value,
}

impl Deref for Blog {
    type Target = World;

    fn deref(&self) -> &World {
        &self.world
    }
}

async fn blog_of_the_laptop() -> Result<Blog> {
    let world = world().await?;
    let blog = world.new_heap("Blog").await?;
    let added = world
        .add_own(&blog, "laptop")
        .await?
        .ensure(StatusCode::OK, "add")?
        .body;
    Ok(Blog { world, blog, added })
}

/// What a claim by `agent` sends, or by nobody named.
fn claim_by(agent: Option<&str>) -> Value {
    agent.map_or_else(|| json!({}), |name| json!({ "agent": name }))
}

impl World {
    /// Adds a note to the person's own heap and sends it to an agent.
    async fn send_note(&self, title: &str) -> Result<()> {
        let key = key_of(&self.new_item(json!({ "title": title })).await?).to_owned();
        self.send_turn(&key).await
    }

    /// Adds an item to `heap` and sends it to an agent, and returns it as it was before.
    async fn send_in(&self, heap: &str, title: &str) -> Result<Value> {
        let body = json!({ "title": title, "description": "Why" });
        let item = self.app.new_item(&self.session, heap, body).await?;
        self.app
            .send_turn(&self.session, heap, key_of(&item), json!({ "reach": "one" }))
            .await?
            .ensure(StatusCode::CREATED, "send")?;
        Ok(item)
    }

    /// `item` of `heap` as it is now.
    async fn now(&self, heap: &str, item: &Value) -> Result<Value> {
        self.app.get_item(&self.session, heap, key_of(item)).await
    }

    /// `PUT` or `DELETE` of `heap` in the own heaps of `agent`, or the default set without one.
    async fn write_set(&self, method: Method, heap: &str, query: &str) -> Result<TestResponse> {
        let url = format!("{}/agent?{query}", self.app.heap_url(heap).await?);
        self.app.send(method, &url, Some(&self.session), None).await
    }

    async fn add_own(&self, heap: &str, agent: &str) -> Result<TestResponse> {
        self.write_set(Method::PUT, heap, &format!("agent={agent}")).await
    }

    async fn remove_own(&self, heap: &str, agent: &str, take_back: bool) -> Result<TestResponse> {
        self.write_set(Method::DELETE, heap, &format!("agent={agent}&take_back={take_back}"))
            .await
    }

    async fn remove_agent(&self, agent: &str, take_back: bool) -> Result<TestResponse> {
        let url = format!("/api/v1/me/agents/{agent}?take_back={take_back}");
        self.app.delete(&self.session, &url).await
    }

    /// The key of the item a claim by `agent` gets, `None` when it gets nothing.
    async fn claimed_key(&self, agent: Option<&str>) -> Result<Option<String>> {
        let claimed = self.claim_with(claim_by(agent)).await?;
        anyhow::ensure!(claimed.status.is_success(), "claim failed: {}", claimed.body);
        Ok(claimed.body["run"]["item"]["key"].as_str().map(str::to_owned))
    }

    async fn claim_with(&self, body: Value) -> Result<TestResponse> {
        self.app.post(&self.session, "/api/v1/work/runs", body).await
    }

    /// Claims as `agent`, which must get an item, and returns the run.
    async fn run_of(&self, agent: Option<&str>) -> Result<Value> {
        let claimed = self
            .claim_with(claim_by(agent))
            .await?
            .ensure(StatusCode::CREATED, "claim")?;
        Ok(claimed.body["run"].clone())
    }

    async fn finish(&self, run: &Value, body: Value) -> Result<TestResponse> {
        let path = format!("/api/v1/work/runs/{}/finish", id_of(run));
        self.app.post(&self.session, &path, body).await
    }

    /// Claims as `agent` and ends the run as limited with `limit` fields added to the finish body. Returns the run's
    /// item key.
    async fn limited_run(&self, agent: &str, limit: Value) -> Result<String> {
        let run = self.run_of(Some(agent)).await?;
        let mut body = limit;
        body["limited"] = json!(true);
        self.finish(&run, body).await?.ensure(StatusCode::OK, "finish")?;
        Ok(run["item"]["key"].as_str().context("no key")?.to_owned())
    }

    async fn agents(&self) -> Result<Value> {
        Ok(self.app.read(&self.session, "/api/v1/me/agents").await?["agents"].clone())
    }

    /// The heaps of the default set.
    async fn default_heaps(&self) -> Result<Value> {
        let set = self.app.read(&self.session, "/api/v1/me/agent-heaps").await?;
        Ok(set["heaps"].clone())
    }

    /// A run claimed by `agent` makes a heap from its note, which is in `heap`. Returns the new heap's ID.
    async fn heap_made_in_a_run(&self, heap: &str, agent: Option<&str>) -> Result<String> {
        let note = self.send_in(heap, "A move").await?;
        let run = self.run_of(agent).await?;
        let team = self.app.personal_team_id(&self.session).await?;
        let made = self
            .in_run(
                id_of(&run),
                Method::POST,
                &format!("{}/heaps", self.app.team_url(&team).await?),
                Some(json!({ "name": "Blog move", "context": "A move.", "origin_id": note["id"] })),
            )
            .await?
            .ensure(StatusCode::CREATED, "make heap")?;
        Ok(id_of(&made.body).to_owned())
    }
}

/// Ada with a note that her agent "laptop" stopped on at a limit, of which it said `limit`.
async fn limited(limit: Value) -> Result<World> {
    let w = world().await?;
    w.send_note("First").await?;
    w.limited_run("laptop", limit).await?;
    Ok(w)
}

/// [`limited`] at a five-hour limit, which resets in three hours.
async fn limited_for_three_hours() -> Result<World> {
    let resets_at = START + 3 * 60 * 60 * 1_000;
    limited(json!({ "limit_resets_at": resets_at, "limit_window": "five_hour" })).await
}

/// The last limit of the first of `agents` doesn't hold it.
fn expect_not_held(agents: &Value, when: &str) {
    expect_that!(agents[0]["last_limit"]["held"], eq(&json!(false)), "{when}");
    expect_that!(agents[0]["last_limit"]["resets_label"], eq(&Value::Null), "{when}");
}

/// The only agent there is has `name`.
fn expect_only_agent(agents: &Value, name: &str) {
    expect_that!(texts(agents, "/name"), elements_are![eq(&name)]);
    expect_that!(agents.as_array().map(Vec::len), some(eq(1)));
}

#[gtest]
#[tokio::test]
async fn a_claim_that_names_an_agent_makes_it() -> Result<()> {
    let w = world().await?;

    let claimed = w.claim_with(json!({ "agent": "laptop" })).await?;

    expect_that!(claimed.status, eq(StatusCode::OK));
    let now = w.app.services.now().as_millis();
    let agents = w.agents().await?;
    expect_only_agent(&agents, "laptop");
    expect_that!(agents[0]["created_at"], eq(&json!(now)));
    expect_that!(agents[0]["last_claim_at"], eq(&json!(now)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_agents_list_says_in_days_how_long_ago_a_claim_named_the_agent() -> Result<()> {
    let w = world().await?;
    w.claim_with(json!({ "agent": "laptop" })).await?;

    let agents = w.agents().await?;

    expect_that!(agents[0]["last_claim_label"], eq(&json!("today")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_same_name_is_one_agent_and_each_claim_moves_its_last_claim() -> Result<()> {
    let w = world().await?;
    w.claim_with(json!({ "agent": "laptop" })).await?;
    let made_at = w.app.services.now().as_millis();
    w.app.clock.advance(Duration::from_minutes(5));

    w.claim_with(json!({ "agent": " laptop " })).await?;
    w.claim_with(json!({ "agent": "Desk" })).await?;

    let agents = w.agents().await?;
    expect_that!(texts(&agents, "/name"), elements_are![eq(&"Desk"), eq(&"laptop")]);
    expect_that!(agents[1]["created_at"], eq(&json!(made_at)));
    expect_that!(agents[1]["last_claim_at"], eq(&json!(w.app.services.now().as_millis())));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_run_records_the_agent_that_claimed_it_and_none_without_one() -> Result<()> {
    let w = world().await?;
    w.send_note("First").await?;
    w.send_note("Second").await?;

    let named = w.run_of(Some("laptop")).await?;
    let unnamed = w.run_of(None).await?;

    let agents = w.agents().await?;
    expect_that!(
        w.app.run_agent_id(id_of(&named)).await?,
        some(eq(agents[0]["id"].as_str().context("no id")?))
    );
    expect_that!(w.app.run_agent_id(id_of(&unnamed)).await?, none());
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_claim_without_a_name_makes_no_agent() -> Result<()> {
    let w = world().await?;

    w.claim_with(json!({})).await?;
    w.claim_with(json!({ "agent": null })).await?;
    w.claim_with(json!({ "agent": "  " })).await?;

    expect_that!(w.app.count_rows("agents").await?, eq(0));
    Ok(())
}

/// How an agent's name that can't be one is refused.
const BAD_AGENT: (StatusCode, &str, &str) = (StatusCode::UNPROCESSABLE_ENTITY, "invalid_fields", "agent");

#[gtest]
#[tokio::test]
async fn a_name_that_is_too_long_or_has_a_control_character_is_refused() -> Result<()> {
    let w = world().await?;

    for name in ["x".repeat(65), "lap\ttop".to_owned()] {
        let claimed = w.claim_with(json!({ "agent": name })).await?;

        expect_that!(field_refusal(&claimed), eq(BAD_AGENT), "{name:?}");
    }
    for path in ["next", "queue", "watches"] {
        let url = format!("/api/v1/work/{path}?agent={}", "x".repeat(65));
        let read = w.app.get(&w.session, &url).await?;
        expect_that!(read.status, eq(StatusCode::UNPROCESSABLE_ENTITY), "{path}");
        expect_that!(read.body["field"], eq(&json!("agent")), "{path}");
    }
    expect_that!(w.app.count_rows("agents").await?, eq(0));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn reading_the_queue_for_an_unknown_agent_makes_none_and_gives_the_default_answer() -> Result<()> {
    let w = world().await?;
    w.send_note("First").await?;

    let plain = w.app.get(&w.session, "/api/v1/work/next").await?;
    let named = w.app.get(&w.session, "/api/v1/work/next?agent=unknown").await?;

    expect_that!(named.status, eq(StatusCode::OK));
    expect_that!(named.body["item"].is_null(), eq(false));
    expect_that!(named.body, eq(&plain.body));
    expect_that!(w.app.count_rows("agents").await?, eq(0));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn only_the_callers_agents_are_listed() -> Result<()> {
    let w = world().await?;
    let (other, _) = w.app.register("bob@example.test").await?;
    w.app
        .post(&other, "/api/v1/work/runs", json!({ "agent": "bobs" }))
        .await?;
    w.claim_with(json!({ "agent": "laptop" })).await?;

    let agents = w.agents().await?;

    expect_only_agent(&agents, "laptop");
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_agent_with_own_heaps_takes_work_from_them_and_not_from_the_default_set() -> Result<()> {
    let w = blog_of_the_laptop().await?;
    let in_h = w.send_in(&w.blog, "In the blog").await?;
    let first = w.send_in(&w.heap, "First default").await?;
    let second = w.send_in(&w.heap, "Second default").await?;

    let laptop = w.claimed_key(Some("laptop")).await?;
    let laptop_again = w.claimed_key(Some("laptop")).await?;
    let desk = w.claimed_key(Some("desk")).await?;
    let anonymous = w.claimed_key(None).await?;

    expect_that!(w.added["changed"], eq(true));
    expect_that!(laptop, some(eq(key_of(&in_h))));
    expect_that!(laptop_again, none());
    let mut rest = [desk, anonymous].map(|key| key.unwrap_or_default());
    rest.sort();
    let mut defaults = [&first, &second].map(|item| key_of(item).to_owned());
    defaults.sort();
    expect_that!(rest, eq(&defaults));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_send_counts_a_heap_that_is_only_in_an_agents_own_heaps() -> Result<()> {
    let w = blog_of_the_laptop().await?;
    let item = json!({ "title": "In the blog", "description": "Why" });
    let item = w.app.new_item(&w.session, &w.blog, item).await?;

    let sent = w
        .app
        .send_turn(&w.session, &w.blog, key_of(&item), json!({ "reach": "one" }))
        .await?;

    expect_that!(sent.status, eq(StatusCode::CREATED));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_agents_list_has_each_agents_own_heaps_and_adding_twice_changes_nothing() -> Result<()> {
    let w = world().await?;
    let h = w.new_heap("Blog").await?;
    w.claim_with(json!({ "agent": "desk" })).await?;

    let first = w.add_own(&h, "laptop").await?;
    let second = w.add_own(&h, "laptop").await?;

    expect_that!(first.body["changed"], eq(true));
    expect_that!(texts(&first.body["heaps"], "/id"), elements_are![eq(&h)]);
    expect_that!(second.body["changed"], eq(false));
    let agents = w.agents().await?;
    expect_that!(agents[0]["name"], eq(&json!("desk")));
    expect_that!(agents[0]["heaps"], eq(&json!([])));
    expect_that!(agents[1]["name"], eq(&json!("laptop")));
    expect_that!(texts(&agents[1]["heaps"], "/id"), elements_are![eq(&h)]);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn adding_a_heap_for_a_new_name_makes_the_agent() -> Result<()> {
    let w = world().await?;
    let h = w.new_heap("Blog").await?;

    w.add_own(&h, "laptop").await?;

    let agents = w.agents().await?;
    expect_only_agent(&agents, "laptop");
    expect_that!(agents[0]["last_claim_at"], eq(&Value::Null));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn removing_a_heap_another_agent_or_the_default_set_still_has_takes_nothing_back() -> Result<()> {
    let w = blog_of_the_laptop().await?;
    w.add_own(&w.blog, "desk").await?;
    let item = w.send_in(&w.blog, "In the blog").await?;

    let by_agent = w.remove_own(&w.blog, "laptop", false).await?;
    let after_agent = w.now(&w.blog, &item).await?;
    w.write_set(Method::PUT, &w.blog, "").await?;
    let by_default = w.remove_own(&w.blog, "desk", false).await?;
    let after_default = w.now(&w.blog, &item).await?;

    expect_that!(by_agent.body["changed"], eq(true));
    expect_that!(by_agent.body["taken_back"], eq(&json!([])));
    expect_that!(after_agent["turn"], not(eq(&Value::Null)));
    expect_that!(by_default.body["changed"], eq(true));
    expect_that!(after_default["turn"], not(eq(&Value::Null)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn removing_the_only_heap_that_reaches_an_open_turn_previews_then_takes_it_back() -> Result<()> {
    let w = blog_of_the_laptop().await?;
    let item = w.send_in(&w.blog, "In the blog").await?;

    let preview = w.remove_own(&w.blog, "laptop", false).await?;
    let after_preview = w.now(&w.blog, &item).await?;
    let done = w.remove_own(&w.blog, "laptop", true).await?;
    let after_done = w.now(&w.blog, &item).await?;

    expect_that!(preview.body["changed"], eq(false));
    expect_that!(preview.body["taken_back"][0]["key"], eq(&item["key"]));
    expect_that!(after_preview["turn"], not(eq(&Value::Null)));
    expect_that!(done.body["changed"], eq(true));
    expect_that!(done.body["taken_back"][0]["key"], eq(&item["key"]));
    expect_that!(texts(&done.body["heaps"], "/id"), is_empty());
    expect_that!(after_done["turn"], eq(&Value::Null));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn removing_an_agent_previews_then_takes_back_and_a_claim_brings_it_back_empty() -> Result<()> {
    let w = blog_of_the_laptop().await?;
    let item = w.send_in(&w.blog, "In the blog").await?;
    let default_item = w.send_in(&w.heap, "In the default").await?;

    let preview = w.remove_agent("laptop", false).await?;
    let listed_after_preview = w.agents().await?;
    let done = w.remove_agent("laptop", true).await?;
    let listed_after = w.agents().await?;
    let again = w.remove_agent("laptop", true).await?;
    let item_after = w.now(&w.blog, &item).await?;
    let claimed = w.claimed_key(Some("laptop")).await?;
    let back = w.agents().await?;

    expect_that!(preview.status, eq(StatusCode::OK));
    expect_that!(preview.body["changed"], eq(false));
    expect_that!(preview.body["taken_back"][0]["key"], eq(&item["key"]));
    expect_that!(listed_after_preview.as_array().map(Vec::len), some(eq(1)));
    expect_that!(done.body["changed"], eq(true));
    expect_that!(done.body["heaps"], eq(&json!([])));
    expect_that!(listed_after, eq(&json!([])));
    expect_that!(again.status, eq(StatusCode::NOT_FOUND));
    expect_that!(item_after["turn"], eq(&Value::Null));
    expect_that!(claimed, some(eq(key_of(&default_item))));
    expect_that!(back[0]["name"], eq(&json!("laptop")));
    expect_that!(back[0]["heaps"], eq(&json!([])));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn removing_an_agent_whose_heaps_are_in_the_default_set_takes_nothing_back() -> Result<()> {
    let w = world().await?;
    w.add_own(&w.heap, "laptop").await?;
    let item = w.send_in(&w.heap, "In the default").await?;

    let removed = w.remove_agent("laptop", false).await?;

    expect_that!(removed.body["changed"], eq(true));
    expect_that!(removed.body["taken_back"], eq(&json!([])));
    expect_that!(w.now(&w.heap, &item).await?["turn"], not(eq(&Value::Null)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_write_naming_a_removed_agent_brings_it_back() -> Result<()> {
    let w = blog_of_the_laptop().await?;
    w.remove_agent("laptop", false).await?;

    let added = w.add_own(&w.blog, "laptop").await?;

    expect_that!(added.body["changed"], eq(true));
    expect_that!(w.agents().await?.as_array().map(Vec::len), some(eq(1)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn taking_a_heap_out_for_a_removed_agent_is_not_found() -> Result<()> {
    let w = blog_of_the_laptop().await?;
    w.remove_agent("laptop", false).await?;

    let removed = w.remove_own(&w.blog, "laptop", false).await?;

    expect_that!(removed.status, eq(StatusCode::NOT_FOUND));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_unknown_agent_is_not_found_and_a_bad_name_is_refused() -> Result<()> {
    let w = world().await?;
    let h = w.new_heap("Blog").await?;

    let agent = w.remove_agent("nobody", false).await?;
    let own = w.remove_own(&h, "nobody", false).await?;
    let bad = w.add_own(&h, &"x".repeat(65)).await?;

    expect_that!(agent.status, eq(StatusCode::NOT_FOUND));
    expect_that!(own.status, eq(StatusCode::NOT_FOUND));
    expect_that!(field_refusal(&bad), eq(BAD_AGENT));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_heap_a_run_makes_joins_its_agents_own_heaps_when_it_has_some() -> Result<()> {
    let w = blog_of_the_laptop().await?;

    let made = w.heap_made_in_a_run(&w.blog, Some("laptop")).await?;

    let agents = w.agents().await?;
    expect_that!(
        texts(&agents[0]["heaps"], "/id"),
        unordered_elements_are![eq(&w.blog), eq(&made)]
    );
    expect_that!(texts(&w.default_heaps().await?, "/id"), elements_are![eq(&w.heap)]);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_heap_a_run_makes_joins_the_default_set_without_an_agent_or_own_heaps() -> Result<()> {
    for agent in [None, Some("laptop")] {
        let w = world().await?;

        let made = w.heap_made_in_a_run(&w.heap, agent).await?;

        expect_that!(
            texts(&w.default_heaps().await?, "/id"),
            unordered_elements_are![eq(&w.heap), eq(&made)]
        );
        for listed in w.agents().await?.as_array().into_iter().flatten() {
            expect_that!(listed["heaps"], eq(&json!([])));
        }
    }
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_own_heap_write_is_audited_with_the_agent_in_the_personal_team() -> Result<()> {
    let w = blog_of_the_laptop().await?;
    let user = w.app.user_id(&w.session).await?;
    w.remove_agent("laptop", true).await?;

    let added = w.app.audit_diffs(&user, "agent_heap_added").await?;
    let taken_out = w.app.audit_diffs(&user, "agent_heap_removed").await?;
    let removed = w.app.audit_diffs(&user, "agent_removed").await?;

    let of_the_laptop = |diffs: &[Value]| diffs.iter().filter(|diff| diff["agent"] == json!("laptop")).count();
    expect_that!(of_the_laptop(&added), eq(1));
    expect_that!(of_the_laptop(&taken_out), eq(1));
    expect_that!(removed, contains(eq(&json!({ "agent": "laptop" }))).times(eq(1)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_person_has_at_most_fifty_live_agents_and_naming_an_existing_one_still_works() -> Result<()> {
    // Arrange
    let w = world().await?;
    for n in 0..50 {
        w.add_own(&w.heap, &format!("host-{n}"))
            .await?
            .ensure(StatusCode::OK, "add")?;
    }

    // Act
    let new_by_add = w.add_own(&w.heap, "one-more").await?;
    let new_by_claim = w.claim_with(json!({ "agent": "one-more" })).await?;
    let existing_by_claim = w.claim_with(json!({ "agent": "host-0" })).await?;
    let without_name = w.claim_with(json!({})).await?;
    let removed = w.remove_agent("host-1", true).await?;
    let after_removing = w.claim_with(json!({ "agent": "one-more" })).await?;
    let revived = w.claim_with(json!({ "agent": "host-1" })).await?;

    // Assert
    expect_that!(refusal(&new_by_add), eq((StatusCode::CONFLICT, "too_many_agents")));
    expect_that!(refusal(&new_by_claim), eq((StatusCode::CONFLICT, "too_many_agents")));
    expect_that!(existing_by_claim.status.is_success(), eq(true));
    expect_that!(without_name.status.is_success(), eq(true));
    expect_that!(removed.status, eq(StatusCode::OK));
    expect_that!(after_removing.status.is_success(), eq(true));
    expect_that!(revived.status, eq(StatusCode::CONFLICT));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_agent_with_no_limited_run_has_no_last_limit() -> Result<()> {
    let w = world().await?;
    w.send_note("First").await?;
    w.claim_with(json!({ "agent": "laptop" })).await?;

    let agents = w.agents().await?;

    expect_that!(agents[0]["last_limit"], eq(&Value::Null));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_later_limited_run_of_an_agent_is_shown_and_another_agents_is_not() -> Result<()> {
    let w = world().await?;
    w.send_note("First").await?;
    w.limited_run(
        "laptop",
        json!({ "limit_resets_at": 1_000, "limit_window": "five_hour" }),
    )
    .await?;
    w.app.clock.advance(Duration::from_minutes(5));
    let second_at = w.app.services.now().as_millis();
    let key = w
        .limited_run(
            "laptop",
            json!({ "limit_resets_at": 2_000, "limit_window": " weekly " }),
        )
        .await?;
    w.app.clock.advance(Duration::from_minutes(5));
    w.limited_run("desk", json!({ "limit_resets_at": 3_000, "limit_window": "five_hour" }))
        .await?;

    let agents = w.agents().await?;

    // Agents come by name: desk, then laptop.
    expect_that!(agents[1]["name"], eq(&json!("laptop")));
    expect_that!(agents[1]["last_limit"]["at"], eq(&json!(second_at)));
    expect_that!(agents[1]["last_limit"]["resets_at"], eq(&json!(2_000)));
    expect_that!(agents[1]["last_limit"]["window"], eq(&json!("weekly")));
    expect_that!(agents[1]["last_limit"]["item"]["key"], eq(&json!(key)));
    expect_that!(agents[1]["last_limit"]["item"]["title"], eq(&json!("First")));
    expect_that!(agents[0]["last_limit"]["resets_at"], eq(&json!(3_000)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_limited_run_that_said_nothing_about_the_limit_shows_with_nulls() -> Result<()> {
    let w = limited(json!({})).await?;

    let agents = w.agents().await?;

    expect_that!(agents[0]["last_limit"]["resets_at"], eq(&Value::Null));
    expect_that!(agents[0]["last_limit"]["window"], eq(&Value::Null));
    expect_that!(agents[0]["last_limit"]["item"]["title"], eq(&json!("First")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_limit_fields_are_ignored_for_a_run_that_does_not_end_as_limited() -> Result<()> {
    let w = world().await?;
    w.send_note("First").await?;
    let run = w.run_of(Some("laptop")).await?;

    let body = json!({ "failure": "crashed", "limit_resets_at": 1_000, "limit_window": "five_hour" });
    let finished = w.finish(&run, body).await?;

    expect_that!(finished.status, eq(StatusCode::OK));
    expect_that!(w.agents().await?[0]["last_limit"], eq(&Value::Null));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_limit_whose_reset_is_ahead_holds_the_agent_and_says_until_when() -> Result<()> {
    // The clock starts at 13:00 in Berlin, the tests' timezone; the limit resets at 16:00.
    let w = limited_for_three_hours().await?;

    let held = w.agents().await?;
    w.app.clock.advance(Duration::from_hours(4));
    let after = w.agents().await?;

    expect_that!(held[0]["last_limit"]["held"], eq(&json!(true)));
    expect_that!(held[0]["last_limit"]["resets_label"], eq(&json!("16:00")));
    expect_that!(held[0]["last_limit"]["window_label"], eq(&json!("5-hour usage limit")));
    expect_that!(held[0]["last_limit"]["ago_label"], eq(&json!("today")));
    expect_that!(held[0]["last_limit"]["at_label"], eq(&json!("today at 13:00")));
    expect_not_held(&after, "after the reset");
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_limit_with_no_reset_time_does_not_hold_the_agent() -> Result<()> {
    let w = limited(json!({})).await?;

    let agents = w.agents().await?;

    expect_not_held(&agents, "without a reset time");
    expect_that!(agents[0]["last_limit"]["window_label"], eq(&json!("usage limit")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_claim_after_the_limited_run_ends_the_hold_before_the_reset() -> Result<()> {
    let w = limited_for_three_hours().await?;
    w.app.clock.advance(Duration::from_minutes(5));

    w.claimed_key(Some("laptop")).await?;
    let agents = w.agents().await?;

    expect_not_held(&agents, "after another claim");
    Ok(())
}
