//! Blockers: picking the item a blocked item waits for, the checks on it, and inherited priority.

mod common;

use anyhow::{Context, Result};
use axum::http::StatusCode;
use common::{TestResponse, World, refusal, world};
use googletest::prelude::*;
use serde_json::{Value, json};

fn id(item: &Value) -> Result<&str> {
    item["id"].as_str().context("item has no id")
}

impl World {
    async fn titled(&self, title: &str) -> Result<Value> {
        self.new_item(json!({ "title": title })).await
    }

    /// `item` as it is now.
    async fn now(&self, item: &Value) -> Result<Value> {
        self.app.read(&self.session, &self.app.item_url(id(item)?).await?).await
    }

    /// The history of `item`, newest first.
    async fn history(&self, item: &Value) -> Result<Value> {
        self.app.history(&self.session, &self.heap, id(item)?).await
    }

    /// Sends a `PATCH` for `item` at the version it has there.
    async fn patch(&self, item: &Value, body: Value) -> Result<TestResponse> {
        self.app
            .patch(
                &self.session,
                &self.app.item_url(id(item)?).await?,
                &item["version"],
                body,
            )
            .await
    }

    /// Blocks `item` on `blocker` and returns the saved item.
    async fn block(&self, item: &Value, blocker: &Value) -> Result<Value> {
        let blocked = json!({ "state": "blocked", "blocked_by_item_id": id(blocker)? });
        Ok(self.patch(item, blocked).await?.ensure(StatusCode::OK, "block")?.body)
    }

    /// Adds an item called `title` that waits for `blocker`.
    async fn waiting_for(&self, title: &str, blocker: &Value) -> Result<Value> {
        self.block(&self.titled(title).await?, blocker).await
    }

    /// Closes `item` as won't do.
    async fn give_up(&self, item: &Value) -> Result<TestResponse> {
        self.patch(item, json!({ "state": "wont_do" })).await
    }

    /// The list with blocked items shown, which are hidden by default.
    async fn ranked(&self) -> Result<Value> {
        self.app.items(&self.session, &self.heap, "?blocked=shown").await
    }
}

/// Ada with an item called `blocker` and one called `item` that waits for it. Returns the two after the world.
async fn blocked(blocker: &str, item: &str) -> Result<(World, Value, Value)> {
    let w = world().await?;
    let blocker = w.titled(blocker).await?;
    let item = w.waiting_for(item, &blocker).await?;
    Ok((w, blocker, item))
}

