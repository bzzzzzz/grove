//! The heap's ranking weights: saving them, their audit entries, and the ranking preview.

mod common;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use common::{TestApp, TestResponse};
use googletest::prelude::*;
use serde_json::{Value, json};

/// The owner's session, a teammate's session, and the shared team and heap.
struct Setup {
    app: TestApp,
    admin: String,
    member: String,
    team: String,
    heap: String,
}

async fn setup() -> Result<Setup> {
    let app = TestApp::start().await?;
    let (admin, _) = app.register("ada@example.test").await?;
    let (member, _) = app.register("bob@example.test").await?;
    let (team, heap) = app.shared_heap(&admin).await?;
    let me = app.send(Method::GET, "/api/v1/me", Some(&member), None).await?;
    let member_id = me.body["user"]["id"].as_str().context("no user")?.to_owned();
    app.add_member(&team, &member_id).await?;
    Ok(Setup {
        app,
        admin,
        member,
        team,
        heap,
    })
}

impl Setup {
    async fn heap_path(&self) -> Result<String> {
        self.app.heap_url(&self.heap).await
    }

    async fn get_heap(&self, session: &str) -> Result<TestResponse> {
        self.app
            .send(Method::GET, &self.heap_path().await?, Some(session), None)
            .await
    }

    async fn heap_version(&self) -> Result<Value> {
        Ok(self.get_heap(&self.admin).await?.body["version"].clone())
    }

    /// `PATCH …/weights` as the admin at the heap's current version.
    async fn save(&self, body: Value) -> Result<TestResponse> {
        let version = self.heap_version().await?;
        self.save_at(&self.admin, &version, body).await
    }

    async fn save_at(&self, session: &str, version: &Value, body: Value) -> Result<TestResponse> {
        let path = format!("{}/weights", self.heap_path().await?);
        self.app.patch(session, &path, version, body).await
    }

    async fn preview(&self, session: &str, body: Value) -> Result<TestResponse> {
        let path = format!("{}/ranking/preview", self.heap_path().await?);
        self.app.send(Method::POST, &path, Some(session), Some(body)).await
    }

    async fn ranked_titles(&self) -> Result<Vec<String>> {
        let list = self
            .app
            .send(
                Method::GET,
                &format!("{}/items", self.heap_path().await?),
                Some(&self.admin),
                None,
            )
            .await?;
        Ok(titles(&list.body["ranked"]))
    }

    /// The audit actions about `entity_id`, oldest first.
    async fn actions(&self, entity_id: &str) -> Result<Vec<String>> {
        Ok(self
            .app
            .audit_entries(entity_id)
            .await?
            .into_iter()
            .map(|(action, _)| action)
            .collect())
    }
}

