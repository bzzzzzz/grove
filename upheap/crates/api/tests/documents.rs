//! Documents of an item: publishing, versions, reading, and who may.

mod common;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use common::{CSRF, TestApp, TestResponse, actions, field_refusal, note, refusal};
use googletest::prelude::*;
use serde_json::{Value, json};
use service::IMAGE_MAX_BYTES;

const FIRST: &str = "# Plan\n\nFirst paragraph.\n\n- one\n- two\n\n```mermaid\ngraph TD; A-->B\n```\n";

async fn documents_path(app: &TestApp, heap: &str, key: &str) -> Result<String> {
    Ok(format!("{}/items/{key}/documents", app.heap_url(heap).await?))
}

async fn publish(app: &TestApp, session: &str, path: &str, title: &str, source: &str) -> Result<TestResponse> {
    app.post(session, path, json!({ "title": title, "source": source }))
        .await
}

/// An open note, and what a person does with its documents.
struct Documents {
    app: TestApp,
    session: String,
    heap: String,
    key: String,
    /// `…/items/{key}/documents`.
    path: String,
}

async fn documents() -> Result<Documents> {
    let (app, session, heap, key) = note().await?;
    let path = documents_path(&app, &heap, &key).await?;
    Ok(Documents {
        app,
        session,
        heap,
        key,
        path,
    })
}

impl Documents {
    /// Publishes a new document.
    async fn publish(&self, title: &str, source: &str) -> Result<TestResponse> {
        publish(&self.app, &self.session, &self.path, title, source).await
    }

    /// Publishes a new version of document 1.
    async fn revise(&self, title: &str, source: &str) -> Result<TestResponse> {
        publish(
            &self.app,
            &self.session,
            &format!("{}/1/versions", self.path),
            title,
            source,
        )
        .await
    }

    /// Publishes "First", with a second version "First again", and "Second".
    async fn publish_two(&self) -> Result<()> {
        self.publish("First", "One.\n").await?;
        self.publish("Second", "Two.\n").await?;
        self.revise("First again", "One, again.\n").await?;
        Ok(())
    }

    /// Makes what comes next later than what is there.
    fn tick(&self) {
        self.app.clock.advance(domain::Duration::from_millis(1));
    }

    /// Comments on document 1.
    async fn comment(&self, body: Value) -> Result<TestResponse> {
        self.comment_at("", body).await
    }

    /// Posts to the comments of document 1, with `rest` after their path.
    async fn comment_at(&self, rest: &str, body: Value) -> Result<TestResponse> {
        let path = format!("{}/1/comments{rest}", self.path);
        self.app.post(&self.session, &path, body).await
    }

    /// Reads a block's page in `version` of document 1, for `dest` (`Sec-Fetch-Dest`).
    async fn block_for(&self, dest: &str, version: u32, key: &str) -> Result<TestResponse> {
        let path = format!("{}/1/versions/{version}/blocks/{key}", self.path);
        let headers = [("sec-fetch-dest", dest)];
        self.app
            .send_with(Method::GET, &path, Some(&self.session), None, &headers)
            .await
    }

    /// Reads the documents' path with `rest` after it.
    async fn get(&self, rest: &str) -> Result<TestResponse> {
        self.app.get(&self.session, &format!("{}{rest}", self.path)).await
    }
}