#[gtest]
#[tokio::test]
async fn a_blocker_takes_on_the_priority_of_what_it_blocks() -> Result<()> {
    // Arrange
    let w = world().await?;
    w.titled("Tidy docs").await?;
    let blocker = w.titled("Upgrade database").await?;
    let urgent = w
        .app
        .new_item(
            &w.session,
            &w.heap,
            json!({ "title": "Ship release", "due": { "date": "2020-01-01", "firm": true } }),
        )
        .await?;

    // Act
    let blocked = w.block(&urgent, &blocker).await?;
    let list = w.ranked().await?;

    // Assert
    expect_that!(blocked["state"], eq(&json!("blocked")));
    expect_that!(
        blocked["blocked_by"],
        eq(
            &json!({ "id": id(&blocker)?, "key": blocker["key"], "title": "Upgrade database", "kind": "note", "state": "open" })
        )
    );
    expect_that!(list["ranked"][0]["item"]["title"], eq(&json!("Upgrade database")));
    expect_that!(list["ranked"][0]["contributors"][0]["factor"], eq(&json!("blocks")));
    expect_that!(
        list["ranked"][0]["contributors"][0]["label"],
        eq(&json!("Blocks “Ship release”"))
    );
    expect_that!(
        list["blocked"][0]["item"]["blocked_by"]["title"],
        eq(&json!("Upgrade database"))
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_block_that_would_close_a_cycle_is_refused() -> Result<()> {
    // Arrange: c waits for b, which waits for a.
    let w = world().await?;
    let a = w.titled("A").await?;
    let b = w.titled("B").await?;
    let c = w.titled("C").await?;
    w.block(&b, &a).await?;
    w.block(&c, &b).await?;

    // Act
    let around = w
        .patch(&a, json!({ "state": "blocked", "blocked_by_item_id": id(&c)? }))
        .await?;
    let itself = w
        .patch(&a, json!({ "state": "blocked", "blocked_by_item_id": id(&a)? }))
        .await?;
    let unchanged = w.app.read(&w.session, &w.app.item_url(id(&a)?).await?).await?;

    // Assert
    expect_that!(around.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(around.body["code"], eq(&json!("blocking_cycle")));
    expect_that!(around.body["field"], eq(&json!("blocked_by_item_id")));
    expect_that!(itself.body["code"], eq(&json!("blocking_cycle")));
    expect_that!(unchanged["state"], eq(&json!("open")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_long_chain_of_blockers_is_checked_correctly() -> Result<()> {
    // Arrange: each item waits for the one before it, 1,100 links long.
    let w = world().await?;
    let first = w.titled("Item 0").await?;
    let mut last = first.clone();
    for n in 1..=1_100 {
        let next = w.titled(&format!("Item {n}")).await?;
        w.block(&next, &last).await?;
        last = next;
    }
    let extra = w.titled("Extra").await?;

    // Act
    let appended = w
        .patch(&extra, json!({ "state": "blocked", "blocked_by_item_id": id(&last)? }))
        .await?;
    let closing = w
        .patch(&first, json!({ "state": "blocked", "blocked_by_item_id": id(&extra)? }))
        .await?;

    // Assert
    expect_that!(appended.status, eq(StatusCode::OK));
    expect_that!(closing.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(closing.body["code"], eq(&json!("blocking_cycle")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_blocker_must_be_an_open_item_of_the_same_heap() -> Result<()> {
    // Arrange
    let w = world().await?;
    let (other_session, other_heap) = w.app.register("bob@example.test").await?;
    let item = w.titled("Waits").await?;
    let foreign = w
        .app
        .new_item(&other_session, &other_heap, json!({ "title": "Elsewhere" }))
        .await?;
    let finished = w.titled("Finished").await?;
    let finished = w.patch(&finished, json!({ "state": "done" })).await?.body;

    // Act
    let block_on = |blocker: String| w.patch(&item, json!({ "state": "blocked", "blocked_by_item_id": blocker }));
    let other_heap = block_on(id(&foreign)?.to_owned()).await?;
    let unknown = block_on("00000000-0000-7000-8000-000000000000".to_owned()).await?;
    let closed = block_on(id(&finished)?.to_owned()).await?;

    // Assert
    expect_that!(other_heap.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(other_heap.body["code"], eq(&json!("blocker_not_in_heap")));
    expect_that!(unknown.body["code"], eq(&json!("blocker_not_in_heap")));
    expect_that!(closed.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(closed.body["code"], eq(&json!("blocker_closed")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn only_a_blocked_item_can_have_a_blocker() -> Result<()> {
    // Arrange
    let w = world().await?;
    let blocker = w.titled("First").await?;
    let item = w.titled("Second").await?;
    let finished = w.titled("Finished").await?;
    w.patch(&finished, json!({ "state": "done" })).await?;

    // Act
    let refused = w.patch(&item, json!({ "blocked_by_item_id": id(&blocker)? })).await?;
    // The item's state is the first problem, even with a blocker that would also be refused.
    let refused_closed = w.patch(&item, json!({ "blocked_by_item_id": id(&finished)? })).await?;
    let refused_itself = w.patch(&item, json!({ "blocked_by_item_id": id(&item)? })).await?;

    // Assert
    expect_that!(
        refusal(&refused),
        eq((StatusCode::UNPROCESSABLE_ENTITY, "item_not_blocked"))
    );
    expect_that!(refused_closed.body["code"], eq(&json!("item_not_blocked")));
    expect_that!(refused_itself.body["code"], eq(&json!("item_not_blocked")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn unblocking_drops_the_blocker_and_is_audited() -> Result<()> {
    // Arrange
    let (w, blocker, blocked) = blocked("First", "Second").await?;

    // Act
    let unblocked = w.patch(&blocked, json!({ "state": "in_progress" })).await?;
    let entries = w.app.audit_entries(id(&blocked)?).await?;

    // Assert
    expect_that!(unblocked.status, eq(StatusCode::OK));
    expect_that!(unblocked.body["blocked_by"], eq(&Value::Null));
    // Entries written in the same millisecond have no defined order, so the order isn't checked.
    let diffs: Vec<&Value> = entries
        .iter()
        .filter(|(action, _)| action == "item_updated")
        .map(|(_, diff)| &diff["blocked_by"])
        .collect();
    expect_that!(
        diffs,
        unordered_elements_are![
            eq(&&json!({ "before": null, "after": id(&blocker)? })),
            eq(&&json!({ "before": id(&blocker)?, "after": null })),
        ]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn sending_null_clears_the_blocker_and_keeps_the_item_blocked() -> Result<()> {
    // Arrange
    let (w, _, blocked) = blocked("First", "Second").await?;

    // Act
    let cleared = w.patch(&blocked, json!({ "blocked_by_item_id": null })).await?;

    // Assert
    expect_that!(cleared.status, eq(StatusCode::OK));
    expect_that!(cleared.body["state"], eq(&json!("blocked")));
    expect_that!(cleared.body["blocked_by"], eq(&Value::Null));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn closing_a_blocker_as_done_frees_what_it_blocks() -> Result<()> {
    // Arrange: two items wait for First; a third waits for another item.
    let w = world().await?;
    let blocker = w.titled("First").await?;
    let second = w.titled("Second").await?;
    let third = w.titled("Third").await?;
    let other_blocker = w.titled("Other").await?;
    let other = w.titled("Fourth").await?;
    let second = w.block(&second, &blocker).await?;
    w.block(&third, &blocker).await?;
    let other = w.block(&other, &other_blocker).await?;

    // Act
    let closed = w.patch(&blocker, json!({ "state": "done" })).await?;
    let freed = w.now(&second).await?;
    let third = w.now(&third).await?;
    let other_after = w.now(&other).await?;
    let log = w.history(&second).await?;
    let waiting = w.waiting().await?;

    // Assert
    expect_that!(closed.status, eq(StatusCode::OK));
    expect_that!(freed["state"], eq(&json!("open")));
    expect_that!(freed["blocked_by"], eq(&Value::Null));
    expect_that!(freed["blocker_gone"], eq(&Value::Null));
    expect_that!(freed["waits_for_you"], eq(&json!(false)));
    // Freeing it is a write, so an edit made from the blocked version is refused.
    expect_that!(
        freed["version"],
        eq(&json!(second["version"].as_u64().unwrap_or(0) + 1))
    );
    expect_that!(third["state"], eq(&json!("open")));
    expect_that!(other_after["state"], eq(&json!("blocked")));
    expect_that!(other_after["version"], eq(&other["version"]));
    expect_that!(log["entries"][0]["action"], eq(&json!("item_updated")));
    expect_that!(log["entries"][0]["diff"]["blocker_done"], eq(&json!(id(&blocker)?)));
    expect_that!(
        log["entries"][0]["changes"],
        eq(&json!([
            { "field": "blocker_done", "label": "Blocker done", "before": null, "after": "First", "text_diff": null },
            { "field": "state", "label": "State", "before": "Blocked", "after": "Open", "text_diff": null },
            { "field": "blocked_by", "label": "Blocked by", "before": "First", "after": null, "text_diff": null },
        ]))
    );
    expect_that!(waiting["count"], eq(&json!(0)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn closing_a_blocker_as_wont_do_makes_what_it_blocks_wait_for_the_person() -> Result<()> {
    // Arrange
    let (w, blocker, item) = blocked("Pick a host", "Ship the feed").await?;

    // Act
    let closed = w.give_up(&blocker).await?;
    let after = w.now(&item).await?;
    let list = w.ranked().await?;
    let waiting = w.waiting().await?;

    // Assert: nothing is written to the item; it reads as waiting.
    expect_that!(closed.status, eq(StatusCode::OK));
    expect_that!(after["state"], eq(&json!("blocked")));
    expect_that!(after["version"], eq(&item["version"]));
    expect_that!(
        after["blocked_by"],
        eq(
            &json!({ "id": id(&blocker)?, "key": blocker["key"], "title": "Pick a host", "kind": "note", "state": "wont_do" })
        )
    );
    expect_that!(
        after["blocker_gone"],
        eq(&json!({ "how": "wont_do", "moved_to": null }))
    );
    expect_that!(after["waits_for_you"], eq(&json!(true)));
    expect_that!(list["blocked"][0]["item"]["waits_for_you"], eq(&json!(true)));
    expect_that!(list["blocked"][0]["item"]["blocker_gone"]["how"], eq(&json!("wont_do")));
    expect_that!(waiting["count"], eq(&json!(1)));
    expect_that!(
        waiting["rows"][0],
        eq(&json!({
            "kind": "blocker_gone",
            "item": waiting["rows"][0]["item"].clone(),
            "heap": waiting["rows"][0]["heap"].clone(),
            "heap_priority": 1,
            "question": null,
            "stuck": null,
            "left_team": null,
            "blocker": {
                "item": { "id": id(&blocker)?, "key": blocker["key"], "title": "Pick a host", "kind": "note", "state": "wont_do" },
                "gone": { "how": "wont_do", "moved_to": null },
                "allowed_actions": ["change_state"],
            },
            "step_title": null,
        }))
    );
    expect_that!(waiting["rows"][0]["item"]["id"], eq(&json!(id(&item)?)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_reminder_to_come_whose_blocker_is_gone_waits_after_the_ranked_rows() -> Result<()> {
    // Arrange: a reminder for later and a plain item, both blocked by the same item.
    let w = world().await?;
    let blocker = w.titled("Pick a host").await?;
    let reminder = w
        .new_item(
            json!({ "title": "Renew the domain", "kind": "reminder", "due": { "date": "2099-01-20", "firm": false } }),
        )
        .await?;
    let reminder = w.block(&reminder, &blocker).await?;
    let item = w.waiting_for("Ship the feed", &blocker).await?;

    // Act
    let closed = w.give_up(&blocker).await?;
    let waiting = w.waiting().await?;

    // Assert: both wait, the reminder after the ranked item, and both count.
    expect_that!(closed.status, eq(StatusCode::OK));
    expect_that!(waiting["count"], eq(&json!(2)));
    expect_that!(waiting["rows"][0]["kind"], eq(&json!("blocker_gone")));
    expect_that!(waiting["rows"][0]["item"]["id"], eq(&json!(id(&item)?)));
    expect_that!(waiting["rows"][1]["kind"], eq(&json!("blocker_gone")));
    expect_that!(waiting["rows"][1]["item"]["id"], eq(&json!(id(&reminder)?)));
    Ok(())
}

/// The item doesn't miss its blocker, and nothing waits for the person.
fn expect_nothing_waits(item: &Value, waiting: &Value) {
    expect_that!(item["blocker_gone"], eq(&Value::Null));
    expect_that!(item["waits_for_you"], eq(&json!(false)));
    expect_that!(waiting["count"], eq(&json!(0)));
}

#[gtest]
#[tokio::test]
async fn unblocking_an_item_whose_blocker_is_gone_stops_it_waiting() -> Result<()> {
    // Arrange
    let (w, blocker, item) = blocked("Pick a host", "Ship the feed").await?;
    w.give_up(&blocker).await?;
    let current = w.now(&item).await?;

    // Act
    let unblocked = w.patch(&current, json!({ "state": "open" })).await?;
    let waiting = w.waiting().await?;

    // Assert
    expect_that!(unblocked.status, eq(StatusCode::OK));
    expect_that!(unblocked.body["state"], eq(&json!("open")));
    expect_nothing_waits(&unblocked.body, &waiting);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn reopening_a_blocker_leaves_what_it_freed_open_and_holds_what_it_left_waiting() -> Result<()> {
    // Arrange: Done frees Freed; Refused leaves Waiting waiting.
    let w = world().await?;
    let done = w.titled("Done").await?;
    let refused = w.titled("Refused").await?;
    let freed = w.titled("Freed").await?;
    let left = w.titled("Waiting").await?;
    w.block(&freed, &done).await?;
    w.block(&left, &refused).await?;
    let done = w.patch(&done, json!({ "state": "done" })).await?.body;
    let refused = w.patch(&refused, json!({ "state": "wont_do" })).await?.body;

    // Act
    let reopened_done = w.patch(&done, json!({ "state": "open" })).await?;
    let reopened_refused = w.patch(&refused, json!({ "state": "open" })).await?;
    let freed = w.now(&freed).await?;
    let left = w.now(&left).await?;
    let waiting = w.waiting().await?;

    // Assert
    expect_that!(reopened_done.status, eq(StatusCode::OK));
    expect_that!(reopened_refused.status, eq(StatusCode::OK));
    expect_that!(freed["state"], eq(&json!("open")));
    expect_that!(left["state"], eq(&json!("blocked")));
    expect_that!(left["blocked_by"]["state"], eq(&json!("open")));
    expect_nothing_waits(&left, &waiting);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_reason_round_trips_and_is_replaced_or_cleared_while_blocked() -> Result<()> {
    // Arrange
    let w = world().await?;
    let item = w.titled("Second").await?;
    expect_that!(item["blocked_reason"], eq(&Value::Null));

    // Act
    let blocked = w
        .patch(
            &item,
            json!({ "state": "blocked", "blocked_reason": "  Waits for the vendor's quote " }),
        )
        .await?;
    let read = w.now(&item).await?;
    let replaced = w
        .patch(&blocked.body, json!({ "blocked_reason": "Waits for legal" }))
        .await?;
    let cleared = w.patch(&replaced.body, json!({ "blocked_reason": null })).await?;
    let log = w.history(&item).await?;

    // Assert
    expect_that!(blocked.status, eq(StatusCode::OK));
    expect_that!(
        blocked.body["blocked_reason"],
        eq(&json!("Waits for the vendor's quote"))
    );
    expect_that!(read["blocked_reason"], eq(&json!("Waits for the vendor's quote")));
    expect_that!(replaced.body["blocked_reason"], eq(&json!("Waits for legal")));
    expect_that!(cleared.body["state"], eq(&json!("blocked")));
    expect_that!(cleared.body["blocked_reason"], eq(&Value::Null));
    expect_that!(
        log["entries"][0]["changes"],
        eq(
            &json!([{ "field": "blocked_reason", "label": "Blocked because", "before": "Waits for legal", "after": null, "text_diff": null }])
        )
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_bad_reason_is_refused_and_so_is_one_on_an_item_that_isnt_blocked() -> Result<()> {
    // Arrange
    let w = world().await?;
    let item = w.titled("Second").await?;

    // Act
    let blank = w
        .patch(&item, json!({ "state": "blocked", "blocked_reason": "  " }))
        .await?;
    let long = w
        .patch(&item, json!({ "state": "blocked", "blocked_reason": "x".repeat(301) }))
        .await?;
    let not_blocked = w.patch(&item, json!({ "blocked_reason": "x" })).await?;
    let clearing = w.patch(&item, json!({ "blocked_reason": null })).await?;

    // Assert
    expect_that!(blank.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(blank.body["field"], eq(&json!("blocked_reason")));
    expect_that!(long.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(long.body["field"], eq(&json!("blocked_reason")));
    expect_that!(not_blocked.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(not_blocked.body["code"], eq(&json!("item_not_blocked")));
    expect_that!(clearing.status, eq(StatusCode::OK));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn leaving_blocked_clears_the_reason_and_a_blocker_done_frees_it_too() -> Result<()> {
    // Arrange
    let w = world().await?;
    let blocker = w.titled("First").await?;
    let waits = w.titled("Second").await?;
    let started = w.titled("Third").await?;
    let waits = w
        .patch(
            &waits,
            json!({ "state": "blocked", "blocked_by_item_id": id(&blocker)?, "blocked_reason": "And the vendor" }),
        )
        .await?
        .body;
    let started = w
        .patch(&started, json!({ "state": "blocked", "blocked_reason": "Waits" }))
        .await?
        .body;

    // Act
    let start = w.patch(&started, json!({ "state": "in_progress" })).await?;
    let closed = w.patch(&blocker, json!({ "state": "done" })).await?;
    let freed = w.now(&waits).await?;
    let log = w.history(&waits).await?;

    // Assert
    expect_that!(start.body["blocked_reason"], eq(&Value::Null));
    expect_that!(closed.status, eq(StatusCode::OK));
    expect_that!(freed["state"], eq(&json!("open")));
    expect_that!(freed["blocked_reason"], eq(&Value::Null));
    expect_that!(
        log["entries"][0]["diff"]["blocked_reason"],
        eq(&json!({ "before": "And the vendor", "after": null }))
    );
    Ok(())
}