fn titles(group: &Value) -> Vec<String> {
    group
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| entry["item"]["title"].as_str().unwrap_or_default().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn actions(log: &Value) -> Vec<&str> {
    log["entries"]
        .as_array()
        .map(|entries| entries.iter().filter_map(|e| e["action"].as_str()).collect())
        .unwrap_or_default()
}

fn preview_titles(preview: &Value) -> Vec<String> {
    preview["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|entry| entry["item"]["title"].as_str().unwrap_or_default().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[gtest]
#[tokio::test]
async fn a_heap_shows_its_weights() -> Result<()> {
    // Arrange
    let s = setup().await?;

    // Act
    let admin = s.get_heap(&s.admin).await?;
    let member = s.get_heap(&s.member).await?;

    // Assert
    let tens = json!({ "need": 10, "age": 10, "deadline": 10, "value": 10, "tags": 0 });
    expect_that!(admin.body["weights"], eq(&tens));
    expect_that!(
        admin.body["allowed_actions"],
        eq(&json!([
            "rename",
            "archive",
            "edit_links",
            "edit_context",
            "edit_weights",
            "set_agents_prepare",
            "set_priority",
            "view_history"
        ]))
    );
    expect_that!(member.body["weights"], eq(&tens));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn saving_weights_reranks_the_list() -> Result<()> {
    // Arrange
    let s = setup().await?;
    s.app
        .new_item(&s.admin, &s.heap, json!({ "title": "Urgent", "need": "critical" }))
        .await?;
    s.app
        .new_item(
            &s.admin,
            &s.heap,
            json!({ "title": "Quick win", "need": "expected", "effort": "s", "impact": "l" }),
        )
        .await?;
    let before = s.ranked_titles().await?;

    // Act
    s.save(json!({ "value": 100 })).await?;
    let after = s.ranked_titles().await?;

    // Assert
    expect_that!(before, elements_are![eq("Urgent"), eq("Quick win")]);
    expect_that!(after, elements_are![eq("Quick win"), eq("Urgent")]);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_save_that_changes_nothing_writes_nothing() -> Result<()> {
    // Arrange
    let s = setup().await?;
    let before = s.get_heap(&s.admin).await?.body;

    // Act
    let empty = s.save(json!({})).await?;
    let same = s
        .save(json!({ "need": 10, "age": 10, "deadline": 10, "value": 10 }))
        .await?;

    // Assert
    for saved in [&empty, &same] {
        expect_that!(saved.status, eq(StatusCode::OK));
        expect_that!(saved.body["heap"], eq(&before));
    }
    let heap = s.heap.clone();
    expect_that!(s.actions(&heap).await?, elements_are![eq("heap_created")]);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn weights_outside_0_to_100_are_refused_and_nothing_changes() -> Result<()> {
    // Arrange
    let s = setup().await?;
    let before = s.get_heap(&s.admin).await?.body;

    // Act
    let low = s.save(json!({ "need": -1 })).await?;
    let high = s.save(json!({ "age": 101 })).await?;

    // Assert
    for refused in [&low, &high] {
        expect_that!(refused.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
        expect_that!(refused.body["code"], eq(&json!("weight_out_of_range")));
    }
    expect_that!(s.get_heap(&s.admin).await?.body, eq(&before));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_unknown_field_is_refused() -> Result<()> {
    // Arrange
    let s = setup().await?;

    // Act
    let typo = s.save(json!({ "effort": 20 })).await?;
    let preview = s.preview(&s.admin, json!({ "effort": 20 })).await?;

    // Assert
    for refused in [&typo, &preview] {
        expect_that!(refused.body["code"], eq(&json!("invalid_body")));
    }
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_stale_heap_version_conflicts() -> Result<()> {
    // Arrange
    let s = setup().await?;
    let stale = s.heap_version().await?;
    s.save(json!({ "need": 20 })).await?;
    let missing = s
        .app
        .send(
            Method::PATCH,
            &format!("{}/weights", s.heap_path().await?),
            Some(&s.admin),
            Some(json!({})),
        )
        .await?;

    // Act
    let conflict = s.save_at(&s.admin, &stale, json!({ "need": 0 })).await?;

    // Assert
    expect_that!(conflict.status, eq(StatusCode::CONFLICT));
    expect_that!(conflict.body["code"], eq(&json!("version_conflict")));
    expect_that!(missing.status, eq(StatusCode::PRECONDITION_REQUIRED));
    expect_that!(missing.body["code"], eq(&json!("version_required")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_archived_heap_refuses_weights() -> Result<()> {
    // Arrange
    let s = setup().await?;
    let version = s.heap_version().await?;

    // Act
    s.app.set_heap_archived(&s.heap, true).await?;
    let archived = s.save_at(&s.admin, &version, json!({ "need": 20 })).await?;

    // Assert
    expect_that!(archived.status, eq(StatusCode::CONFLICT));
    expect_that!(archived.body["code"], eq(&json!("heap_archived")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_history_and_activity_name_the_weights_that_changed() -> Result<()> {
    // Arrange
    let s = setup().await?;

    // Act
    s.save(json!({ "need": 30 })).await?;
    let heap_history = s
        .app
        .send(
            Method::GET,
            &format!("{}/audit?entity_id={}", s.heap_path().await?, s.heap),
            Some(&s.admin),
            None,
        )
        .await?;
    let team_activity = s
        .app
        .send(
            Method::GET,
            &format!("{}/audit", s.app.team_url(&s.team).await?),
            Some(&s.admin),
            None,
        )
        .await?;

    // Assert
    let latest = &heap_history.body["entries"][0];
    expect_that!(latest["action"], eq(&json!("heap_updated")));
    expect_that!(
        latest["changes"],
        eq(
            &json!([{ "field": "need_weight", "label": "Need weight", "before": "10", "after": "30", "text_diff": null }])
        )
    );
    expect_that!(actions(&team_activity.body), contains(eq(&"heap_updated")));
    Ok(())
}

/// Items for the preview tests, as `(title, body)`: in default-weight order "Urgent" comes first, then "Soon".
async fn preview_items(s: &Setup) -> Result<()> {
    for (title, extra) in [
        ("Urgent", json!({ "need": "critical" })),
        ("Soon", json!({ "due": { "date": "2027-01-03", "firm": true } })),
        ("Later", json!({ "due": { "date": "2027-01-20", "firm": true } })),
        ("Plain", json!({})),
    ] {
        let mut body = json!({ "title": title });
        if let (Some(body), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
            body.extend(extra.clone());
        }
        s.app.new_item(&s.admin, &s.heap, body).await?;
    }
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_preview_without_a_draft_is_the_current_top_of_the_list() -> Result<()> {
    // Arrange
    let s = setup().await?;
    preview_items(&s).await?;
    let version = s.heap_version().await?;
    let list = s.ranked_titles().await?;

    // Act
    let preview = s.preview(&s.member, json!({})).await?;

    // Assert
    expect_that!(preview.status, eq(StatusCode::OK));
    expect_that!(preview_titles(&preview.body), eq(&list));
    for (index, entry) in preview.body["items"].as_array().context("items")?.iter().enumerate() {
        expect_that!(entry["position"], eq(&json!(index + 1)));
        expect_that!(entry["current_position"], eq(&entry["position"]));
    }
    expect_that!(s.heap_version().await?, eq(&version));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_draft_ranks_by_the_new_weights_and_saves_nothing() -> Result<()> {
    // Arrange
    let s = setup().await?;
    preview_items(&s).await?;
    let version = s.heap_version().await?;
    let list = s.ranked_titles().await?;
    let soon_now = list.iter().position(|t| t == "Soon").context("Soon")? + 1;

    // Act
    let preview = s
        .preview(
            &s.admin,
            json!({ "need": 0, "age": 0, "value": 0, "deadline": 10, "limit": 2 }),
        )
        .await?;

    // Assert
    expect_that!(preview.status, eq(StatusCode::OK));
    expect_that!(preview_titles(&preview.body), elements_are![eq("Soon"), eq("Later")]);
    expect_that!(preview.body["items"][0]["position"], eq(&json!(1)));
    expect_that!(preview.body["items"][0]["current_position"], eq(&json!(soon_now)));
    expect_that!(preview.body["items"][0]["item"]["key"].is_string(), eq(true));
    expect_that!(s.heap_version().await?, eq(&version));
    expect_that!(s.ranked_titles().await?, eq(&list));
    let heap = s.heap.clone();
    expect_that!(s.actions(&heap).await?, elements_are![eq("heap_created")]);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_tag_order_and_weight_save_with_the_weights_and_rank_the_list() -> Result<()> {
    // Arrange
    let s = setup().await?;
    let billing = s.app.new_tag_id(&s.admin, &s.heap, "billing").await?;
    let docs = s.app.new_tag_id(&s.admin, &s.heap, "docs").await?;
    for (title, tags) in [
        ("Plain", json!([])),
        ("Docs", json!([docs])),
        ("Invoices", json!([billing])),
    ] {
        s.app
            .new_item(&s.admin, &s.heap, json!({ "title": title, "tag_ids": tags }))
            .await?;
    }
    let before = s.ranked_titles().await?;
    let version = s.heap_version().await?;

    // Act
    let saved = s.save(json!({ "tags": 40, "tag_order": [billing, docs] })).await?;
    let again = s.save(json!({ "tags": 40, "tag_order": [billing, docs] })).await?;
    let list = s
        .app
        .send(
            Method::GET,
            &format!("{}/items", s.heap_path().await?),
            Some(&s.admin),
            None,
        )
        .await?;
    let history = s
        .app
        .send(
            Method::GET,
            &format!("{}/audit?entity_id={}", s.heap_path().await?, s.heap),
            Some(&s.admin),
            None,
        )
        .await?;

    // Assert
    expect_that!(before, elements_are![eq("Plain"), eq("Docs"), eq("Invoices")]);
    expect_that!(saved.status, eq(StatusCode::OK));
    expect_that!(saved.body["heap"]["weights"]["tags"], eq(&json!(40)));
    expect_that!(saved.body["heap"]["tag_order"], eq(&json!([billing, docs])));
    expect_that!(saved.body["heap"]["version"], not(eq(&version)));
    expect_that!(again.body["heap"]["version"], eq(&saved.body["heap"]["version"]));
    expect_that!(
        titles(&list.body["ranked"]),
        elements_are![eq("Invoices"), eq("Plain"), eq("Docs")]
    );
    expect_that!(
        list.body["ranked"][0]["contributors"][0]["label"],
        eq(&json!("Tagged billing"))
    );
    expect_that!(
        list.body["ranked"][2]["held_back_by"].to_string(),
        contains_substring("Tagged docs")
    );
    let fields: Vec<&Value> = history.body["entries"][0]["changes"]
        .as_array()
        .map(|changes| changes.iter().map(|c| &c["field"]).collect())
        .unwrap_or_default();
    expect_that!(
        fields,
        unordered_elements_are![eq(&&json!("tags_weight")), eq(&&json!("tag_order"))]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_tag_order_refuses_a_duplicate_and_a_tag_that_is_not_the_heaps() -> Result<()> {
    // Arrange
    let s = setup().await?;
    let billing = s.app.new_tag_id(&s.admin, &s.heap, "billing").await?;
    let stranger = uuid::Uuid::new_v4().to_string();

    // Act
    let duplicate = s.save(json!({ "tag_order": [billing, billing] })).await?;
    let unknown = s.save(json!({ "tag_order": [billing, stranger] })).await?;

    // Assert
    expect_that!(duplicate.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(duplicate.body["code"], eq(&json!("duplicate_tag")));
    expect_that!(unknown.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(unknown.body["code"], eq(&json!("tag_not_in_heap")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_preview_ranks_with_a_draft_tag_order_and_weight_and_saves_nothing() -> Result<()> {
    // Arrange
    let s = setup().await?;
    let billing = s.app.new_tag_id(&s.admin, &s.heap, "billing").await?;
    let docs = s.app.new_tag_id(&s.admin, &s.heap, "docs").await?;
    for (title, tags) in [
        ("Plain", json!([])),
        ("Docs", json!([docs])),
        ("Invoices", json!([billing])),
    ] {
        s.app
            .new_item(&s.admin, &s.heap, json!({ "title": title, "tag_ids": tags }))
            .await?;
    }
    let version = s.heap_version().await?;
    let list = s.ranked_titles().await?;
    let stranger = uuid::Uuid::new_v4().to_string();

    // Act
    let top_docs = s
        .preview(&s.member, json!({ "tags": 40, "tag_order": [docs, billing] }))
        .await?;
    let cleared = s.preview(&s.member, json!({ "tags": 40, "tag_order": [] })).await?;
    let duplicate = s.preview(&s.member, json!({ "tag_order": [docs, docs] })).await?;
    let unknown = s.preview(&s.member, json!({ "tag_order": [stranger] })).await?;

    // Assert
    expect_that!(top_docs.status, eq(StatusCode::OK));
    expect_that!(
        preview_titles(&top_docs.body),
        elements_are![eq("Docs"), eq("Plain"), eq("Invoices")]
    );
    expect_that!(preview_titles(&cleared.body), eq(&list));
    expect_that!(duplicate.body["code"], eq(&json!("duplicate_tag")));
    expect_that!(unknown.body["code"], eq(&json!("tag_not_in_heap")));
    expect_that!(s.heap_version().await?, eq(&version));
    expect_that!(s.ranked_titles().await?, eq(&list));
    Ok(())
}
