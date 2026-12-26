//! The list view parameters of `GET /heaps/{id}/items`: which states are pinned, shown or hidden, the filters and
//! the sort. Effort sets the priority order in these tests: with nothing else set, smaller effort ranks higher.

mod common;

use anyhow::Result;
use axum::http::StatusCode;
use common::{TestResponse, World, id_of, registered, titles, world};
use googletest::prelude::*;
use serde_json::{Value, json};

impl World {
    /// Adds an item and returns its ID.
    async fn add(&self, body: Value) -> Result<String> {
        let item = self.app.new_item(&self.session, &self.heap, body).await?;
        Ok(id_of(&item).to_owned())
    }

    /// Moves a new item (version 1) to `state`.
    async fn move_to(&self, item: &str, state: &str) -> Result<()> {
        self.app
            .patch(
                &self.session,
                &self.app.item_url(item).await?,
                &json!(1),
                json!({ "state": state }),
            )
            .await?
            .ensure(StatusCode::OK, "move")?;
        Ok(())
    }

    /// Adds a note with a context, so an agent may take it, and returns its ID.
    async fn note(&self, title: &str) -> Result<String> {
        self.add(json!({ "title": title, "description": "Everything is a mess." }))
            .await
    }

    /// Sends the item to an agent with `reach`.
    async fn send_to_agent(&self, item: &str, reach: &str) -> Result<()> {
        let path = format!("{}/turn", self.app.item_url(item).await?);
        self.app
            .post(&self.session, &path, json!({ "reach": reach, "accept_heap": true }))
            .await?
            .ensure(StatusCode::CREATED, "send")?;
        Ok(())
    }

    /// Blocks a new item on `blocker`.
    async fn block(&self, item: &str, blocker: &str) -> Result<()> {
        let blocked = json!({ "state": "blocked", "blocked_by_item_id": blocker });
        self.app
            .patch(&self.session, &self.app.item_url(item).await?, &json!(1), blocked)
            .await?
            .ensure(StatusCode::OK, "block")?;
        Ok(())
    }

    async fn list(&self, query: &str) -> Result<TestResponse> {
        let path = format!("{}/items?{query}", self.app.heap_url(&self.heap).await?);
        self.app.get(&self.session, &path).await
    }

    /// Adds an open, an in-progress and a blocked item.
    async fn add_one_of_each_state(&self) -> Result<()> {
        self.add(json!({ "title": "Open", "effort": "m" })).await?;
        let in_progress = self.add(json!({ "title": "In progress" })).await?;
        self.move_to(&in_progress, "in_progress").await?;
        let blocked = self.add(json!({ "title": "Blocked", "effort": "s" })).await?;
        self.move_to(&blocked, "blocked").await?;
        Ok(())
    }
}

