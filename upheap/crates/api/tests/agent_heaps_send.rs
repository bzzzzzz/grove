//! Sending and preparing respect the agent heaps: a send outside the sender's set is refused unless it adds the heap,
//! a heap that prepares opens its turn only for an adder whose agent takes work from it, and taking a heap out or
//! losing access takes the holder's turns back.

mod common;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use common::{CSRF, TestResponse, TwoPeople, code, id_of, texts, two_people};
use domain::Duration;
use googletest::prelude::*;
use serde_json::{Value, json};

impl TwoPeople {
    /// The turn of Ada's item in `heap`.
    async fn turn_in(&self, heap: &str, key: &str) -> Result<Value> {
        Ok(self.app.get_item(&self.admin, heap, key).await?["turn"].clone())
    }

    async fn add(&self, session: &str, title: &str) -> Result<String> {
        self.add_in(session, &self.heap, title).await
    }

    async fn add_in(&self, session: &str, heap: &str, title: &str) -> Result<String> {
        self.app
            .new_item_key(session, heap, json!({ "title": title, "description": "Why" }))
            .await
    }

    async fn send(&self, session: &str, key: &str, body: Value) -> Result<TestResponse> {
        self.app.send_turn(session, &self.heap, key, body).await
    }

    async fn get(&self, session: &str, key: &str) -> Result<Value> {
        self.app.get_item(session, &self.heap, key).await
    }

    async fn claim(&self, session: &str) -> Result<String> {
        self.app.claimed(session, &self.heap).await
    }

    /// Adds an item and sends it, with the heap already among the sender's agent heaps.
    async fn add_sent(&self, session: &str, title: &str) -> Result<String> {
        let key = self.add(session, title).await?;
        self.send(session, &key, json!({ "reach": "one" }))
            .await?
            .ensure(StatusCode::CREATED, "send")?;
        Ok(key)
    }

    async fn run_call(&self, session: &str, run: &str, action: &str, body: Value) -> Result<TestResponse> {
        self.app
            .post(session, &format!("/api/v1/work/runs/{run}/{action}"), body)
            .await
    }

    /// Ada's agent hands a pull request over in `run`.
    async fn watch(&self, run: &str) -> Result<TestResponse> {
        let pull = json!({ "url": "https://github.com/acme/site/pull/12" });
        self.run_call(&self.admin, run, "watch", pull).await
    }

    /// Asks a question in `run`, on its item.
    async fn ask_in_run(&self, session: &str, run: &str, key: &str) -> Result<()> {
        self.app
            .send_in_run(
                session,
                run,
                Method::POST,
                &format!("{}/questions", self.app.item_path(&self.heap, key).await?),
                Some(json!({ "kind": "question", "text": "Which one?" })),
            )
            .await?
            .ensure(StatusCode::CREATED, "ask")?;
        Ok(())
    }

    /// In `run`, makes the item a task with a step, so the run can reach defined.
    async fn make_defined_in_run(&self, session: &str, run: &str, key: &str) -> Result<()> {
        let path = self.app.item_path(&self.heap, key).await?;
        let version = self.get(session, key).await?["version"].to_string();
        let headers = [CSRF, ("upheap-run", run), ("if-match", &version)];
        self.app
            .send_with(
                Method::PATCH,
                &path,
                Some(session),
                Some(json!({ "kind": "task" })),
                &headers,
            )
            .await?
            .ensure(StatusCode::OK, "to task")?;
        self.app
            .send_in_run(
                session,
                run,
                Method::POST,
                &format!("{path}/steps"),
                Some(json!({ "title": "Order the certs" })),
            )
            .await?
            .ensure(StatusCode::CREATED, "step")?;
        Ok(())
    }

    /// Adds the heap to the session's agent heaps.
    async fn accept(&self, session: &str) -> Result<()> {
        self.app
            .accept_heap(session, &self.heap)
            .await?
            .ensure(StatusCode::OK, "accept")?;
        Ok(())
    }

    async fn agent_heaps(&self, session: &str) -> Result<Vec<String>> {
        let got = self.app.read(session, "/api/v1/me/agent-heaps").await?;
        Ok(texts(&got["heaps"], "/id").into_iter().map(str::to_owned).collect())
    }

    async fn leave(&self, session: &str, take_back: bool) -> Result<TestResponse> {
        let url = format!(
            "{}/agent{}",
            self.app.heap_url(&self.heap).await?,
            if take_back { "?take_back=true" } else { "" }
        );
        self.app.delete(session, &url).await
    }

    /// The `why` of the turn_taken_back entries of the item `key` in `heap`, oldest first.
    async fn taken_back_whys(&self, heap: &str, key: &str) -> Result<Vec<String>> {
        let item = self.app.get_item(&self.admin, heap, key).await?;
        let taken = self.app.audit_diffs(id_of(&item), "turn_taken_back").await?;
        Ok(taken
            .iter()
            .map(|diff| diff["why"].as_str().unwrap_or_default().to_owned())
            .collect())
    }
}