fn keys(version: &Value) -> Vec<String> {
    version["blocks"]
        .as_array()
        .map(|blocks| {
            blocks
                .iter()
                .filter_map(|block| block["key"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

#[gtest]
#[tokio::test]
async fn a_document_is_published_as_version_one_with_its_blocks() -> Result<()> {
    // Arrange
    let d = documents().await?;

    // Act
    let first = d.publish("  The plan ", FIRST).await?;
    let second = d.publish("Another", "Just text.\n").await?;

    // Assert
    expect_that!(first.status, eq(StatusCode::CREATED));
    expect_that!(first.body["document"]["number"], eq(&json!(1)));
    expect_that!(first.body["number"], eq(&json!(1)));
    expect_that!(first.body["title"], eq(&json!("The plan")));
    expect_that!(first.body["source"], eq(&json!(FIRST)));
    expect_that!(first.body["created_by"]["display_name"], eq(&json!("Tester")));
    expect_that!(first.body["run_id"], eq(&Value::Null));
    expect_that!(first.body["created_label"].is_string(), eq(true));
    let kinds: Vec<&str> = first.body["blocks"]
        .as_array()
        .context("no blocks")?
        .iter()
        .filter_map(|block| block["kind"].as_str())
        .collect();
    expect_that!(
        kinds,
        elements_are![eq(&"heading"), eq(&"paragraph"), eq(&"list"), eq(&"mermaid")]
    );
    expect_that!(first.body["blocks"][1]["text"], eq(&json!("First paragraph.\n")));
    expect_that!(first.body["blocks"][0]["key"].as_str().map(str::len), some(eq(12)));
    expect_that!(second.status, eq(StatusCode::CREATED));
    expect_that!(second.body["document"]["number"], eq(&json!(2)));
    expect_that!(second.body["number"], eq(&json!(1)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn unchanged_blocks_keep_their_key_across_versions() -> Result<()> {
    // Arrange
    let d = documents().await?;
    let v1 = d.publish("Plan", "One.\n\nTwo.\n\nThree.\n").await?;

    // Act
    let v2 = d.revise("Plan", "One.\n\nTwo, edited.\n\nThree.\n").await?;
    let v3 = d.revise("Plan v3", "One.\n\nTwo, edited.\n\nThree.\n\nFour.\n").await?;
    let latest = d.get("/1").await?;
    let first = d.get("/1?version=1").await?;

    // Assert
    expect_that!(v2.status, eq(StatusCode::CREATED));
    expect_that!(v2.body["number"], eq(&json!(2)));
    expect_that!(v3.body["number"], eq(&json!(3)));
    let (k1, k2, k3) = (keys(&v1.body), keys(&v2.body), keys(&v3.body));
    expect_that!(k2[0], eq(&k1[0]));
    expect_that!(k2[1], not(eq(&k1[1])));
    expect_that!(k2[2], eq(&k1[2]));
    expect_that!(k3[..3], eq(&k2[..]));
    expect_that!(k3.len(), eq(4));
    expect_that!(latest.status, eq(StatusCode::OK));
    expect_that!(latest.body, eq(&v3.body));
    // The versions the document has grow; the version itself doesn't change.
    for field in ["number", "title", "source", "blocks", "created_at"] {
        expect_that!(first.body[field], eq(&v1.body[field]));
    }
    let numbers: Vec<&Value> = latest.body["document"]["versions"]
        .as_array()
        .context("no versions")?
        .iter()
        .map(|version| &version["number"])
        .collect();
    expect_that!(numbers, elements_are![eq(&&json!(1)), eq(&&json!(2)), eq(&&json!(3))]);
    Ok(())
}

/// Checks the documents that `publish_two` published, with their versions.
fn expect_the_two(documents: &[Value]) {
    expect_that!(documents.len(), eq(2));
    expect_that!(documents[0]["number"], eq(&json!(1)));
    expect_that!(documents[0]["versions"][0]["title"], eq(&json!("First")));
    expect_that!(documents[0]["versions"][1]["title"], eq(&json!("First again")));
    expect_that!(documents[1]["versions"].as_array().map(Vec::len), some(eq(1)));
}

#[gtest]
#[tokio::test]
async fn the_list_has_every_document_with_its_version_summaries() -> Result<()> {
    // Arrange
    let d = documents().await?;
    let empty = d.get("").await?;
    d.publish_two().await?;

    // Act
    let listed = d.get("").await?;

    // Assert
    expect_that!(empty.body, eq(&json!({ "documents": [] })));
    expect_that!(listed.status, eq(StatusCode::OK));
    let documents = listed.body["documents"].as_array().context("no documents")?;
    expect_the_two(documents);
    expect_that!(
        documents[0]["versions"][1]["created_by"]["display_name"],
        eq(&json!("Tester"))
    );
    expect_that!(documents[0]["versions"][0].get("source"), none());
    expect_that!(documents[1]["number"], eq(&json!(2)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_item_carries_its_documents_and_the_list_rows_do_not() -> Result<()> {
    // Arrange
    let d = documents().await?;
    let item_path = d.app.item_path(&d.heap, &d.key).await?;
    let fresh = d.app.get(&d.session, &item_path).await?;
    d.publish_two().await?;

    // Act
    let item = d.app.get(&d.session, &item_path).await?;
    let listed = d
        .app
        .get(&d.session, &format!("{}/items", d.app.heap_url(&d.heap).await?))
        .await?;

    // Assert
    expect_that!(fresh.body["documents"], eq(&json!([])));
    let documents = item.body["documents"].as_array().context("no documents")?;
    expect_the_two(documents);
    let rows = listed.body["ranked"].as_array().context("no rows")?;
    expect_that!(rows.is_empty(), eq(false));
    for row in rows {
        expect_that!(row["item"]["documents"], eq(&Value::Null));
    }
    Ok(())
}

#[gtest]
#[tokio::test]
async fn bad_input_is_refused_and_unknown_things_are_not_found() -> Result<()> {
    // Arrange
    let d = documents().await?;
    let path = &d.path;
    d.publish("Plan", "One.\n").await?;

    // Act
    let blank = d.publish("Plan", " \n").await?;
    let untitled = d.publish(" ", "One.\n").await?;
    let unknown_field = d
        .app
        .post(
            &d.session,
            &d.path,
            json!({ "title": "T", "source": "One.\n", "extra": 1 }),
        )
        .await?;
    let no_document = d.get("/9").await?;
    let too_big = d.get("/3000000000").await?;
    let not_a_number = d.get("/abc").await?;
    let no_version = d.get("/1?version=9").await?;
    let zero_version = d.get("/1?version=0").await?;
    let publish_on_none = publish(&d.app, &d.session, &format!("{path}/9/versions"), "T", "One.\n").await?;

    // Assert
    expect_that!(
        field_refusal(&blank),
        eq((StatusCode::UNPROCESSABLE_ENTITY, "field_empty", "source"))
    );
    expect_that!(untitled.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(untitled.body["field"], eq(&json!("title")));
    expect_that!(unknown_field.status, eq(StatusCode::BAD_REQUEST));
    expect_that!(no_document.status, eq(StatusCode::NOT_FOUND));
    expect_that!(too_big.status, eq(StatusCode::NOT_FOUND));
    expect_that!(not_a_number.status, eq(StatusCode::NOT_FOUND));
    expect_that!(no_version.status, eq(StatusCode::NOT_FOUND));
    expect_that!(zero_version.status, eq(StatusCode::BAD_REQUEST));
    expect_that!(publish_on_none.status, eq(StatusCode::NOT_FOUND));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn publishing_in_an_archived_heap_is_refused_and_reading_still_works() -> Result<()> {
    // Arrange
    let d = documents().await?;
    d.publish("Plan", "One.\n").await?;
    d.app.set_heap_archived(&d.heap, true).await?;

    // Act
    let refused = d.publish("Plan", "Two.\n").await?;
    let read = d.get("/1").await?;

    // Assert
    expect_that!(refusal(&refused), eq((StatusCode::CONFLICT, "heap_archived")));
    expect_that!(read.status, eq(StatusCode::OK));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn each_publish_writes_an_audit_entry_with_the_document_and_version() -> Result<()> {
    // Arrange
    let d = documents().await?;
    let item = d.app.read(&d.session, &d.path.replace("/documents", "")).await?;
    let id = item["id"].as_str().context("no id")?.to_owned();
    d.tick();

    // Act
    d.publish("Plan", "One.\n").await?;
    d.tick();
    d.revise("Plan 2", "Two.\n").await?;
    let entries = d.app.audit_entries(&id).await?;
    let history = d.app.history(&d.session, &d.heap, &id).await?;

    // Assert
    expect_that!(
        actions(&entries),
        elements_are![
            eq(&"item_created"),
            eq(&"document_published"),
            eq(&"document_published")
        ]
    );
    expect_that!(
        entries[1].1,
        eq(&json!({ "document": 1, "document_version": 1, "title": "Plan" }))
    );
    expect_that!(
        entries[2].1,
        eq(&json!({ "document": 1, "document_version": 2, "title": "Plan 2" }))
    );
    expect_that!(history["entries"][0]["phrase"], eq(&json!("published a document on")));
    expect_that!(history["entries"][0]["changes"][0]["after"], eq(&json!("d1")));
    Ok(())
}

impl Documents {
    /// Sends the note to an agent and claims it in a run. Returns the run's ID.
    async fn claim_run(&self) -> Result<String> {
        self.app.accept_heap(&self.session, &self.heap).await?;
        self.app
            .send_turn(&self.session, &self.heap, &self.key, json!({ "reach": "one" }))
            .await?
            .ensure(StatusCode::CREATED, "send")?;
        self.app.claimed(&self.session, &self.heap).await
    }

    /// Posts `body` to `path` in `run`.
    async fn post_in_run(&self, run: &str, path: &str, body: Value) -> Result<TestResponse> {
        self.app
            .send_in_run(&self.session, run, Method::POST, path, Some(body))
            .await
    }

    /// Adds another item to the heap and returns its key.
    async fn other_item(&self) -> Result<String> {
        self.app
            .new_item_key(&self.session, &self.heap, json!({ "title": "Another item" }))
            .await
    }
}

/// An open note, and the path of another item's documents.
async fn documents_of_two_items() -> Result<(Documents, String)> {
    let d = documents().await?;
    let other_key = d.other_item().await?;
    let other_path = documents_path(&d.app, &d.heap, &other_key).await?;
    Ok((d, other_path))
}

#[gtest]
#[tokio::test]
async fn a_run_publishes_on_its_own_item_only() -> Result<()> {
    // Arrange
    let (d, other_path) = documents_of_two_items().await?;
    let run = d.claim_run().await?;
    let versions = format!("{}/1/versions", d.path);
    let one = json!({ "title": "Plan", "source": "One.\n" });
    let two = json!({ "title": "Plan", "source": "Two.\n" });

    // Act
    let own = d.post_in_run(&run, &d.path, one.clone()).await?;
    let own_version = d.post_in_run(&run, &versions, two).await?;
    let elsewhere = d.post_in_run(&run, &other_path, one).await?;
    let read = d.get("/1?version=1").await?;
    let by_person = d.revise("Plan", "Three.\n").await?;

    // Assert
    expect_that!(own.status, eq(StatusCode::CREATED));
    expect_that!(own.body["run_id"], eq(&json!(run)));
    expect_that!(own_version.status, eq(StatusCode::CREATED));
    expect_that!(own_version.body["run_id"], eq(&json!(run)));
    expect_that!(elsewhere.body["code"], eq(&json!("run_wrong_item")));
    expect_that!(read.body["run_id"], eq(&json!(run)));
    expect_that!(by_person.body["run_id"], eq(&Value::Null));
    Ok(())
}

const BLOCKS_V1: &str = "Block A.\n\nBlock B.\n";
const BLOCKS_V2: &str = "Block A.\n\nBlock B, edited.\n";

#[gtest]
#[tokio::test]
async fn comments_make_threads_and_a_reply_to_a_reply_joins_the_root_thread() -> Result<()> {
    // Arrange
    let d = documents().await?;
    let v1 = d.publish("Plan", BLOCKS_V1).await?;
    let block_a = keys(&v1.body)[0].clone();

    // Act
    let on_block = d.comment(json!({ "body": " On A ", "block": block_a })).await?;
    let on_document = d.comment(json!({ "body": "Overall" })).await?;
    let reply = d.comment_at("/1/replies", json!({ "body": "Agreed" })).await?;
    let reply_to_reply = d.comment_at("/3/replies", json!({ "body": "Done" })).await?;
    let listed = d.get("/1/comments").await?;

    // Assert
    expect_that!(on_block.status, eq(StatusCode::CREATED));
    expect_that!(on_block.body["comments"].as_array().map(Vec::len), some(eq(1)));
    expect_that!(on_document.body["comments"].as_array().map(Vec::len), some(eq(2)));
    expect_that!(reply.status, eq(StatusCode::CREATED));
    expect_that!(reply_to_reply.status, eq(StatusCode::CREATED));
    expect_that!(listed.status, eq(StatusCode::OK));
    expect_that!(listed.body["comments"], eq(&reply_to_reply.body["comments"]));
    expect_that!(on_block.body["added"], eq(&json!(1)));
    expect_that!(on_document.body["added"], eq(&json!(2)));
    expect_that!(reply.body["added"], eq(&json!(3)));
    expect_that!(reply_to_reply.body["added"], eq(&json!(4)));
    let all = listed.body["comments"].as_array().context("no comments")?;
    expect_that!(all.len(), eq(4));
    expect_that!(all[0]["number"], eq(&json!(1)));
    expect_that!(all[0]["body"], eq(&json!("On A")));
    expect_that!(all[0]["block"], eq(&json!(block_a)));
    expect_that!(all[0]["block_text"], eq(&json!("Block A.\n")));
    expect_that!(all[0]["version"], eq(&json!(1)));
    expect_that!(all[0]["reply_to"], eq(&Value::Null));
    expect_that!(all[0]["created_by"]["display_name"], eq(&json!("Tester")));
    expect_that!(all[0]["created_label"].is_string(), eq(true));
    expect_that!(all[0]["run_id"], eq(&Value::Null));
    expect_that!(all[1]["block"], eq(&Value::Null));
    expect_that!(all[1]["block_text"], eq(&Value::Null));
    expect_that!(all[2]["reply_to"], eq(&json!(1)));
    expect_that!(all[2]["block"], eq(&Value::Null));
    expect_that!(all[3]["reply_to"], eq(&json!(1)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_comment_stays_on_its_version_and_its_block_key_is_on_the_next_when_unchanged() -> Result<()> {
    // Arrange
    let d = documents().await?;
    let v1 = d.publish("Plan", BLOCKS_V1).await?;
    let v2 = d.revise("Plan", BLOCKS_V2).await?;
    let (v1_keys, v2_keys) = (keys(&v1.body), keys(&v2.body));

    // Act
    let on_a = d
        .comment(json!({ "body": "On A", "version": 1, "block": v1_keys[0] }))
        .await?;
    let on_b = d
        .comment(json!({ "body": "On B", "version": 1, "block": v1_keys[1] }))
        .await?;
    let on_latest = d.comment(json!({ "body": "Latest", "block": v2_keys[1] })).await?;

    // Assert
    expect_that!(on_a.status, eq(StatusCode::CREATED));
    expect_that!(on_b.status, eq(StatusCode::CREATED));
    let all = on_latest.body["comments"].as_array().context("no comments")?;
    expect_that!(all[0]["block"], eq(&json!(v1_keys[0])));
    expect_that!(v2_keys.contains(&v1_keys[0]), eq(true));
    expect_that!(all[1]["block"], eq(&json!(v1_keys[1])));
    expect_that!(v2_keys.contains(&v1_keys[1]), eq(false));
    expect_that!(all[1]["block_text"], eq(&json!("Block B.\n")));
    expect_that!(all[2]["version"], eq(&json!(2)));
    expect_that!(all[2]["block_text"], eq(&json!("Block B, edited.\n")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn bad_comments_are_refused_and_unknown_things_are_not_found() -> Result<()> {
    // Arrange
    let d = documents().await?;
    let path = &d.path;
    let v1 = d.publish("Plan", BLOCKS_V1).await?;
    d.comment(json!({ "body": "First" })).await?;

    // Act
    let unknown_version = d.comment(json!({ "body": "x", "version": 5 })).await?;
    let unknown_block = d.comment(json!({ "body": "x", "block": "nope" })).await?;
    let block_of_nothing = d.comment(json!({ "body": "x", "version": 1, "block": "" })).await?;
    let blank = d.comment(json!({ "body": "  " })).await?;
    let no_comment = d.comment_at("/99/replies", json!({ "body": "x" })).await?;
    let no_document = d
        .app
        .post(&d.session, &format!("{path}/7/comments"), json!({ "body": "x" }))
        .await?;
    let list_no_document = d.get("/7/comments").await?;

    // Assert
    expect_that!(
        field_refusal(&unknown_version),
        eq((StatusCode::UNPROCESSABLE_ENTITY, "unknown_version", "version"))
    );
    expect_that!(
        field_refusal(&unknown_block),
        eq((StatusCode::UNPROCESSABLE_ENTITY, "unknown_block", "block"))
    );
    expect_that!(block_of_nothing.body["code"], eq(&json!("unknown_block")));
    expect_that!(blank.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(blank.body["field"], eq(&json!("body")));
    expect_that!(no_comment.status, eq(StatusCode::NOT_FOUND));
    expect_that!(no_document.status, eq(StatusCode::NOT_FOUND));
    expect_that!(list_no_document.status, eq(StatusCode::NOT_FOUND));
    expect_that!(keys(&v1.body).len(), eq(2));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_document_counts_its_comments_and_those_since_its_latest_version() -> Result<()> {
    // Arrange
    let d = documents().await?;
    let item_path = d.app.item_path(&d.heap, &d.key).await?;
    d.publish("Plan", BLOCKS_V1).await?;
    d.tick();
    d.comment(json!({ "body": "One" })).await?;
    d.comment_at("/1/replies", json!({ "body": "Two" })).await?;
    let before = d.app.get(&d.session, &item_path).await?;
    d.tick();

    // Act
    d.revise("Plan", BLOCKS_V2).await?;
    d.tick();
    d.comment(json!({ "body": "Three" })).await?;
    let after = d.app.get(&d.session, &item_path).await?;
    let version = d.get("/1?version=1").await?;
    let listed = d.get("").await?;

    // Assert
    expect_that!(before.body["documents"][0]["comments"], eq(&json!(2)));
    expect_that!(before.body["documents"][0]["new_comments"], eq(&json!(2)));
    expect_that!(after.body["documents"][0]["comments"], eq(&json!(3)));
    expect_that!(after.body["documents"][0]["new_comments"], eq(&json!(1)));
    expect_that!(version.body["document"]["comments"], eq(&json!(3)));
    expect_that!(version.body["document"]["new_comments"], eq(&json!(1)));
    expect_that!(listed.body["documents"][0]["comments"], eq(&json!(3)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_run_comments_on_its_own_item_and_each_comment_writes_an_audit_entry() -> Result<()> {
    // Arrange
    let d = documents().await?;
    let path = &d.path;
    let v1 = d.publish("Plan", BLOCKS_V1).await?;
    let block = keys(&v1.body)[0].clone();
    let item = d.app.get(&d.session, &d.path.replace("/documents", "")).await?;
    let id = item.body["id"].as_str().context("no id")?.to_owned();
    let run = d.claim_run().await?;

    // Act
    let by_run = d
        .post_in_run(
            &run,
            &format!("{path}/1/comments"),
            json!({ "body": "Agent", "block": block }),
        )
        .await?;
    let by_person = d.comment(json!({ "body": "Person" })).await?;
    let entries = d.app.audit_entries(&id).await?;

    // Assert
    expect_that!(by_run.status, eq(StatusCode::CREATED));
    expect_that!(by_run.body["comments"][0]["run_id"], eq(&json!(run)));
    expect_that!(by_person.body["comments"][1]["run_id"], eq(&Value::Null));
    let comment_entries: Vec<&Value> = entries
        .iter()
        .filter(|(action, _)| action == "document_comment_added")
        .map(|(_, fields)| fields)
        .collect();
    expect_that!(comment_entries.len(), eq(2));
    expect_that!(
        comment_entries[0],
        eq(&json!({ "document": 1, "comment": 1, "document_version": 1, "key": block }))
    );
    expect_that!(
        comment_entries[1],
        eq(&json!({ "document": 1, "comment": 2, "document_version": 1 }))
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn comments_since_a_version_are_the_threads_with_a_comment_made_since_it_was_published() -> Result<()> {
    // Arrange
    let d = documents().await?;
    d.publish("Plan", BLOCKS_V1).await?;
    d.comment(json!({ "body": "Before v2" })).await?;
    d.comment(json!({ "body": "Old thread" })).await?;
    d.tick();
    d.revise("Plan", BLOCKS_V2).await?;
    d.tick();
    // A reply makes its whole thread new, and a comment on the stale v1 is new too.
    d.comment_at("/2/replies", json!({ "body": "Reply" })).await?;
    d.comment(json!({ "body": "Stale page", "version": 1 })).await?;

    // Act
    let since_2 = d.get("/1/comments?since_version=2").await?;
    let since_1 = d.get("/1/comments?since_version=1").await?;
    let unknown = d.get("/1/comments?since_version=3").await?;
    let zero = d.get("/1/comments?since_version=0").await?;

    // Assert
    expect_that!(since_2.status, eq(StatusCode::OK));
    let numbers: Vec<u64> = since_2.body["comments"]
        .as_array()
        .context("no comments")?
        .iter()
        .filter_map(|comment| comment["number"].as_u64())
        .collect();
    expect_that!(numbers, eq(&vec![2, 3, 4]));
    expect_that!(since_1.body["comments"].as_array().map(Vec::len), some(eq(4)));
    expect_that!(unknown.status, eq(StatusCode::NOT_FOUND));
    expect_that!(zero.status, eq(StatusCode::BAD_REQUEST));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_run_comments_on_its_own_item_only() -> Result<()> {
    // Arrange
    let (d, other_path) = documents_of_two_items().await?;
    d.publish("Plan", "One.\n").await?;
    publish(&d.app, &d.session, &other_path, "Plan", "One.\n").await?;
    let comments = format!("{}/1/comments", d.path);
    let other_comments = format!("{other_path}/1/comments");
    d.app
        .post(&d.session, &other_comments, json!({ "body": "First" }))
        .await?;
    let run = d.claim_run().await?;

    // Act
    let own = d.post_in_run(&run, &comments, json!({ "body": "Mine" })).await?;
    let comment = d
        .post_in_run(&run, &other_comments, json!({ "body": "Theirs" }))
        .await?;
    let reply = d
        .post_in_run(
            &run,
            &format!("{other_comments}/1/replies"),
            json!({ "body": "Theirs" }),
        )
        .await?;

    // Assert
    expect_that!(own.status, eq(StatusCode::CREATED));
    expect_that!(own.body["comments"][0]["run_id"], eq(&json!(run)));
    expect_that!(comment.body["code"], eq(&json!("run_wrong_item")));
    expect_that!(reply.body["code"], eq(&json!("run_wrong_item")));
    Ok(())
}

const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4];

impl Documents {
    /// The path of the images of the item with `key`, with `rest` after it.
    async fn images(&self, key: &str, rest: &str) -> Result<String> {
        Ok(format!("{}/images{rest}", self.app.item_path(&self.heap, key).await?))
    }

    async fn upload(&self, bytes: &[u8]) -> Result<TestResponse> {
        self.upload_with(&self.key, bytes, &[CSRF]).await
    }

    /// Uploads an image to the item with `key`, with `headers`.
    async fn upload_with(&self, key: &str, bytes: &[u8], headers: &[(&str, &str)]) -> Result<TestResponse> {
        let path = self.images(key, "").await?;
        self.app
            .send_bytes(Method::POST, &path, Some(&self.session), bytes.to_vec(), headers)
            .await
    }

    /// Uploads an image and returns its address, `image:` and its hash.
    async fn uploaded(&self, bytes: &[u8]) -> Result<String> {
        let uploaded = self.upload(bytes).await?;
        Ok(uploaded.body["address"].as_str().context("no address")?.to_owned())
    }
}

fn header_of(response: &TestResponse, name: &str) -> Option<String> {
    let value = response.headers.get(name)?;
    value.to_str().ok().map(str::to_owned)
}

/// The item took the image, and took it `again` as the one it has.
fn expect_same_image(first: &TestResponse, again: &TestResponse) {
    expect_that!(first.status, eq(StatusCode::CREATED));
    expect_that!(again.status, eq(StatusCode::CREATED));
    expect_that!(again.body, eq(&first.body));
}

#[gtest]
#[tokio::test]
async fn an_image_is_uploaded_once_and_the_same_bytes_answer_the_same() -> Result<()> {
    // Arrange
    let d = documents().await?;

    // Act
    let first = d.upload(PNG).await?;
    let again = d.upload(PNG).await?;

    // Assert
    let address = first.body["address"].as_str().context("no address")?;
    expect_that!(address.len(), eq("image:".len() + 64));
    expect_same_image(&first, &again);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_svg_or_an_empty_body_is_not_an_image() -> Result<()> {
    // Arrange
    let d = documents().await?;

    // Act
    let svg = d
        .upload(b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>")
        .await?;
    let empty = d.upload(b"").await?;

    // Assert
    for refused in [svg, empty] {
        expect_that!(
            field_refusal(&refused),
            eq((StatusCode::UNPROCESSABLE_ENTITY, "unsupported_image", "image"))
        );
    }
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_image_over_the_limit_is_too_large() -> Result<()> {
    // Arrange
    let d = documents().await?;
    let mut most = PNG.to_vec();
    most.resize(IMAGE_MAX_BYTES, 0);
    let mut over = most.clone();
    over.push(0);

    // Act
    let at_limit = d.upload(&most).await?;
    let too_large = d.upload(&over).await?;

    // Assert
    expect_that!(at_limit.status, eq(StatusCode::CREATED));
    expect_that!(
        refusal(&too_large),
        eq((StatusCode::PAYLOAD_TOO_LARGE, "image_too_large"))
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_image_is_served_with_its_headers_to_a_session_without_a_csrf_header() -> Result<()> {
    // Arrange
    let d = documents().await?;
    let address = d.uploaded(PNG).await?;
    let sha = address.strip_prefix("image:").context("scheme")?;
    let path = d.images(&d.key, &format!("/{sha}")).await?;

    // Act
    let read = d.app.send_with(Method::GET, &path, Some(&d.session), None, &[]).await?;
    let unknown = d
        .app
        .get(&d.session, &d.images(&d.key, &format!("/{}", "0".repeat(64))).await?)
        .await?;
    let malformed = d.app.get(&d.session, &d.images(&d.key, "/nope").await?).await?;

    // Assert
    expect_that!(read.status, eq(StatusCode::OK));
    expect_that!(read.raw, eq(&PNG.to_vec()));
    let header = |name: &str| header_of(&read, name);
    expect_that!(header("content-type"), some(eq("image/png")));
    expect_that!(header("x-content-type-options"), some(eq("nosniff")));
    expect_that!(
        header("content-security-policy"),
        some(eq("default-src 'none'; sandbox"))
    );
    expect_that!(
        header("cache-control"),
        some(eq("private, max-age=31536000, immutable"))
    );
    expect_that!(unknown.status, eq(StatusCode::NOT_FOUND));
    expect_that!(malformed.status, eq(StatusCode::NOT_FOUND));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_image_of_one_item_is_not_found_on_another() -> Result<()> {
    // Arrange
    let d = documents().await?;
    let other_key = d.other_item().await?;
    let address = d.uploaded(PNG).await?;
    let sha = address.strip_prefix("image:").context("scheme")?;

    // Act
    let read = d
        .app
        .get(&d.session, &d.images(&other_key, &format!("/{sha}")).await?)
        .await?;

    // Assert
    expect_that!(read.status, eq(StatusCode::NOT_FOUND));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_version_may_name_images_up_to_the_limit_and_a_source_up_to_a_megabyte() -> Result<()> {
    // Arrange
    let d = documents().await?;
    let mut addresses = Vec::new();
    for n in 0..=20 {
        addresses.push(format!("![a]({})", d.uploaded(&png_with(n)).await?));
    }
    // Twenty, one of them twice.
    let most = format!("{}\n\n{}\n", addresses[..20].join("\n\n"), addresses[0]);
    let more = addresses.join("\n\n");
    let huge = "a".repeat(1_048_577);

    // Act
    let within = d.publish("Plan", &most).await?;
    let over = d.publish("Plan", &more).await?;
    let too_long = d.publish("Plan", &huge).await?;

    // Assert
    expect_that!(within.status, eq(StatusCode::CREATED));
    expect_that!(
        field_refusal(&over),
        eq((StatusCode::UNPROCESSABLE_ENTITY, "too_many_images", "source"))
    );
    expect_that!(
        field_refusal(&too_long),
        eq((StatusCode::UNPROCESSABLE_ENTITY, "field_too_long", "source"))
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_run_uploads_an_image_on_its_own_item_only() -> Result<()> {
    // Arrange
    let d = documents().await?;
    let other_key = d.other_item().await?;
    let run = d.claim_run().await?;
    let in_run = [CSRF, ("upheap-run", run.as_str())];

    // Act
    let own = d.upload_with(&d.key, PNG, &in_run).await?;
    let elsewhere = d.upload_with(&other_key, PNG, &in_run).await?;

    // Assert
    expect_that!(own.status, eq(StatusCode::CREATED));
    expect_that!(elsewhere.body["code"], eq(&json!("run_wrong_item")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_html_block_is_served_as_a_sandboxed_page_and_nothing_else_is() -> Result<()> {
    // Arrange
    let d = documents().await?;
    let source = "```rust\nlet x = 1;\n```\n\n```html\n<title>T</title><b>Hi</b>\n```\n";

    // Act
    let published = d.publish("Mockup", source).await?;
    let blocks = &published.body["blocks"];
    let code_key = blocks[0]["key"].as_str().context("code key")?;
    let frame_key = blocks[1]["key"].as_str().context("frame key")?;
    let served = d.block_for("iframe", 1, frame_key).await?;
    let in_tab = d.block_for("document", 1, frame_key).await?;
    let no_dest = d.get(&format!("/1/versions/1/blocks/{frame_key}")).await?;
    let code = d.block_for("iframe", 1, code_key).await?;
    let unknown_key = d.block_for("iframe", 1, "000000000000").await?;
    let unknown_version = d.block_for("iframe", 2, frame_key).await?;

    // Assert
    expect_that!(blocks[1]["kind"], eq(&json!("frame")));
    expect_that!(served.status, eq(StatusCode::OK));
    let header = |name: &str| header_of(&served, name);
    expect_that!(header("content-type"), some(eq("text/html; charset=utf-8")));
    expect_that!(header("x-content-type-options"), some(eq("nosniff")));
    expect_that!(
        header("content-security-policy"),
        some(eq(
            "sandbox allow-scripts; default-src 'none'; script-src 'sha256-n0jVdI9k5L2FxTKhheW+jE/pgs01mU0GBstt3K3WTPk='; style-src 'unsafe-inline'; img-src data:; frame-ancestors 'self' http://127.0.0.1:4874"
        ))
    );
    expect_that!(header("cache-control"), some(eq("private, no-cache")));
    expect_that!(header("referrer-policy"), some(eq("no-referrer")));
    expect_that!(header("x-frame-options"), none());
    let body = String::from_utf8(served.raw)?;
    expect_that!(body, starts_with("<title>T</title><b>Hi</b>\n<script>"));
    expect_that!(body, contains_substring("upheapFrameHeight"));
    expect_that!(body, not(contains_substring("```")));
    expect_that!(in_tab.status, eq(StatusCode::NOT_FOUND));
    expect_that!(no_dest.status, eq(StatusCode::NOT_FOUND));
    expect_that!(code.status, eq(StatusCode::NOT_FOUND));
    expect_that!(unknown_key.status, eq(StatusCode::NOT_FOUND));
    expect_that!(unknown_version.status, eq(StatusCode::NOT_FOUND));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_html_block_left_open_at_its_end_is_closed_before_the_height_script() -> Result<()> {
    // Arrange
    let d = documents().await?;
    let source = "```html\n<p>Notes</p><textarea>draft\n```\n";
    let published = d.publish("Mockup", source).await?;
    let frame_key = published.body["blocks"][0]["key"].as_str().context("frame key")?;

    // Act
    let served = d.block_for("iframe", 1, frame_key).await?;

    // Assert
    expect_that!(served.status, eq(StatusCode::OK));
    let body = String::from_utf8(served.raw)?;
    expect_that!(body, starts_with("<p>Notes</p><textarea>draft\n</textarea><script>"));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_html_block_over_256_kb_is_refused_with_its_line() -> Result<()> {
    // Arrange
    let d = documents().await?;
    let source = format!("Text.\n\n```html\n{}\n```\n", "x".repeat(262_144));

    // Act
    let refused = d.publish("Big", &source).await?;

    // Assert
    expect_that!(
        field_refusal(&refused),
        eq((StatusCode::UNPROCESSABLE_ENTITY, "html_too_large", "source"))
    );
    expect_that!(
        refused.body["title"].as_str(),
        some(eq("html block at line 3 is 257 KB; a block may hold at most 256 KB"))
    );
    Ok(())
}

const DIFF_V1: &str = "Intro stays.\n\nShip the web app on Friday\n\nGoes away.\n";
const DIFF_V2: &str = "Intro stays.\n\nShip the web app on Monday\n\nGoes away.\n";
const DIFF_V3: &str = "Intro stays.\n\nShip the web app on Monday\n\nBrand new.\n";

fn changes(diff: &Value) -> Vec<&str> {
    diff["blocks"]
        .as_array()
        .map(|blocks| blocks.iter().filter_map(|block| block["change"].as_str()).collect())
        .unwrap_or_default()
}

/// A document with the versions to compare.
async fn three_versions() -> Result<Documents> {
    let d = documents().await?;
    d.publish("Plan", DIFF_V1).await?;
    d.revise("Plan", DIFF_V2).await?;
    d.revise("Plan", DIFF_V3).await?;
    Ok(d)
}

/// The diff goes from one version to another, and its three blocks have these changes.
fn expect_compared(response: &TestResponse, versions: [u64; 2], blocks: [&str; 3]) {
    expect_that!(response.status, eq(StatusCode::OK));
    let compared = ["from", "to"].map(|side| response.body[side]["number"].as_u64());
    expect_that!(compared, eq(versions.map(Some)));
    expect_that!(changes(&response.body), eq(&blocks));
}

#[gtest]
#[tokio::test]
async fn a_diff_defaults_to_the_latest_version_against_the_one_before() -> Result<()> {
    // Arrange
    let d = three_versions().await?;

    // Act
    let response = d.get("/1/diff").await?;

    // Assert
    expect_compared(&response, [2, 3], ["same", "same", "changed"]);
    let changed = &response.body["blocks"][2];
    expect_that!(changed["text"], eq(&json!("Brand new.\n")));
    expect_that!(changed["old"]["text"], eq(&json!("Goes away.\n")));
    expect_that!(changed["words"], eq(&Value::Null));
    expect_that!(response.body["blocks"][0]["old"], eq(&Value::Null));
    expect_that!(response.body["blocks"][0]["words"], eq(&Value::Null));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_diff_of_an_explicit_pair_has_a_word_diff_in_a_changed_paragraph() -> Result<()> {
    // Arrange
    let d = three_versions().await?;

    // Act
    let response = d.get("/1/diff?from=1&to=3").await?;

    // Assert
    expect_compared(&response, [1, 3], ["same", "changed", "changed"]);
    let paragraph = &response.body["blocks"][1];
    expect_that!(paragraph["old"]["text"], eq(&json!("Ship the web app on Friday\n")));
    expect_that!(paragraph["words"]["pieces"].as_array().map(Vec::len), some(gt(1)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_diff_of_an_unknown_document_or_version_is_not_found() -> Result<()> {
    // Arrange
    let d = documents().await?;
    d.publish("Plan", DIFF_V1).await?;
    d.revise("Plan", DIFF_V2).await?;

    // Act
    let no_document = d.get("/9/diff").await?;
    let no_to = d.get("/1/diff?to=9").await?;

    // Assert
    expect_that!(no_document.status, eq(StatusCode::NOT_FOUND));
    expect_that!(no_to.status, eq(StatusCode::NOT_FOUND));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_diff_whose_from_is_not_older_than_to_is_refused_on_from() -> Result<()> {
    // Arrange
    let d = documents().await?;
    d.publish("Plan", DIFF_V1).await?;

    // Act
    let no_params = d.get("/1/diff").await?;
    d.revise("Plan", DIFF_V2).await?;
    let equal = d.get("/1/diff?from=2&to=2").await?;
    let reversed = d.get("/1/diff?from=2&to=1").await?;

    // Assert
    for response in [no_params, equal, reversed] {
        expect_that!(
            field_refusal(&response),
            eq((StatusCode::UNPROCESSABLE_ENTITY, "invalid_fields", "from"))
        );
    }
    Ok(())
}

/// A PNG header with `n` after it, so each `n` is a different image of 9 bytes.
fn png_with(n: u8) -> Vec<u8> {
    let mut bytes = PNG[..8].to_vec();
    bytes.push(n);
    bytes
}

#[gtest]
#[tokio::test]
async fn an_item_takes_no_new_image_past_its_count_but_takes_one_it_has() -> Result<()> {
    // Arrange
    let d = documents().await?;

    // Act
    let first = d.upload(&png_with(1)).await?;
    for n in 2..100 {
        d.upload(&png_with(n)).await?;
    }
    let last = d.upload(&png_with(100)).await?;
    let over = d.upload(&png_with(101)).await?;
    let again = d.upload(&png_with(1)).await?;

    // Assert
    expect_that!(last.status, eq(StatusCode::CREATED));
    expect_that!(refusal(&over), eq((StatusCode::CONFLICT, "too_many_item_images")));
    expect_same_image(&first, &again);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_item_takes_no_new_image_past_its_bytes_but_takes_one_it_has() -> Result<()> {
    // Arrange
    let d = documents().await?;

    // Act
    let first = d.upload(&png_with(1)).await?;
    d.app.grow_an_image(100 * 1024 * 1024 - 10).await?;
    let second = d.upload(&png_with(2)).await?;
    let again = d.upload(&png_with(1)).await?;

    // Assert
    expect_that!(refusal(&second), eq((StatusCode::CONFLICT, "item_images_too_large")));
    expect_same_image(&first, &again);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_item_has_at_most_fifty_documents() -> Result<()> {
    // Arrange
    let d = documents().await?;
    for n in 0..50 {
        let published = d.publish("Doc", &format!("Text {n}.\n")).await?;
        expect_that!(published.status, eq(StatusCode::CREATED));
    }

    // Act
    let one_more = d.publish("Doc", "One more.\n").await?;
    let new_version = d.revise("Doc", "Edited.\n").await?;

    // Assert
    expect_that!(refusal(&one_more), eq((StatusCode::CONFLICT, "too_many_documents")));
    expect_that!(new_version.status, eq(StatusCode::CREATED));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_document_has_at_most_five_hundred_versions() -> Result<()> {
    // Arrange
    let d = documents().await?;
    let path = &d.path;
    d.publish("Doc", "Version 1.\n").await?;
    let versions = format!("{path}/1/versions");
    for n in 2..=500 {
        let published = publish(&d.app, &d.session, &versions, "Doc", &format!("Version {n}.\n")).await?;
        expect_that!(published.status, eq(StatusCode::CREATED));
    }

    // Act
    let one_more = publish(&d.app, &d.session, &versions, "Doc", "Version 501.\n").await?;

    // Assert
    expect_that!(refusal(&one_more), eq((StatusCode::CONFLICT, "too_many_versions")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_version_naming_an_image_the_item_lacks_is_refused_and_nothing_is_written() -> Result<()> {
    // Arrange
    let d = documents().await?;
    let path = &d.path;
    let have = d.uploaded(PNG).await?;
    let lacked = format!("image:{}", "a".repeat(64));
    let source = format!(
        "![a]({have})\n\n![b]({lacked})\n\n![c](image:nope)\n\n`![d](image:{})`\n",
        "b".repeat(64)
    );
    let first = d.publish("Plan", &format!("![a]({have})\n")).await?;
    let versions = format!("{path}/1/versions");

    // Act
    let new_document = d.publish("Plan", &source).await?;
    let new_version = publish(&d.app, &d.session, &versions, "Plan", &source).await?;
    let listed = d.get("").await?;

    // Assert
    expect_that!(first.status, eq(StatusCode::CREATED));
    for refused in [&new_document, &new_version] {
        expect_that!(
            field_refusal(refused),
            eq((StatusCode::UNPROCESSABLE_ENTITY, "missing_image", "source"))
        );
        expect_that!(
            refused.body["title"],
            eq(&json!(format!(
                "the item has no image {lacked}\nthe item has no image image:nope"
            )))
        );
    }
    expect_that!(listed.body["documents"].as_array().map(Vec::len), some(eq(1)));
    expect_that!(
        listed.body["documents"][0]["versions"].as_array().map(Vec::len),
        some(eq(1))
    );
    Ok(())
}