#[gtest]
#[tokio::test]
async fn by_default_in_progress_is_pinned_and_blocked_is_hidden_but_counted() -> Result<()> {
    // Arrange
    let w = world().await?;
    w.add_one_of_each_state().await?;

    // Act
    let response = w.list("").await?;

    // Assert
    expect_that!(response.status, eq(StatusCode::OK));
    expect_that!(titles(&response.body["pinned"]), elements_are![eq("In progress")]);
    expect_that!(titles(&response.body["ranked"]), elements_are![eq("Open")]);
    expect_that!(titles(&response.body["blocked"]), is_empty());
    expect_that!(response.body["hidden_count"], eq(&json!(1)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn each_state_can_be_pinned_shown_or_hidden() -> Result<()> {
    // Arrange
    let w = world().await?;
    w.add_one_of_each_state().await?;

    // Act
    let response = w.list("open=hidden&in_progress=shown&blocked=pinned").await?;

    // Assert
    expect_that!(titles(&response.body["pinned"]), elements_are![eq("Blocked")]);
    expect_that!(titles(&response.body["ranked"]), elements_are![eq("In progress")]);
    expect_that!(response.body["hidden_count"], eq(&json!(1)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn shown_blocked_items_are_grouped_or_mixed_in_by_priority() -> Result<()> {
    // Arrange
    let w = world().await?;
    w.add_one_of_each_state().await?;

    // Act
    let grouped = w.list("blocked=shown").await?;
    let mixed = w.list("blocked=shown&blocked_layout=mixed").await?;

    // Assert
    expect_that!(titles(&grouped.body["ranked"]), elements_are![eq("Open")]);
    expect_that!(titles(&grouped.body["blocked"]), elements_are![eq("Blocked")]);
    expect_that!(titles(&mixed.body["ranked"]), elements_are![eq("Blocked"), eq("Open")]);
    expect_that!(titles(&mixed.body["blocked"]), is_empty());
    expect_that!(mixed.body["hidden_count"], eq(&json!(0)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_tag_filter_keeps_matching_items_in_priority_order() -> Result<()> {
    // Arrange
    let w = world().await?;
    let infra = w.app.new_tag_id(&w.session, &w.heap, "infra").await?;
    let docs = w.app.new_tag_id(&w.session, &w.heap, "docs").await?;
    let other = w.app.new_tag_id(&w.session, &w.heap, "other").await?;
    w.add(json!({ "title": "Large", "effort": "l", "tag_ids": [infra] }))
        .await?;
    w.add(json!({ "title": "Medium", "effort": "m", "tag_ids": [other] }))
        .await?;
    w.add(json!({ "title": "Small", "effort": "s", "tag_ids": [docs, infra] }))
        .await?;

    // Act
    let response = w.list(&format!("tag={infra},{docs}")).await?;

    // Assert
    expect_that!(response.status, eq(StatusCode::OK));
    expect_that!(
        titles(&response.body["ranked"]),
        elements_are![eq("Small"), eq("Large")]
    );
    expect_that!(response.body["ranked"][1]["position"], eq(&json!(2)));
    expect_that!(response.body["hidden_count"], eq(&json!(0)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_blocker_keeps_the_priority_of_a_blocked_item_that_is_filtered_out() -> Result<()> {
    // Arrange
    let w = world().await?;
    let infra = w.app.new_tag_id(&w.session, &w.heap, "infra").await?;
    w.add(json!({ "title": "Medium", "effort": "m", "tag_ids": [infra] }))
        .await?;
    let blocker = w
        .add(json!({ "title": "Large blocker", "effort": "l", "tag_ids": [infra] }))
        .await?;
    let urgent = w.add(json!({ "title": "Urgent", "effort": "s" })).await?;
    w.block(&urgent, &blocker).await?;

    // Act
    let response = w.list(&format!("tag={infra}")).await?;

    // Assert
    expect_that!(
        titles(&response.body["ranked"]),
        elements_are![eq("Large blocker"), eq("Medium")]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_size_filters_keep_items_with_one_of_the_sizes() -> Result<()> {
    // Arrange
    let w = world().await?;
    w.add(json!({ "title": "Small", "effort": "s", "impact": "xl" }))
        .await?;
    w.add(json!({ "title": "Medium", "effort": "m", "impact": "s" }))
        .await?;
    w.add(json!({ "title": "Large", "effort": "l", "impact": "xl" }))
        .await?;
    w.add(json!({ "title": "Unsized" })).await?;

    // Act
    let response = w.list("effort=m,l&impact=xl").await?;

    // Assert
    expect_that!(titles(&response.body["ranked"]), elements_are![eq("Large")]);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_need_filter_keeps_items_with_one_of_the_needs() -> Result<()> {
    // Arrange
    let w = world().await?;
    w.add(json!({ "title": "Critical", "need": "critical" })).await?;
    w.add(json!({ "title": "Expected", "need": "expected" })).await?;
    w.add(json!({ "title": "Idea", "need": "idea" })).await?;

    // Act
    let response = w.list("need=critical,expected").await?;

    // Assert
    expect_that!(
        titles(&response.body["ranked"]),
        unordered_elements_are![eq("Critical"), eq("Expected")]
    );
    expect_that!(response.body["unfiltered_count"], eq(&json!(3)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn sorting_by_due_lists_the_soonest_first_and_renumbers_positions() -> Result<()> {
    // Arrange
    let w = world().await?;
    let due = |date: &str| json!({ "date": date, "firm": false });
    w.add(json!({ "title": "Small", "effort": "s" })).await?;
    w.add(json!({ "title": "Medium", "effort": "m", "due": due("2027-06-01") }))
        .await?;
    w.add(json!({ "title": "Large", "effort": "l", "due": due("2027-03-01") }))
        .await?;

    // Act
    let response = w.list("sort=due").await?;

    // Assert
    expect_that!(
        titles(&response.body["ranked"]),
        elements_are![eq("Large"), eq("Medium"), eq("Small")]
    );
    expect_that!(response.body["ranked"][0]["position"], eq(&json!(1)));
    expect_that!(response.body["ranked"][2]["position"], eq(&json!(3)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_tag_of_another_heap_is_refused() -> Result<()> {
    // Arrange
    let w = world().await?;
    let (other_session, other_heap) = w.app.register("bob@example.test").await?;
    let foreign = w.app.new_tag_id(&other_session, &other_heap, "infra").await?;

    // Act
    let response = w.list(&format!("tag={foreign}")).await?;

    // Assert
    expect_that!(response.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(response.body["code"], eq(&json!("tag_not_in_heap")));
    expect_that!(response.body["field"], eq(&json!("tag")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_unknown_sort_is_a_bad_request() -> Result<()> {
    // Arrange
    let w = world().await?;

    // Act
    let response = w.list("sort=title").await?;

    // Assert
    expect_that!(response.status, eq(StatusCode::BAD_REQUEST));
    expect_that!(response.body["code"], eq(&json!("invalid_query")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn grouped_blocked_items_stay_in_priority_order_whatever_the_sort() -> Result<()> {
    // Arrange: small waits for large, so large inherits its priority and comes first; by effort it would be last.
    let w = world().await?;
    let small = w.add(json!({ "title": "Small", "effort": "s" })).await?;
    let large = w.add(json!({ "title": "Large", "effort": "l" })).await?;
    w.move_to(&large, "blocked").await?;
    w.block(&small, &large).await?;

    // Act
    let by_priority = w.list("blocked=shown").await?;
    let by_effort = w.list("blocked=shown&sort=effort").await?;

    // Assert
    expect_that!(
        titles(&by_effort.body["blocked"]),
        eq(&titles(&by_priority.body["blocked"]))
    );
    expect_that!(
        titles(&by_priority.body["blocked"]),
        elements_are![eq("Large"), eq("Small")]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn sorting_by_need_lists_the_most_needed_first() -> Result<()> {
    // Arrange: added from least to most needed, so the order comes from the sort.
    let w = world().await?;
    w.add(json!({ "title": "Idea", "need": "idea" })).await?;
    w.add(json!({ "title": "Nice", "need": "nice_to_have" })).await?;
    w.add(json!({ "title": "Critical", "need": "critical" })).await?;
    w.add(json!({ "title": "Expected", "need": "expected" })).await?;

    // Act
    let response = w.list("sort=need").await?;

    // Assert
    expect_that!(
        titles(&response.body["ranked"]),
        elements_are![eq("Critical"), eq("Expected"), eq("Nice"), eq("Idea")]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn sorting_by_effort_and_by_impact_puts_unset_values_last() -> Result<()> {
    // Arrange
    let w = world().await?;
    w.add(json!({ "title": "Unsized" })).await?;
    w.add(json!({ "title": "Large", "effort": "l", "impact": "xl" }))
        .await?;
    w.add(json!({ "title": "Small", "effort": "s", "impact": "s" })).await?;

    // Act
    let by_effort = w.list("sort=effort").await?;
    let by_impact = w.list("sort=impact").await?;

    // Assert
    expect_that!(
        titles(&by_effort.body["ranked"]),
        elements_are![eq("Small"), eq("Large"), eq("Unsized")]
    );
    expect_that!(
        titles(&by_impact.body["ranked"]),
        elements_are![eq("Large"), eq("Small"), eq("Unsized")]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_hidden_count_only_counts_items_the_filters_keep() -> Result<()> {
    // Arrange
    let w = world().await?;
    let infra = w.app.new_tag_id(&w.session, &w.heap, "infra").await?;
    let tagged = w.add(json!({ "title": "Tagged", "tag_ids": [infra] })).await?;
    let untagged = w.add(json!({ "title": "Untagged" })).await?;
    for item in [&tagged, &untagged] {
        w.move_to(item, "blocked").await?;
    }

    // Act
    let filtered = w.list(&format!("tag={infra}")).await?;
    let unfiltered = w.list("tag=").await?;

    // Assert
    expect_that!(filtered.body["hidden_count"], eq(&json!(1)));
    expect_that!(unfiltered.status, eq(StatusCode::OK));
    expect_that!(unfiltered.body["hidden_count"], eq(&json!(2)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_list_counts_what_the_filters_leave_out_and_what_is_in_progress() -> Result<()> {
    // Arrange: an open, an in-progress and a blocked item, and a small open one, which the filter keeps alone.
    let w = world().await?;
    w.add_one_of_each_state().await?;
    w.add(json!({ "title": "Small", "effort": "s" })).await?;

    // Act
    let unfiltered = w.list("").await?;
    let filtered = w.list("effort=s").await?;
    let in_progress_hidden = w.list("effort=s&in_progress=hidden").await?;

    // Assert: blocked is hidden by default, so the view lists three items without its filters.
    expect_that!(unfiltered.body["unfiltered_count"], eq(&json!(3)));
    expect_that!(unfiltered.body["in_progress_count"], eq(&json!(1)));
    expect_that!(titles(&filtered.body["ranked"]), elements_are![eq("Small")]);
    expect_that!(filtered.body["unfiltered_count"], eq(&json!(3)));
    expect_that!(filtered.body["in_progress_count"], eq(&json!(1)));
    // Hiding a state takes its items out of the total, but not out of the in-progress count.
    expect_that!(in_progress_hidden.body["unfiltered_count"], eq(&json!(2)));
    expect_that!(in_progress_hidden.body["in_progress_count"], eq(&json!(1)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn malformed_list_values_are_bad_requests() -> Result<()> {
    // Arrange
    let w = world().await?;

    for query in [
        "effort=xs",
        "impact=s,huge",
        "need=urgent",
        "tag=not-a-uuid",
        "blocked=collapsed",
    ] {
        // Act
        let response = w.list(query).await?;

        // Assert
        expect_that!(response.status, eq(StatusCode::BAD_REQUEST), "{query}");
        expect_that!(response.body["code"], eq(&json!("invalid_query")), "{query}");
    }
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_non_member_filtering_by_a_tag_of_the_heap_gets_not_found() -> Result<()> {
    // Arrange
    let (app, owner, heap) = registered().await?;
    let infra = app.new_tag_id(&owner, &heap, "infra").await?;
    let (stranger, _) = app.register("eve@example.test").await?;

    // Act
    let response = app
        .get(&stranger, &format!("{}/items?tag={infra}", app.heap_url(&heap).await?))
        .await?;

    // Assert
    expect_that!(response.status, eq(StatusCode::NOT_FOUND));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_agent_filter_keeps_items_with_an_agent_that_is_queued_or_running() -> Result<()> {
    // Arrange
    let w = world().await?;
    let sent = w.note("Sent").await?;
    w.note("Unsent").await?;
    w.send_to_agent(&sent, "one").await?;

    // Act
    let queued = w.list("agent=queued").await?;
    let none = w.list("agent=none").await?;
    let unknown = w.list("agent=asleep").await?;

    // Assert
    expect_that!(titles(&queued.body["ranked"]), elements_are![eq("Sent")]);
    expect_that!(queued.body["ranked"][0]["item"]["agent_state"], eq(&json!("queued")));
    expect_that!(titles(&none.body["ranked"]), elements_are![eq("Unsent")]);
    expect_that!(unknown.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_claimed_item_is_running_and_no_longer_queued() -> Result<()> {
    // Arrange
    let w = world().await?;
    let sent = w.note("Sent").await?;
    w.send_to_agent(&sent, "one").await?;
    w.claimed().await?;

    // Act
    let running = w.list("agent=running").await?;
    let queued = w.list("agent=queued").await?;

    // Assert
    expect_that!(titles(&running.body["ranked"]), elements_are![eq("Sent")]);
    expect_that!(running.body["ranked"][0]["item"]["agent_state"], eq(&json!("running")));
    expect_that!(titles(&queued.body["ranked"]), is_empty());
    Ok(())
}

#[gtest]
#[tokio::test]
async fn going_to_done_matches_a_note_sent_all_the_way() -> Result<()> {
    // Arrange
    let w = world().await?;
    let sent = w.note("Sent").await?;
    w.send_to_agent(&sent, "all_the_way").await?;

    // Act
    let done = w.list("going_to=done").await?;
    let with_context = w.list("going_to=with_context").await?;

    // Assert
    expect_that!(titles(&done.body["ranked"]), elements_are![eq("Sent")]);
    expect_that!(titles(&with_context.body["ranked"]), is_empty());
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_open_question_makes_the_item_wait_and_a_blocked_item_with_a_turn_is_held() -> Result<()> {
    // Arrange
    let w = world().await?;
    let asked = w.note("Asked").await?;
    let blocked = w.note("Blocked").await?;
    w.send_to_agent(&asked, "one").await?;
    w.send_to_agent(&blocked, "one").await?;
    w.move_to(&blocked, "blocked").await?;
    w.app
        .post(
            &w.session,
            &format!("{}/questions", w.app.item_url(&asked).await?),
            json!({ "kind": "question", "text": "Which CA?" }),
        )
        .await?
        .ensure(StatusCode::CREATED, "ask")?;

    // Act
    let waits = w.list("agent=waits").await?;
    let queued = w.list("agent=queued").await?;
    let queued_with_blocked = w.list("agent=queued&blocked=shown").await?;
    let held = w.list("agent=blocked&blocked=shown").await?;

    // Assert
    expect_that!(titles(&waits.body["ranked"]), elements_are![eq("Asked")]);
    expect_that!(waits.body["ranked"][0]["item"]["agent_state"], eq(&json!("waits")));
    expect_that!(titles(&queued.body["ranked"]), is_empty());
    expect_that!(titles(&queued_with_blocked.body["blocked"]), is_empty());
    expect_that!(titles(&held.body["blocked"]), elements_are![eq("Blocked")]);
    expect_that!(held.body["blocked"][0]["item"]["agent_state"], eq(&json!("blocked")));
    Ok(())
}