#[gtest]
#[tokio::test]
async fn a_send_outside_the_set_is_refused_and_with_accept_heap_adds_the_heap() -> Result<()> {
    // Arrange
    let w = two_people().await?;
    let key = w.add(&w.admin, "Rotate the certs").await?;

    // Act
    let refused = w.send(&w.admin, &key, json!({ "reach": "one" })).await?;
    let after_refusal = w.get(&w.admin, &key).await?;
    let set_after_refusal = w.agent_heaps(&w.admin).await?;
    let accepted = w
        .send(&w.admin, &key, json!({ "reach": "one", "accept_heap": true }))
        .await?;
    let again = w.add(&w.admin, "Second").await?;
    let sent_again = w
        .send(&w.admin, &again, json!({ "reach": "one", "accept_heap": true }))
        .await?;
    let set = w.agent_heaps(&w.admin).await?;
    let entries = w
        .app
        .audit_diffs(&w.app.user_id(&w.admin).await?, "agent_heap_added")
        .await?;

    // Assert
    expect_that!(refused.status, eq(StatusCode::CONFLICT));
    expect_that!(code(&refused), some(eq("heap_not_agents")));
    expect_that!(after_refusal["turn"], eq(&Value::Null));
    expect_that!(set_after_refusal, is_empty());
    expect_that!(accepted.status, eq(StatusCode::CREATED));
    expect_that!(accepted.body["with_agent"], eq(true));
    expect_that!(sent_again.status, eq(StatusCode::CREATED));
    expect_that!(set, elements_are![eq(&w.heap)]);
    expect_that!(entries.len(), eq(1));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_send_in_a_heap_made_from_an_item_of_an_agent_heap_needs_no_accept() -> Result<()> {
    // Arrange: Ada's agent heaps hold the heap, and a heap is made from one of its notes.
    let w = two_people().await?;
    w.accept(&w.admin).await?;
    let note = w
        .app
        .new_item(&w.admin, &w.heap, json!({ "title": "A move", "description": "Why" }))
        .await?;
    let made_id = make_heap(&w, "Blog move", Some(&note["id"])).await?;
    let key = w.add_in(&w.admin, &made_id, "Write it").await?;

    // Act
    let sent = w
        .app
        .send_turn(&w.admin, &made_id, &key, json!({ "reach": "one" }))
        .await?;
    let set = w.agent_heaps(&w.admin).await?;

    // Assert: a heap made by hand, outside a run, doesn't join the set.
    expect_that!(sent.status, eq(StatusCode::CREATED));
    expect_that!(set, elements_are![eq(&w.heap)]);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_heap_a_run_makes_from_its_item_joins_the_persons_agent_heaps_and_stays_when_the_origin_heap_leaves()
-> Result<()> {
    // Arrange: Ada's run holds a note of the heap in her set.
    let w = two_people().await?;
    w.accept(&w.admin).await?;
    let note = w.add_sent(&w.admin, "A move").await?;
    let note_id = w.get(&w.admin, &note).await?["id"].clone();
    let run = w.claim(&w.admin).await?;

    // Act: the run makes a heap from its note, then Ada takes the note's heap out.
    let made = w
        .app
        .send_in_run(
            &w.admin,
            &run,
            Method::POST,
            &format!("{}/heaps", w.app.team_url(&w.team).await?),
            Some(json!({ "name": "Blog move", "context": "A move.", "origin_id": note_id })),
        )
        .await?;
    let made_id = made.body["id"].as_str().context("made heap id")?.to_owned();
    let set = w.agent_heaps(&w.admin).await?;
    let entries = w
        .app
        .audit_diffs(&w.app.user_id(&w.admin).await?, "agent_heap_added")
        .await?;
    let left = w.leave(&w.admin, true).await?;
    let set_after_leaving = w.agent_heaps(&w.admin).await?;

    // Assert
    expect_that!(made.status, eq(StatusCode::CREATED));
    expect_that!(set, unordered_elements_are![eq(&w.heap), eq(&made_id)]);
    expect_that!(
        entries
            .iter()
            .filter(|diff| diff["heap_id"]["after"] == json!(made_id))
            .count(),
        eq(1)
    );
    expect_that!(left.body["changed"], eq(true));
    expect_that!(set_after_leaving, elements_are![eq(&made_id)]);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_item_added_with_a_send_outside_the_set_is_refused_and_not_added() -> Result<()> {
    // Arrange
    let w = two_people().await?;
    let before = w.app.count_rows("items").await?;

    // Act
    let refused = w
        .app
        .create_item(
            &w.admin,
            &w.heap,
            json!({ "title": "Rotate the certs", "send": { "reach": "one" } }),
        )
        .await?;
    let after_refusal = w.app.count_rows("items").await?;
    let accepted = w
        .app
        .create_item(
            &w.admin,
            &w.heap,
            json!({ "title": "Rotate the certs", "send": { "reach": "one", "accept_heap": true } }),
        )
        .await?;

    // Assert
    expect_that!(refused.status, eq(StatusCode::CONFLICT));
    expect_that!(code(&refused), some(eq("heap_not_agents")));
    expect_that!(after_refusal, eq(before));
    expect_that!(accepted.status, eq(StatusCode::CREATED));
    expect_that!(accepted.body["with_agent"], eq(true));
    expect_that!(w.agent_heaps(&w.admin).await?, elements_are![eq(&w.heap)]);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_heap_that_prepares_opens_the_turn_only_for_an_adder_whose_agent_takes_work_from_it() -> Result<()> {
    // Arrange: Ada's agent takes work from the heap, Bob's doesn't.
    let w = two_people().await?;
    w.accept(&w.admin).await?;
    w.app
        .set_prepare(&w.admin, &w.heap, true)
        .await?
        .ensure(StatusCode::OK, "prepare")?;

    // Act
    let by_ada = w
        .app
        .create_item(&w.admin, &w.heap, json!({ "title": "Ada's", "description": "Why" }))
        .await?;
    let by_bob = w
        .app
        .create_item(&w.member, &w.heap, json!({ "title": "Bob's", "description": "Why" }))
        .await?;
    let key = by_bob.body["key"].as_str().context("key")?;
    let read = w.get(&w.member, key).await?;

    // Assert
    expect_that!(by_ada.body["with_agent"], eq(true));
    expect_that!(by_ada.body["turn"]["source"], eq(&json!("prepare")));
    expect_that!(by_ada.body.get("not_sent"), none());
    expect_that!(by_bob.status, eq(StatusCode::CREATED));
    expect_that!(by_bob.body["with_agent"], eq(false));
    expect_that!(by_bob.body["not_sent"], eq(&json!("heap_not_agents")));
    expect_that!(read.get("not_sent"), none());
    Ok(())
}

#[gtest]
#[tokio::test]
async fn changes_asked_by_someone_outside_the_set_are_refused_and_with_accept_heap_go_to_them() -> Result<()> {
    // Arrange: Ada's agent brings an item to a stable state; Bob asks for changes.
    let w = two_people().await?;
    w.accept(&w.admin).await?;
    let key = w.add_sent(&w.admin, "Rotate the certs").await?;
    let run = w.claim(&w.admin).await?;
    w.run_call(&w.admin, &run, "reached", json!({ "result": "Added the context" }))
        .await?
        .ensure(StatusCode::OK, "reached")?;
    let path = format!("{}/turn/redo", w.app.item_path(&w.heap, &key).await?);

    // Act
    let refused = w.app.post(&w.member, &path, json!({ "line": "Redo it" })).await?;
    let accepted = w
        .app
        .post(&w.member, &path, json!({ "line": "Redo it", "accept_heap": true }))
        .await?;

    // Assert
    expect_that!(refused.status, eq(StatusCode::CONFLICT));
    expect_that!(code(&refused), some(eq("heap_not_agents")));
    expect_that!(accepted.status, eq(StatusCode::CREATED));
    expect_that!(
        accepted.body["turn"]["opened_by"]["id"],
        eq(&json!(w.app.user_id(&w.member).await?))
    );
    expect_that!(w.agent_heaps(&w.member).await?, elements_are![eq(&w.heap)]);
    Ok(())
}

/// Ada's agent holds A (asked a question in a finished run) and B (a live run) in the heap.
async fn holding_two(w: &TwoPeople) -> Result<(String, String, String)> {
    w.accept(&w.admin).await?;
    let a = w.add_sent(&w.admin, "Asked").await?;
    let run_a = w.claim(&w.admin).await?;
    w.ask_in_run(&w.admin, &run_a, &a).await?;
    w.run_call(&w.admin, &run_a, "finish", json!({}))
        .await?
        .ensure(StatusCode::OK, "finish")?;
    let b = w.add_sent(&w.admin, "Running").await?;
    let run_b = w.claim(&w.admin).await?;
    Ok((a, b, run_b))
}

#[gtest]
#[tokio::test]
async fn taking_a_heap_out_previews_then_takes_back_and_lets_the_running_turn_finish() -> Result<()> {
    // Arrange
    let w = two_people().await?;
    let (a, b, _) = holding_two(&w).await?;

    // Act
    let preview = w.leave(&w.admin, false).await?;
    let after_preview = (
        w.get(&w.admin, &a).await?,
        w.get(&w.admin, &b).await?,
        w.agent_heaps(&w.admin).await?,
    );
    let done = w.leave(&w.admin, true).await?;
    let (item_a, item_b) = (w.get(&w.admin, &a).await?, w.get(&w.admin, &b).await?);

    // Assert
    expect_that!(preview.status, eq(StatusCode::OK));
    expect_that!(preview.body["changed"], eq(false));
    expect_that!(preview.body["taken_back"][0]["key"], eq(&json!(a)));
    expect_that!(preview.body["taken_back"][0]["title"], eq(&json!("Asked")));
    expect_that!(preview.body["finishing"][0]["key"], eq(&json!(b)));
    expect_that!(preview.body["finishing"][0]["heap_slug"].as_str(), some(not(eq(""))));
    expect_that!(after_preview.0["turn"], not(eq(&Value::Null)));
    expect_that!(after_preview.1["turn"], not(eq(&Value::Null)));
    expect_that!(after_preview.2, elements_are![eq(&w.heap)]);
    expect_that!(done.body["changed"], eq(true));
    expect_that!(done.body["heaps"], eq(&json!([])));
    expect_that!(done.body["taken_back"][0]["key"], eq(&json!(a)));
    expect_that!(done.body["finishing"][0]["key"], eq(&json!(b)));
    expect_that!(item_a["turn"], eq(&Value::Null));
    expect_that!(item_a["questions"][0]["state"], eq(&json!("withdrawn")));
    expect_that!(item_b["turn"], not(eq(&Value::Null)));
    expect_that!(
        w.taken_back_whys(&w.heap, &a).await?,
        elements_are![eq("agent_heap_removed")]
    );
    Ok(())
}

/// Ada's agent heaps hold the heap, a heap is made from one of its notes, and Ada holds a queued turn on an item in
/// the made heap. Returns the made heap's ID and the item's key.
async fn holding_in_a_made_heap(w: &TwoPeople) -> Result<(String, String)> {
    let (_, made_id, key) = holding_below_a_note(w).await?;
    Ok((made_id, key))
}

/// As [`holding_in_a_made_heap`], and returns the note's key too.
async fn holding_below_a_note(w: &TwoPeople) -> Result<(String, String, String)> {
    w.accept(&w.admin).await?;
    let note = w
        .app
        .new_item(&w.admin, &w.heap, json!({ "title": "A move", "description": "Why" }))
        .await?;
    let made_id = make_heap(w, "Blog move", Some(&note["id"])).await?;
    let key = add_sent_in(w, &made_id, "Write it").await?;
    Ok((note["key"].as_str().context("note key")?.to_owned(), made_id, key))
}

/// Ada holds a queued turn on an item in a heap made from a note of `made_id`. Returns the new heap's ID and the item's
/// key.
async fn holding_in_a_nested_heap(w: &TwoPeople, made_id: &str) -> Result<(String, String)> {
    let note = w
        .app
        .new_item(&w.admin, made_id, json!({ "title": "Images", "description": "Why" }))
        .await?;
    let nested_id = make_heap(w, "Image move", Some(&note["id"])).await?;
    let key = add_sent_in(w, &nested_id, "Resize them").await?;
    Ok((nested_id, key))
}

/// Makes a heap in the team, from the item `origin` when given, and returns its ID.
async fn make_heap(w: &TwoPeople, name: &str, origin: Option<&Value>) -> Result<String> {
    let mut body = json!({ "name": name });
    if let Some(origin) = origin {
        body["origin_id"] = origin.clone();
    }
    w.app.new_heap(&w.admin, &w.team, body).await
}

/// Adds an item to `heap` as Ada and sends it to her agent. Returns its key.
async fn add_sent_in(w: &TwoPeople, heap: &str, title: &str) -> Result<String> {
    let key = w.add_in(&w.admin, heap, title).await?;
    w.app
        .send_turn(&w.admin, heap, &key, json!({ "reach": "one" }))
        .await?
        .ensure(StatusCode::CREATED, "send")?;
    Ok(key)
}

#[gtest]
#[tokio::test]
async fn taking_out_a_heap_takes_back_turns_in_a_heap_made_from_it_that_the_set_reached_only_through_it() -> Result<()>
{
    // Arrange
    let w = two_people().await?;
    let (made_id, key) = holding_in_a_made_heap(&w).await?;

    // Act
    let preview = w.leave(&w.admin, false).await?;
    let after_preview = w.turn_in(&made_id, &key).await?;
    let done = w.leave(&w.admin, true).await?;
    let after = w.turn_in(&made_id, &key).await?;

    // Assert
    expect_that!(preview.body["changed"], eq(false));
    expect_that!(preview.body["taken_back"][0]["key"], eq(&json!(key)));
    expect_that!(after_preview, not(eq(&Value::Null)));
    expect_that!(done.body["changed"], eq(true));
    expect_that!(done.body["taken_back"][0]["key"], eq(&json!(key)));
    expect_that!(after, eq(&Value::Null));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_turn_in_a_made_heap_that_is_itself_in_the_set_stays_open_when_its_origin_heap_is_taken_out() -> Result<()> {
    // Arrange
    let w = two_people().await?;
    let (made_id, key) = holding_in_a_made_heap(&w).await?;
    w.app
        .accept_heap(&w.admin, &made_id)
        .await?
        .ensure(StatusCode::OK, "accept")?;

    // Act
    let done = w.leave(&w.admin, false).await?;
    let after = w.turn_in(&made_id, &key).await?;

    // Assert
    expect_that!(done.body["changed"], eq(true));
    expect_that!(done.body["taken_back"], eq(&json!([])));
    expect_that!(after, not(eq(&Value::Null)));
    Ok(())
}

/// The keys the queue holds for `session`, with no heaps named: all their agent heaps.
async fn queue_keys(w: &TwoPeople, session: &str) -> Result<Vec<String>> {
    let queue = w.app.read(session, "/api/v1/work/queue").await?;
    Ok(texts(&queue["items"], "/item/key")
        .into_iter()
        .map(str::to_owned)
        .collect())
}

#[gtest]
#[tokio::test]
async fn a_heap_made_from_an_archived_agent_heap_is_outside_the_set_for_the_queue_and_for_a_send() -> Result<()> {
    // Arrange: Ada holds a queued turn in a heap made from a note of her agent heap; then her agent heap is archived.
    let w = two_people().await?;
    let (made_id, key) = holding_in_a_made_heap(&w).await?;
    let queue_before = queue_keys(&w, &w.admin).await?;
    let other_key = w.add_in(&w.admin, &made_id, "Publish it").await?;
    w.app.set_heap_archived(&w.heap, true).await?;

    // Act
    let queue_after = queue_keys(&w, &w.admin).await?;
    let refused = w
        .app
        .send_turn(&w.admin, &made_id, &other_key, json!({ "reach": "one" }))
        .await?;
    let accepted = w
        .app
        .send_turn(
            &w.admin,
            &made_id,
            &other_key,
            json!({ "reach": "one", "accept_heap": true }),
        )
        .await?;
    let queue_accepted = queue_keys(&w, &w.admin).await?;

    // Assert: the made heap gives work again once it is itself in the set.
    expect_that!(queue_before, elements_are![eq(&key)]);
    expect_that!(queue_after, is_empty());
    expect_that!(refused.status, eq(StatusCode::CONFLICT));
    expect_that!(code(&refused), some(eq("heap_not_agents")));
    expect_that!(accepted.status, eq(StatusCode::CREATED));
    expect_that!(
        w.agent_heaps(&w.admin).await?,
        unordered_elements_are![eq(&w.heap), eq(&made_id)]
    );
    expect_that!(queue_accepted, unordered_elements_are![eq(&key), eq(&other_key)]);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_run_in_a_heap_made_from_an_agent_heap_archived_meanwhile_has_its_turn_taken_back_at_its_end() -> Result<()> {
    // Arrange: Ada's run works on an item of a heap made from her agent heap, and her agent heap is archived.
    let w = two_people().await?;
    let (made_id, key) = holding_in_a_made_heap(&w).await?;
    let run = w.claim(&w.admin).await?;
    w.app.set_heap_archived(&w.heap, true).await?;
    let path = w.app.item_path(&made_id, &key).await?;
    w.app
        .send_in_run(
            &w.admin,
            &run,
            Method::POST,
            &format!("{path}/questions"),
            Some(json!({ "kind": "question", "text": "Which one?" })),
        )
        .await?
        .ensure(StatusCode::CREATED, "ask")?;

    // Act
    let finished = w.run_call(&w.admin, &run, "finish", json!({})).await?;
    let item = w.app.get(&w.admin, &path).await?.body;

    // Assert
    expect_that!(finished.status, eq(StatusCode::OK));
    expect_that!(item["turn"], eq(&Value::Null));
    expect_that!(
        w.taken_back_whys(&made_id, &key).await?,
        elements_are![eq("agent_heap_removed")]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn taking_out_an_archived_agent_heap_takes_back_the_turns_in_the_heaps_made_from_it() -> Result<()> {
    // Arrange: the agent heap no longer counts once archived, but the turns held below it are still given back.
    let w = two_people().await?;
    let (made_id, key) = holding_in_a_made_heap(&w).await?;
    w.app.set_heap_archived(&w.heap, true).await?;

    // Act
    let preview = w.leave(&w.admin, false).await?;
    let done = w.leave(&w.admin, true).await?;
    let after = w.turn_in(&made_id, &key).await?;

    // Assert
    expect_that!(preview.body["changed"], eq(false));
    expect_that!(preview.body["taken_back"][0]["key"], eq(&json!(key)));
    expect_that!(done.body["changed"], eq(true));
    expect_that!(after, eq(&Value::Null));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_heap_with_nothing_held_is_taken_out_at_once() -> Result<()> {
    // Arrange
    let w = two_people().await?;
    w.accept(&w.admin).await?;

    // Act
    let done = w.leave(&w.admin, false).await?;

    // Assert
    expect_that!(done.body["changed"], eq(true));
    expect_that!(done.body["taken_back"], eq(&json!([])));
    expect_that!(done.body["finishing"], eq(&json!([])));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_running_turn_is_taken_back_when_its_run_finishes_as_asked() -> Result<()> {
    // Arrange
    let w = two_people().await?;
    let (_, b, run_b) = holding_two(&w).await?;
    w.leave(&w.admin, true).await?;
    w.ask_in_run(&w.admin, &run_b, &b).await?;

    // Act
    let finished = w.run_call(&w.admin, &run_b, "finish", json!({})).await?;
    let item = w.get(&w.admin, &b).await?;

    // Assert
    expect_that!(finished.status, eq(StatusCode::OK));
    expect_that!(item["turn"], eq(&Value::Null));
    expect_that!(
        w.taken_back_whys(&w.heap, &b).await?,
        elements_are![eq("agent_heap_removed")]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_run_in_a_taken_out_heap_that_reaches_ends_the_turn_and_opens_no_next_stage() -> Result<()> {
    // Arrange: sent all the way, the run is claimed, then the heap is taken out.
    let w = two_people().await?;
    w.accept(&w.admin).await?;
    let key = w.add(&w.admin, "Rotate the certs").await?;
    w.send(&w.admin, &key, json!({ "reach": "all_the_way" }))
        .await?
        .ensure(StatusCode::CREATED, "send")?;
    let run = w.claim(&w.admin).await?;
    leave_while_running(&w, &key).await?;
    w.make_defined_in_run(&w.admin, &run, &key).await?;

    // Act
    let reached = w
        .run_call(
            &w.admin,
            &run,
            "reached",
            json!({ "result": "Defined it", "stage": "defined" }),
        )
        .await?;
    let item = w.get(&w.admin, &key).await?;

    // Assert
    expect_that!(reached.status, eq(StatusCode::OK), "reached: {}", reached.body);
    expect_that!(item["turn"], eq(&Value::Null));
    expect_that!(item["agent_state"], eq(&json!("none")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_run_in_a_taken_out_heap_that_watches_has_its_turn_taken_back() -> Result<()> {
    // Arrange
    let w = two_people().await?;
    w.accept(&w.admin).await?;
    let key = w.add_sent(&w.admin, "Rotate the certs").await?;
    let run = w.claim(&w.admin).await?;
    w.leave(&w.admin, true).await?;

    // Act
    let watched = w.watch(&run).await?;
    let item = w.get(&w.admin, &key).await?;

    // Assert
    expect_that!(watched.status, eq(StatusCode::OK));
    expect_that!(item["turn"], eq(&Value::Null));
    expect_that!(
        w.taken_back_whys(&w.heap, &key).await?,
        elements_are![eq("agent_heap_removed")]
    );
    Ok(())
}

/// Takes the heap out while a run works on `key`, which it finishes.
async fn leave_while_running(w: &TwoPeople, key: &str) -> Result<()> {
    let left = w.leave(&w.admin, true).await?;
    anyhow::ensure!(
        left.body["finishing"][0]["key"] == json!(key),
        "not finishing: {}",
        left.body
    );
    Ok(())
}

/// Ada's agent asks a question in a live run on an item, then the heap is taken out while the run is live. Returns the
/// item's key.
async fn running_when_taken_out(w: &TwoPeople) -> Result<String> {
    w.accept(&w.admin).await?;
    let key = w.add_sent(&w.admin, "Rotate the certs").await?;
    let run = w.claim(&w.admin).await?;
    w.ask_in_run(&w.admin, &run, &key).await?;
    leave_while_running(w, &key).await?;
    Ok(key)
}

/// A claim over every agent heap of `session`, which may find no work.
async fn claim_any(w: &TwoPeople, session: &str) -> Result<TestResponse> {
    w.app.post(session, "/api/v1/work/runs", json!({})).await
}

#[gtest]
#[tokio::test]
async fn a_run_that_lapses_after_its_heap_was_taken_out_has_its_turn_taken_back_on_the_holders_next_claim() -> Result<()>
{
    // Arrange
    let w = two_people().await?;
    let key = running_when_taken_out(&w).await?;
    w.app.clock.advance(Duration::from_minutes(31));

    // Act
    let claimed = claim_any(&w, &w.admin).await?;
    let item = w.get(&w.admin, &key).await?;

    // Assert
    expect_that!(claimed.status, eq(StatusCode::OK), "claim: {}", claimed.body);
    expect_that!(item["turn"], eq(&Value::Null));
    expect_that!(item["questions"][0]["state"], eq(&json!("withdrawn")));
    expect_that!(
        w.taken_back_whys(&w.heap, &key).await?,
        elements_are![eq("agent_heap_removed")]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_run_that_lapses_after_its_heap_was_taken_out_has_its_turn_taken_back_when_another_claim_writes_the_lapse()
-> Result<()> {
    // Arrange
    let w = two_people().await?;
    let key = running_when_taken_out(&w).await?;
    w.accept(&w.member).await?;
    w.app.clock.advance(Duration::from_minutes(31));

    // Act
    let claimed = claim_any(&w, &w.member).await?;
    let item = w.get(&w.admin, &key).await?;

    // Assert
    expect_that!(claimed.status, eq(StatusCode::OK), "claim: {}", claimed.body);
    expect_that!(item["turn"], eq(&Value::Null));
    expect_that!(item["questions"][0]["state"], eq(&json!("withdrawn")));
    expect_that!(
        w.taken_back_whys(&w.heap, &key).await?,
        elements_are![eq("agent_heap_removed")]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn retrying_a_turn_stuck_by_a_lapse_after_its_heap_was_taken_out_takes_it_back() -> Result<()> {
    // Arrange: two runs fail, the third is live when the heap is taken out, then lapses, so the turn is stuck.
    let w = two_people().await?;
    w.accept(&w.admin).await?;
    let key = w.add_sent(&w.admin, "Rotate the certs").await?;
    for _ in 0..2 {
        let run = w.claim(&w.admin).await?;
        w.run_call(&w.admin, &run, "finish", json!({}))
            .await?
            .ensure(StatusCode::OK, "finish")?;
    }
    w.claim(&w.admin).await?;
    w.leave(&w.admin, true).await?;
    w.app.clock.advance(Duration::from_minutes(31));

    // Act
    let retried = w
        .app
        .post_empty(
            &w.admin,
            &format!("{}/turn/retry", w.app.item_path(&w.heap, &key).await?),
        )
        .await?;

    // Assert
    expect_that!(retried.status, eq(StatusCode::OK), "retry: {}", retried.body);
    expect_that!(retried.body["turn"], eq(&Value::Null));
    expect_that!(
        w.taken_back_whys(&w.heap, &key).await?,
        elements_are![eq("agent_heap_removed")]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_live_run_in_a_taken_out_heap_keeps_its_turn_through_the_holders_claim() -> Result<()> {
    // Arrange
    let w = two_people().await?;
    let key = running_when_taken_out(&w).await?;
    w.app.clock.advance(Duration::from_minutes(29));

    // Act
    let claimed = claim_any(&w, &w.admin).await?;
    let item = w.get(&w.admin, &key).await?;

    // Assert
    expect_that!(claimed.status, eq(StatusCode::OK), "claim: {}", claimed.body);
    expect_that!(item["turn"], not(eq(&Value::Null)));
    expect_that!(w.taken_back_whys(&w.heap, &key).await?, is_empty());
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_run_that_lapses_in_an_agent_heap_leaves_its_turn_open() -> Result<()> {
    // Arrange
    let w = two_people().await?;
    w.accept(&w.admin).await?;
    let key = w.add_sent(&w.admin, "Rotate the certs").await?;
    let first = w.claim(&w.admin).await?;
    w.app.clock.advance(Duration::from_minutes(31));

    // Act
    let second = w.claim(&w.admin).await?;
    let item = w.get(&w.admin, &key).await?;

    // Assert
    expect_that!(second, not(eq(&first)));
    expect_that!(item["turn"], not(eq(&Value::Null)));
    expect_that!(w.taken_back_whys(&w.heap, &key).await?, is_empty());
    Ok(())
}

/// Moves the note `key` from the heap to `target`, as `session`.
async fn move_note(w: &TwoPeople, session: &str, key: &str, target: &str) -> Result<()> {
    let path = w.app.item_path(&w.heap, key).await?;
    let version = w.get(session, key).await?["version"].clone();
    let body = json!({ "heap_id": target });
    w.app
        .send_at(Method::POST, session, &format!("{path}/move"), &version, Some(body))
        .await?
        .ensure(StatusCode::OK, "move")?;
    Ok(())
}

#[gtest]
#[tokio::test]
async fn moving_a_note_out_of_the_set_takes_back_the_turns_in_the_heaps_made_from_it_and_below() -> Result<()> {
    // Arrange: Ada holds a turn in a heap made from the note and one in a heap made from a note of that heap. Bob, not
    // the holder, moves the note to a heap outside Ada's set.
    let w = two_people().await?;
    let (note, made_id, key) = holding_below_a_note(&w).await?;
    let (nested_id, nested_key) = holding_in_a_nested_heap(&w, &made_id).await?;
    let elsewhere = make_heap(&w, "Elsewhere", None).await?;

    // Act
    move_note(&w, &w.member, &note, &elsewhere).await?;

    // Assert
    expect_that!(w.turn_in(&made_id, &key).await?, eq(&Value::Null));
    expect_that!(w.turn_in(&nested_id, &nested_key).await?, eq(&Value::Null));
    expect_that!(
        w.taken_back_whys(&made_id, &key).await?,
        elements_are![eq("agent_heap_removed")]
    );
    expect_that!(
        w.taken_back_whys(&nested_id, &nested_key).await?,
        elements_are![eq("agent_heap_removed")]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_turn_in_a_made_heap_stays_when_the_note_moves_to_another_heap_of_the_set() -> Result<()> {
    // Arrange
    let w = two_people().await?;
    let (note, made_id, key) = holding_below_a_note(&w).await?;
    let other = make_heap(&w, "Other", None).await?;
    w.app
        .accept_heap(&w.admin, &other)
        .await?
        .ensure(StatusCode::OK, "accept")?;

    // Act
    move_note(&w, &w.admin, &note, &other).await?;

    // Assert
    expect_that!(w.turn_in(&made_id, &key).await?, not(eq(&Value::Null)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_turn_in_a_made_heap_that_is_itself_in_the_set_stays_when_the_note_moves_out() -> Result<()> {
    // Arrange
    let w = two_people().await?;
    let (note, made_id, key) = holding_below_a_note(&w).await?;
    w.app
        .accept_heap(&w.admin, &made_id)
        .await?
        .ensure(StatusCode::OK, "accept")?;
    let elsewhere = make_heap(&w, "Elsewhere", None).await?;

    // Act
    move_note(&w, &w.admin, &note, &elsewhere).await?;

    // Assert
    expect_that!(w.turn_in(&made_id, &key).await?, not(eq(&Value::Null)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_running_turn_in_a_made_heap_finishes_and_is_taken_back_when_its_run_ends() -> Result<()> {
    // Arrange
    let w = two_people().await?;
    let (note, made_id, key) = holding_below_a_note(&w).await?;
    // The claim reaches the made heap through the note's heap, and the made heap's item is the only one queued.
    let run = w.claim(&w.admin).await?;
    let elsewhere = make_heap(&w, "Elsewhere", None).await?;

    // Act
    move_note(&w, &w.admin, &note, &elsewhere).await?;
    let during = w.turn_in(&made_id, &key).await?;
    let watched = w.watch(&run).await?;

    // Assert
    expect_that!(during, not(eq(&Value::Null)));
    expect_that!(watched.status, eq(StatusCode::OK));
    expect_that!(w.turn_in(&made_id, &key).await?, eq(&Value::Null));
    expect_that!(
        w.taken_back_whys(&made_id, &key).await?,
        elements_are![eq("agent_heap_removed")]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn archiving_a_heap_takes_back_the_turns_in_the_heaps_made_from_its_items_and_below() -> Result<()> {
    // Arrange: Ada's set reaches the made heap, and one made from a note of it, only through the first heap.
    let w = two_people().await?;
    let (_, made_id, key) = holding_below_a_note(&w).await?;
    let (nested_id, nested_key) = holding_in_a_nested_heap(&w, &made_id).await?;

    // Act
    w.app.archive_heap(&w.admin, &w.heap).await?;

    // Assert
    expect_that!(w.turn_in(&made_id, &key).await?, eq(&Value::Null));
    expect_that!(w.turn_in(&nested_id, &nested_key).await?, eq(&Value::Null));
    expect_that!(
        w.taken_back_whys(&made_id, &key).await?,
        elements_are![eq("agent_heap_removed")]
    );
    expect_that!(
        w.taken_back_whys(&nested_id, &nested_key).await?,
        elements_are![eq("agent_heap_removed")]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_turn_in_a_made_heap_that_is_itself_in_the_set_stays_when_the_heap_above_is_archived() -> Result<()> {
    // Arrange
    let w = two_people().await?;
    let (_, made_id, key) = holding_below_a_note(&w).await?;
    w.app
        .accept_heap(&w.admin, &made_id)
        .await?
        .ensure(StatusCode::OK, "accept")?;

    // Act
    w.app.archive_heap(&w.admin, &w.heap).await?;

    // Assert
    expect_that!(w.turn_in(&made_id, &key).await?, not(eq(&Value::Null)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_running_turn_in_a_made_heap_finishes_when_the_heap_above_is_archived() -> Result<()> {
    // Arrange
    let w = two_people().await?;
    let (_, made_id, key) = holding_below_a_note(&w).await?;
    // The claim reaches the made heap through the note's heap, and the made heap's item is the only one queued.
    let run = w.claim(&w.admin).await?;

    // Act
    w.app.archive_heap(&w.admin, &w.heap).await?;
    let during = w.turn_in(&made_id, &key).await?;
    let watched = w.watch(&run).await?;

    // Assert
    expect_that!(during, not(eq(&Value::Null)));
    expect_that!(watched.status, eq(StatusCode::OK));
    expect_that!(w.turn_in(&made_id, &key).await?, eq(&Value::Null));
    expect_that!(
        w.taken_back_whys(&made_id, &key).await?,
        elements_are![eq("agent_heap_removed")]
    );
    Ok(())
}
