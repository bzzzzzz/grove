//! Questions and requests on an item: asking, replying, and the rules around them.

mod common;

use anyhow::{Context, Result};
use axum::http::StatusCode;
use common::{TestApp, actions, allowed_actions, own_note};
use googletest::prelude::*;
use serde_json::{Value, json};

#[gtest]
#[tokio::test]
async fn questions_are_numbered_in_order_and_leave_the_items_version_alone() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    let before = note.get().await?;

    // Act
    let first = note
        .ask(json!({
            "kind": "question",
            "text": " Which CA? ",
            "details": "Internal or public",
            "choices": ["Internal", "Let's Encrypt"],
        }))
        .await?;
    let second = note
        .ask(json!({ "kind": "request", "text": "Put a staging token in the vault." }))
        .await?;

    // Assert
    expect_that!(first.status, eq(StatusCode::CREATED));
    expect_that!(first.body["questions"].as_array().map(Vec::len), some(eq(1)));
    let question = &first.body["questions"][0];
    expect_that!(question["number"], eq(&json!(1)));
    expect_that!(question["kind"], eq(&json!("question")));
    expect_that!(question["text"], eq(&json!("Which CA?")));
    expect_that!(question["details"], eq(&json!("Internal or public")));
    expect_that!(question["choices"], eq(&json!(["Internal", "Let's Encrypt"])));
    expect_that!(question["many"], eq(&json!(false)));
    expect_that!(question["step"], eq(&Value::Null));
    expect_that!(question["state"], eq(&json!("open")));
    expect_that!(question["asked_by"]["display_name"], eq(&json!("Tester")));
    expect_that!(question["asked_label"], eq(&json!("today")));
    expect_that!(question["reply"], eq(&Value::Null));
    expect_that!(question["version"], eq(&json!(1)));
    expect_that!(question["allowed_actions"], eq(&json!(["reply"])));
    let request = &second.body["questions"][1];
    expect_that!(request["number"], eq(&json!(2)));
    expect_that!(request["kind"], eq(&json!("request")));
    expect_that!(request["choices"], eq(&json!(["Done", "Can't be done"])));
    expect_that!(request["details"], eq(&Value::Null));
    expect_that!(second.body["version"], eq(&before["version"]));
    expect_that!(allowed_actions(&second.body), contains(eq(&"ask_question")));
    expect_that!(before["questions"], eq(&json!([])));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn list_rows_carry_no_questions() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    note.ask_why().await?;

    // Act
    let listed = note
        .app
        .get(
            &note.session,
            &format!("{}/items", note.app.heap_url(&note.heap).await?),
        )
        .await?;

    // Assert
    expect_that!(listed.status, eq(StatusCode::OK));
    let rows = listed.body["items"]
        .as_array()
        .or_else(|| listed.body["ranked"].as_array())
        .context("no rows")?;
    expect_that!(rows.is_empty(), eq(false));
    for row in rows {
        expect_that!(row["item"]["questions"], eq(&Value::Null));
    }
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_question_names_a_step_of_the_item_even_a_dropped_one() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    let item = note.get().await?;
    let item_url = note.app.item_path(&note.heap, &note.key).await?;
    note.app
        .patch(&note.session, &item_url, &item["version"], json!({ "kind": "task" }))
        .await?;
    for title in ["One", "Two"] {
        note.app
            .post(&note.session, &format!("{item_url}/steps"), json!({ "title": title }))
            .await?;
    }
    note.app
        .patch(
            &note.session,
            &format!("{item_url}/steps/2"),
            &json!(1),
            json!({ "state": "dropped" }),
        )
        .await?;

    // Act
    let asked = note
        .ask(json!({ "kind": "question", "text": "About the dropped one", "step": 2 }))
        .await?;
    let unknown = note
        .ask(json!({ "kind": "question", "text": "About nothing", "step": 3 }))
        .await?;
    let zero = note
        .ask(json!({ "kind": "question", "text": "About zero", "step": 0 }))
        .await?;

    // Assert
    expect_that!(asked.status, eq(StatusCode::CREATED));
    expect_that!(asked.body["questions"][0]["step"], eq(&json!(2)));
    expect_that!(unknown.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(unknown.body["code"], eq(&json!("step_not_in_item")));
    expect_that!(unknown.body["field"], eq(&json!("step")));
    expect_that!(zero.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(zero.body["field"], eq(&json!("step")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn invalid_questions_are_refused_naming_the_field() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    let cases = [
        (json!({ "kind": "question", "text": "  " }), "text", "field_empty"),
        (
            json!({ "kind": "question", "text": "x".repeat(301) }),
            "text",
            "field_too_long",
        ),
        (
            json!({ "kind": "question", "text": "one\ntwo" }),
            "text",
            "field_not_single_line",
        ),
        (
            json!({ "kind": "question", "text": "Which?", "details": "d".repeat(20_001) }),
            "details",
            "field_too_long",
        ),
        (
            json!({ "kind": "question", "text": "Which?", "choices": ["Only"] }),
            "choices",
            "choice_count_invalid",
        ),
        (
            json!({ "kind": "question", "text": "Which?", "choices": (0..11).map(|n| format!("c{n}")).collect::<Vec<_>>() }),
            "choices",
            "choice_count_invalid",
        ),
        (
            json!({ "kind": "question", "text": "Which?", "choices": ["Yes", "yes"] }),
            "choices",
            "choice_duplicate",
        ),
        (
            json!({ "kind": "question", "text": "Which?", "choices": ["Yes", "a\nb"] }),
            "choices",
            "field_not_single_line",
        ),
        (
            json!({ "kind": "question", "text": "Which?", "choices": ["Yes", "x".repeat(101)] }),
            "choices",
            "field_too_long",
        ),
        (
            json!({ "kind": "question", "text": "Which?", "many": true }),
            "many",
            "field_not_allowed",
        ),
        (
            json!({ "kind": "request", "text": "Do it", "choices": ["A", "B"] }),
            "choices",
            "field_not_allowed",
        ),
        (
            json!({ "kind": "request", "text": "Do it", "many": true }),
            "many",
            "field_not_allowed",
        ),
        (json!({ "kind": "poll", "text": "Look" }), "kind", "value_unknown"),
        (json!({ "kind": "review", "text": "Look" }), "link", "field_empty"),
        (
            json!({ "kind": "request", "text": "Do it", "link": "https://example.test/pull/1" }),
            "link",
            "field_not_allowed",
        ),
    ];

    // Act and assert
    for (body, field, code) in cases {
        let refused = note.ask(body.clone()).await?;
        expect_that!(refused.status, eq(StatusCode::UNPROCESSABLE_ENTITY), "{body}");
        expect_that!(refused.body["field"], eq(&json!(field)), "{body}");
        expect_that!(refused.body["code"], eq(&json!(code)), "{body}");
    }
    let fine = note.ask(json!({ "kind": "question", "text": "x".repeat(300) })).await?;
    expect_that!(fine.status, eq(StatusCode::CREATED));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_question_without_choices_is_replied_to_with_a_comment() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    let before = note.ask(json!({ "kind": "question", "text": "Which CA?" })).await?;

    // Act
    let blank = note
        .reply("1", &json!(1), json!({ "reply": { "comment": "  " } }))
        .await?;
    let picked = note
        .reply("1", &json!(1), json!({ "reply": { "picked": [0], "comment": "x" } }))
        .await?;
    let answered = note
        .reply("1", &json!(1), json!({ "reply": { "comment": " The internal one " } }))
        .await?;

    // Assert
    expect_that!(blank.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(blank.body["field"], eq(&json!("comment")));
    expect_that!(picked.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(picked.body["field"], eq(&json!("picked")));
    expect_that!(answered.status, eq(StatusCode::OK));
    let question = &answered.body["questions"][0];
    expect_that!(question["state"], eq(&json!("answered")));
    expect_that!(question["reply"]["picked"], eq(&json!([])));
    expect_that!(question["reply"]["comment"], eq(&json!("The internal one")));
    expect_that!(question["reply"]["replied_by"]["display_name"], eq(&json!("Tester")));
    expect_that!(question["reply"]["replied_label"], eq(&json!("today")));
    expect_that!(question["version"], eq(&json!(2)));
    expect_that!(question["allowed_actions"], eq(&json!(["reply"])));
    expect_that!(answered.body["version"], eq(&before.body["version"]));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_question_with_choices_is_replied_to_by_picking() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    note.ask(json!({ "kind": "question", "text": "One?", "choices": ["A", "B"] }))
        .await?;
    note.ask(json!({ "kind": "question", "text": "Any?", "choices": ["A", "B", "C"], "many": true }))
        .await?;

    // Act
    let none = note.reply("1", &json!(1), json!({ "reply": { "picked": [] } })).await?;
    let two = note
        .reply("1", &json!(1), json!({ "reply": { "picked": [0, 1] } }))
        .await?;
    let out_of_range = note
        .reply("1", &json!(1), json!({ "reply": { "picked": [2] } }))
        .await?;
    let repeated = note
        .reply("2", &json!(1), json!({ "reply": { "picked": [0, 0] } }))
        .await?;
    let one = note
        .reply(
            "1",
            &json!(1),
            json!({ "reply": { "picked": [1], "comment": "Because" } }),
        )
        .await?;
    let all = note
        .reply("2", &json!(1), json!({ "reply": { "picked": [2, 0, 1] } }))
        .await?;

    // Assert
    for refused in [&none, &two, &out_of_range, &repeated] {
        expect_that!(refused.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
        expect_that!(refused.body["field"], eq(&json!("picked")));
    }
    for refused in [&none, &two, &out_of_range, &repeated] {
        expect_that!(refused.body["code"], eq(&json!("pick_invalid")));
    }
    // The title says which rule broke.
    let titles: std::collections::HashSet<_> = [&none, &two, &out_of_range, &repeated]
        .into_iter()
        .map(|refused| refused.body["title"].to_string())
        .collect();
    expect_that!(titles.len(), eq(4));
    expect_that!(one.status, eq(StatusCode::OK));
    expect_that!(one.body["questions"][0]["reply"]["picked"], eq(&json!([1])));
    expect_that!(one.body["questions"][0]["reply"]["comment"], eq(&json!("Because")));
    expect_that!(all.status, eq(StatusCode::OK));
    expect_that!(all.body["questions"][1]["reply"]["picked"], eq(&json!([0, 1, 2])));
    expect_that!(all.body["questions"][1]["reply"]["comment"], eq(&Value::Null));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_request_is_replied_to_with_done_or_cant_be_done() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    note.ask(json!({ "kind": "request", "text": "Do it" })).await?;
    note.ask(json!({ "kind": "request", "text": "Do that" })).await?;

    // Act
    let empty = note.reply("1", &json!(1), json!({ "reply": { "picked": [] } })).await?;
    let done = note
        .reply(
            "1",
            &json!(1),
            json!({ "reply": { "picked": [0], "comment": "Token is in the vault." } }),
        )
        .await?;
    let cant = note
        .reply("2", &json!(1), json!({ "reply": { "picked": [1] } }))
        .await?;

    // Assert
    expect_that!(empty.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(empty.body["field"], eq(&json!("picked")));
    expect_that!(done.status, eq(StatusCode::OK));
    expect_that!(done.body["questions"][0]["reply"]["picked"], eq(&json!([0])));
    expect_that!(cant.body["questions"][1]["reply"]["picked"], eq(&json!([1])));
    expect_that!(cant.body["questions"][1]["reply"]["comment"], eq(&Value::Null));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_body_without_a_reply_is_refused() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    note.ask_why().await?;

    // Act
    let refused = note.reply("1", &json!(1), json!({})).await?;

    // Assert
    expect_that!(refused.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(refused.body["field"], eq(&json!("reply")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_stale_version_is_refused_and_so_is_a_reply_after_someone_elses() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    note.ask_why().await?;
    let body = json!({ "reply": { "comment": "Because" } });
    let other = json!({ "reply": { "comment": "Since" } });

    // Act
    let stale = note.reply("1", &json!(7), body.clone()).await?;
    let first = note.reply("1", &json!(1), body.clone()).await?;
    let late = note.reply("1", &json!(1), other).await?;
    let missing = note
        .reply("2", &json!(1), json!({ "reply": { "comment": "x" } }))
        .await?;
    let nonsense = note
        .reply("abc", &json!(1), json!({ "reply": { "comment": "x" } }))
        .await?;

    // Assert
    expect_that!(stale.status, eq(StatusCode::CONFLICT));
    expect_that!(stale.body["code"], eq(&json!("version_conflict")));
    expect_that!(first.status, eq(StatusCode::OK));
    expect_that!(late.status, eq(StatusCode::CONFLICT));
    expect_that!(late.body["code"], eq(&json!("question_answered")));
    expect_that!(missing.status, eq(StatusCode::NOT_FOUND));
    expect_that!(missing.body["code"], eq(&json!("not_found")));
    expect_that!(nonsense.status, eq(StatusCode::NOT_FOUND));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_answered_question_is_changed_with_its_version_and_the_history_keeps_both_replies() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    note.ask(json!({ "kind": "question", "text": "Which CA?", "choices": ["Internal", "Let's Encrypt"] }))
        .await?;
    let first = note
        .reply(
            "1",
            &json!(1),
            json!({ "reply": { "picked": [0], "comment": "Cheaper" } }),
        )
        .await?;
    note.app.clock.advance(domain::Duration::from_millis(5));

    // Act
    let changed = note
        .reply(
            "1",
            &first.body["questions"][0]["version"],
            json!({ "reply": { "picked": [1], "comment": "Cheaper" } }),
        )
        .await?;
    let item = note.get().await?;
    let history = note.history().await?;
    let entries = note.entries().await?;

    // Assert
    expect_that!(changed.status, eq(StatusCode::OK));
    let question = &changed.body["questions"][0];
    expect_that!(question["reply"]["picked"], eq(&json!([1])));
    expect_that!(question["version"], eq(&json!(3)));
    expect_that!(question["allowed_actions"], eq(&json!(["reply"])));
    expect_that!(changed.body["version"], eq(&first.body["version"]));
    expect_that!(item["questions"][0]["reply"]["picked"], eq(&json!([1])));
    expect_that!(
        actions(&entries),
        elements_are![
            eq(&"item_created"),
            eq(&"question_asked"),
            eq(&"question_answered"),
            eq(&"reply_changed")
        ]
    );
    expect_that!(
        entries[3].1,
        eq(&json!({
            "question": 1,
            "question_text": "Which CA?",
            "reply": { "before": "Internal", "after": "Let's Encrypt" },
        }))
    );
    expect_that!(
        history["entries"][0]["phrase"],
        eq(&json!("changed the reply to a question on"))
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_same_reply_changes_nothing_and_writes_no_history() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    note.ask(json!({ "kind": "question", "text": "Which?", "choices": ["A", "B", "C"], "many": true }))
        .await?;
    note.reply(
        "1",
        &json!(1),
        json!({ "reply": { "picked": [2, 0], "comment": "Both" } }),
    )
    .await?;

    // Act
    let same = note
        .reply(
            "1",
            &json!(2),
            json!({ "reply": { "picked": [0, 2], "comment": "  Both " } }),
        )
        .await?;
    let entries = note.entries().await?;

    // Assert
    expect_that!(same.status, eq(StatusCode::OK));
    expect_that!(same.body["questions"][0]["version"], eq(&json!(2)));
    expect_that!(entries.len(), eq(3));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_reply_is_not_changed_on_a_closed_item_and_the_change_must_fit_the_question() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    note.ask(json!({ "kind": "question", "text": "Which?", "choices": ["A", "B"] }))
        .await?;
    let answered = note
        .reply("1", &json!(1), json!({ "reply": { "picked": [0] } }))
        .await?;
    let version = answered.body["questions"][0]["version"].clone();

    // Act
    let invalid = note.reply("1", &version, json!({ "reply": { "picked": [5] } })).await?;
    let closed = note
        .patch(&answered.body["version"], json!({ "state": "done" }))
        .await?;
    let on_closed = note
        .reply(
            "1",
            &closed.body["questions"][0]["version"],
            json!({ "reply": { "picked": [1] } }),
        )
        .await?;

    // Assert
    expect_that!(invalid.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(on_closed.status, eq(StatusCode::CONFLICT));
    expect_that!(on_closed.body["code"], eq(&json!("item_closed")));
    expect_that!(closed.body["questions"][0]["allowed_actions"], eq(&json!([])));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_closed_item_takes_no_questions_and_reopening_does_not_bring_withdrawn_ones_back() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    let asked = note.ask_why().await?;
    let closed = note.patch(&asked.body["version"], json!({ "state": "done" })).await?;

    // Act
    let asking = note.ask(json!({ "kind": "question", "text": "And?" })).await?;
    let replying = note
        .reply("1", &json!(2), json!({ "reply": { "comment": "x" } }))
        .await?;
    let reopened = note
        .app
        .patch(
            &note.session,
            &note.app.item_path(&note.heap, &note.key).await?,
            &closed.body["version"],
            json!({ "state": "open" }),
        )
        .await?;
    let replied_after = note
        .reply("1", &json!(2), json!({ "reply": { "comment": "x" } }))
        .await?;

    // Assert
    let withdrawn = &closed.body["questions"][0];
    expect_that!(withdrawn["state"], eq(&json!("withdrawn")));
    expect_that!(withdrawn["version"], eq(&json!(2)));
    expect_that!(withdrawn["reply"], eq(&Value::Null));
    expect_that!(withdrawn["withdrawn_by"]["display_name"], eq(&json!("Tester")));
    expect_that!(withdrawn["withdrawn_at"].is_i64(), eq(true));
    expect_that!(withdrawn["allowed_actions"], eq(&json!([])));
    expect_that!(allowed_actions(&closed.body), not(contains(eq(&"ask_question"))));
    expect_that!(asking.status, eq(StatusCode::CONFLICT));
    expect_that!(asking.body["code"], eq(&json!("item_closed")));
    expect_that!(replying.status, eq(StatusCode::CONFLICT));
    expect_that!(replying.body["code"], eq(&json!("item_closed")));
    expect_that!(reopened.body["questions"][0]["state"], eq(&json!("withdrawn")));
    expect_that!(reopened.body["questions"][0]["allowed_actions"], eq(&json!([])));
    expect_that!(reopened.body["waits_for_you"], eq(&json!(false)));
    expect_that!(replied_after.status, eq(StatusCode::CONFLICT));
    expect_that!(replied_after.body["code"], eq(&json!("question_withdrawn")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn closing_withdraws_the_open_questions_and_leaves_the_answered_one_alone() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    for text in ["First?", "Second?", "Third?"] {
        note.ask(json!({ "kind": "question", "text": text })).await?;
    }
    let answered = note
        .reply("2", &json!(1), json!({ "reply": { "comment": "Yes" } }))
        .await?;
    let id = answered.body["id"].as_str().context("no id")?;
    note.app.clock.advance(domain::Duration::from_millis(1));

    // Act
    let closed = note
        .patch(&answered.body["version"], json!({ "state": "done" }))
        .await?;
    let waiting = note.app.read(&note.session, "/api/v1/me/waiting").await?;
    let entries = note.app.audit_entries(id).await?;

    // Assert
    let states: Vec<&Value> = closed.body["questions"]
        .as_array()
        .context("no questions")?
        .iter()
        .map(|question| &question["state"])
        .collect();
    expect_that!(
        states,
        elements_are![
            eq(&&json!("withdrawn")),
            eq(&&json!("answered")),
            eq(&&json!("withdrawn"))
        ]
    );
    expect_that!(closed.body["questions"][1]["version"], eq(&json!(2)));
    expect_that!(closed.body["waits_for_you"], eq(&json!(false)));
    expect_that!(waiting["count"], eq(&json!(0)));
    expect_that!(
        actions(&entries),
        elements_are![
            eq(&"item_created"),
            eq(&"question_asked"),
            eq(&"question_asked"),
            eq(&"question_asked"),
            eq(&"question_answered"),
            eq(&"question_withdrawn"),
            eq(&"question_withdrawn"),
            eq(&"item_updated"),
        ]
    );
    expect_that!(
        entries[5].1,
        eq(&json!({ "question": 1, "question_text": "First?", "why": "closed" }))
    );
    expect_that!(
        entries[6].1,
        eq(&json!({ "question": 3, "question_text": "Third?", "why": "closed" }))
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_archived_heap_refuses_question_writes_and_offers_nothing() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    note.ask_why().await?;
    note.app.set_heap_archived(&note.heap, true).await?;

    // Act
    let asking = note.ask(json!({ "kind": "question", "text": "And?" })).await?;
    let replying = note
        .reply("1", &json!(1), json!({ "reply": { "comment": "x" } }))
        .await?;
    let read = note.get().await?;

    // Assert
    expect_that!(asking.status, eq(StatusCode::CONFLICT));
    expect_that!(asking.body["code"], eq(&json!("heap_archived")));
    expect_that!(replying.status, eq(StatusCode::CONFLICT));
    expect_that!(replying.body["code"], eq(&json!("heap_archived")));
    expect_that!(read["questions"][0]["allowed_actions"], eq(&json!([])));
    expect_that!(allowed_actions(&read), not(contains(eq(&"ask_question"))));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn someone_outside_the_team_finds_nothing() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    note.ask_why().await?;
    let (stranger, _) = note.app.register("eve@example.test").await?;

    // Act
    let asking = note
        .app
        .ask(
            &stranger,
            &note.heap,
            &note.key,
            json!({ "kind": "question", "text": "Spy" }),
        )
        .await?;
    let replying = note
        .app
        .reply(
            &stranger,
            &note.heap,
            &note.key,
            "1",
            &json!(1),
            json!({ "reply": { "comment": "x" } }),
        )
        .await?;

    // Assert
    expect_that!(asking.status, eq(StatusCode::NOT_FOUND));
    expect_that!(replying.status, eq(StatusCode::NOT_FOUND));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_member_who_is_not_an_admin_can_ask_and_reply() -> Result<()> {
    // Arrange
    let app = TestApp::start().await?;
    let (admin, _) = app.register("admin@example.test").await?;
    let (member, _) = app.register("member@example.test").await?;
    let (team, heap) = app.shared_heap(&admin).await?;
    let me = app.me(&member).await?;
    let member_id = me["user"]["id"].as_str().context("no user id")?.to_owned();
    app.add_member(&team, &member_id).await?;
    let key = app.new_item_key(&admin, &heap, json!({ "title": "Item" })).await?;

    // Act
    let asked = app
        .ask(&member, &heap, &key, json!({ "kind": "request", "text": "Please" }))
        .await?;
    let replied = app
        .reply(
            &member,
            &heap,
            &key,
            "1",
            &json!(1),
            json!({ "reply": { "picked": [0] } }),
        )
        .await?;

    // Assert
    expect_that!(asked.status, eq(StatusCode::CREATED));
    expect_that!(replied.status, eq(StatusCode::OK));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_item_has_at_most_one_hundred_questions() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    for n in 1..=100 {
        let asked = note
            .ask(json!({ "kind": "question", "text": format!("Question {n}") }))
            .await?;
        anyhow::ensure!(asked.status == StatusCode::CREATED, "question {n}: {}", asked.body);
    }

    // Act
    let one_more = note.ask(json!({ "kind": "question", "text": "One more" })).await?;

    // Assert
    expect_that!(one_more.status, eq(StatusCode::CONFLICT));
    expect_that!(one_more.body["code"], eq(&json!("too_many_questions")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_items_history_describes_the_questions_asked_and_answered() -> Result<()> {
    // Arrange
    let note = own_note().await?;
    note.app.clock.advance(domain::Duration::from_millis(1));
    note.ask(json!({
        "kind": "question",
        "text": "Which CA?",
        "choices": ["Internal", "Let's Encrypt"],
        "many": true,
    }))
    .await?;
    note.app.clock.advance(domain::Duration::from_millis(1));
    note.reply(
        "1",
        &json!(1),
        json!({ "reply": { "picked": [0, 1], "comment": "Both" } }),
    )
    .await?;

    // Act
    let history = note.history().await?;
    let entries = note.entries().await?;

    // Assert
    let answered = &history["entries"][0];
    expect_that!(answered["phrase"], eq(&json!("answered a question on")));
    expect_that!(
        answered["changes"],
        eq(&json!([
            { "field": "question", "label": "Question", "before": null, "after": "q1", "text_diff": null },
            { "field": "question_text", "label": "Question text", "before": null, "after": "Which CA?", "text_diff": null },
            { "field": "reply", "label": "Reply", "before": null, "after": "Internal, Let's Encrypt", "text_diff": null },
            { "field": "reply_comment", "label": "Comment", "before": null, "after": "Both", "text_diff": null },
        ]))
    );
    let asked = &history["entries"][1];
    expect_that!(asked["phrase"], eq(&json!("asked a question on")));
    expect_that!(
        asked["changes"],
        eq(&json!([
            { "field": "question", "label": "Question", "before": null, "after": "q1", "text_diff": null },
            { "field": "question_kind", "label": "Kind", "before": null, "after": "Question", "text_diff": null },
            { "field": "question_text", "label": "Question text", "before": null, "after": "Which CA?", "text_diff": null },
            { "field": "question_choices", "label": "Choices", "before": null, "after": "Internal, Let's Encrypt", "text_diff": null },
            { "field": "question_many", "label": "Pick any", "before": null, "after": "yes", "text_diff": null },
        ]))
    );
    expect_that!(
        actions(&entries),
        elements_are![eq(&"item_created"), eq(&"question_asked"), eq(&"question_answered")]
    );
    expect_that!(entries[2].1["reply"], eq(&json!("Internal, Let's Encrypt")));
    expect_that!(entries[1].1["question_kind"], eq(&json!("question")));
    Ok(())
}
