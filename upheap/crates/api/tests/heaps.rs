//! Heaps: creating, renaming, archiving and unarchiving them.

mod common;

use anyhow::{Context, Result};
use axum::http::StatusCode;
use common::{HEAP_ACTIONS, TestApp, TestResponse, TwoPeople, id_of, names, registered, two_people};
use googletest::prelude::*;
use serde_json::{Value, json};

/// Ada, and a heap called "Ops" that she made in her personal team.
struct Ops {
    app: TestApp,
    session: String,
    heap: String,
    /// The heap's URL.
    path: String,
    created: Value,
}

impl Ops {
    /// `PATCH` on the heap at the version it was made with.
    async fn patch_new(&self, body: Value) -> Result<TestResponse> {
        self.app
            .patch(&self.session, &self.path, &self.created["version"], body)
            .await
    }

    async fn read(&self) -> Result<Value> {
        self.app.read(&self.session, &self.path).await
    }
}

/// Ada, with her personal team. Returns the app, her session and the team's ID.
async fn own_team() -> Result<(TestApp, String, String)> {
    let (app, session, _) = registered().await?;
    let team = app.personal_team_id(&session).await?;
    Ok((app, session, team))
}

async fn ops() -> Result<Ops> {
    let (app, session, team) = own_team().await?;
    let created = app
        .create_heap(&session, &team, json!({ "name": "Ops" }))
        .await?
        .ensure(StatusCode::CREATED, "create heap")?
        .body;
    let heap = id_of(&created).to_owned();
    let path = app.heap_url(&heap).await?;
    Ok(Ops {
        app,
        session,
        heap,
        path,
        created,
    })
}

#[gtest]
#[tokio::test]
async fn a_new_heap_is_listed_for_every_member_of_its_team() -> Result<()> {
    // Arrange
    let (app, session, team) = own_team().await?;

    // Act
    let created = app.create_heap(&session, &team, json!({ "name": "Ops" })).await?;
    let me = app.me(&session).await?;
    let heap = created.body["id"].as_str().context("no id")?;
    let list = app
        .get(&session, &format!("{}/items", app.heap_url(&heap).await?))
        .await?;

    // Assert
    expect_that!(created.status, eq(StatusCode::CREATED));
    expect_that!(created.body["name"], eq(&json!("Ops")));
    expect_that!(created.body["archived_at"], eq(&json!(null)));
    expect_that!(created.body["allowed_actions"], eq(&json!(HEAP_ACTIONS)));
    expect_that!(
        names(&me["teams"][0], "heaps"),
        elements_are![eq(&"Ops"), eq(&"Personal")]
    );
    expect_that!(list.status, eq(StatusCode::OK));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_archived_heap_is_read_only_until_unarchived() -> Result<()> {
    // Arrange
    let s = ops().await?;
    s.app.new_item(&s.session, &s.heap, json!({ "title": "Kept" })).await?;

    // Act
    let archived = s.app.post_empty(&s.session, &format!("{}/archive", s.path)).await?;
    let again = s.app.post_empty(&s.session, &format!("{}/archive", s.path)).await?;
    let write = s
        .app
        .create_item(&s.session, &s.heap, json!({ "title": "Refused" }))
        .await?;
    let rename = s
        .app
        .patch(&s.session, &s.path, &archived.body["version"], json!({ "name": "X" }))
        .await?;
    let list = s
        .app
        .get(&s.session, &format!("{}/items", s.app.heap_url(&s.heap).await?))
        .await?;
    let unarchived = s.app.post_empty(&s.session, &format!("{}/unarchive", s.path)).await?;
    let write_after = s
        .app
        .create_item(&s.session, &s.heap, json!({ "title": "Accepted" }))
        .await?;

    // Assert
    expect_that!(archived.status, eq(StatusCode::OK));
    expect_that!(archived.body["archived_at"], eq(&json!(common::START)));
    expect_that!(
        archived.body["allowed_actions"],
        eq(&json!(["unarchive", "set_priority", "view_history"]))
    );
    expect_that!(again.body["version"], eq(&archived.body["version"]));
    expect_that!(write.body["code"], eq(&json!("heap_archived")));
    expect_that!(rename.body["code"], eq(&json!("heap_archived")));
    expect_that!(list.status, eq(StatusCode::OK));
    expect_that!(list.body["ranked"][0]["item"]["allowed_actions"], eq(&json!([])));
    expect_that!(unarchived.body["archived_at"], eq(&json!(null)));
    expect_that!(write_after.status, eq(StatusCode::CREATED));
    let entries = s.app.audit_entries(&s.heap).await?;
    let actions: Vec<&str> = entries.iter().map(|(a, _)| a.as_str()).collect();
    expect_that!(
        actions,
        elements_are![eq(&"heap_created"), eq(&"heap_archived"), eq(&"heap_unarchived")]
    );
    expect_that!(
        entries.get(1).map(|(_, diff)| diff),
        some(eq(
            &json!({ "archived_at": { "before": null, "after": common::START } })
        ))
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn renaming_a_heap_needs_its_current_version() -> Result<()> {
    // Arrange
    let s = ops().await?;

    // Act
    let renamed = s.patch_new(json!({ "name": "Infra" })).await?;
    let stale = s.patch_new(json!({ "name": "Ops 2" })).await?;
    let fetched = s.read().await?;

    // Assert
    expect_that!(renamed.body["name"], eq(&json!("Infra")));
    expect_that!(stale.body["code"], eq(&json!("version_conflict")));
    expect_that!(fetched["name"], eq(&json!("Infra")));
    expect_that!(fetched["version"], eq(&renamed.body["version"]));
    Ok(())
}

/// The version of `heap` after one more change.
fn version_after(heap: &Value) -> Result<Value> {
    Ok(json!(heap["version"].as_u64().context("version")? + 1))
}

impl TwoPeople {
    /// `PATCH` on the heap as `session`, with `version` in `If-Match`.
    async fn patch_as(&self, session: &str, version: &Value, body: Value) -> Result<TestResponse> {
        let path = self.app.heap_url(&self.heap).await?;
        self.app.patch(session, &path, version, body).await
    }

    /// [`TwoPeople::patch_as`] the admin.
    async fn patch(&self, version: &Value, body: Value) -> Result<TestResponse> {
        self.patch_as(&self.admin, version, body).await
    }
}

#[gtest]
#[tokio::test]
async fn an_admin_sets_and_clears_the_heaps_context() -> Result<()> {
    // Arrange
    let w = two_people().await?;
    let before = w.read(&w.admin).await?;

    // Act
    let set = w
        .patch(
            &before["version"],
            json!({ "context": "  Docs are in the wiki.\n\n\tReview on GitHub.  " }),
        )
        .await?;
    let cleared = w.patch(&set.body["version"], json!({ "context": null })).await?;
    let set_again = w.patch(&cleared.body["version"], json!({ "context": "x" })).await?;
    let blanked = w
        .patch(&set_again.body["version"], json!({ "context": "  \n " }))
        .await?;

    // Assert
    expect_that!(before["context"], eq(&json!(null)));
    expect_that!(set.status, eq(StatusCode::OK));
    expect_that!(
        set.body["context"],
        eq(&json!("Docs are in the wiki.\n\n\tReview on GitHub."))
    );
    expect_that!(set.body["version"], eq(&version_after(&before)?));
    expect_that!(cleared.body["context"], eq(&json!(null)));
    expect_that!(blanked.body["context"], eq(&json!(null)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_same_context_again_changes_nothing() -> Result<()> {
    // Arrange
    let w = two_people().await?;
    let before = w.read(&w.admin).await?;
    let set = w.patch(&before["version"], json!({ "context": "Same" })).await?;
    let entries_before = w.app.audit_entries(&w.heap).await?.len();

    // Act
    let again = w.patch(&set.body["version"], json!({ "context": " Same " })).await?;
    let none = w.patch(&set.body["version"], json!({})).await?;
    let blank_when_none = {
        let cleared = w.patch(&set.body["version"], json!({ "context": null })).await?;
        w.patch(&cleared.body["version"], json!({ "context": "" })).await?.body["version"].clone()
            == cleared.body["version"]
    };

    // Assert
    expect_that!(again.status, eq(StatusCode::OK));
    expect_that!(again.body["version"], eq(&set.body["version"]));
    expect_that!(none.body["version"], eq(&set.body["version"]));
    expect_that!(w.app.audit_entries(&w.heap).await?.len(), eq(entries_before + 1));
    expect_that!(blank_when_none, eq(true));
    Ok(())
}

/// Two people with a heap that the admin changed with `body`, which is checked to make one version. Returns the heap as
/// saved after them.
async fn saved_in_one_version(body: Value) -> Result<(TwoPeople, Value)> {
    let w = two_people().await?;
    let before = w.read(&w.admin).await?;
    let saved = w.patch(&before["version"], body).await?.body;
    expect_that!(saved["version"], eq(&version_after(&before)?));
    Ok((w, saved))
}

#[gtest]
#[tokio::test]
async fn an_admin_saves_the_name_and_context_in_one_version_with_two_entries() -> Result<()> {
    // Act
    let (w, saved) = saved_in_one_version(json!({ "name": "Renamed", "context": "About it" })).await?;

    // Assert
    let entries = w.app.audit_entries(&w.heap).await?;
    let actions: Vec<&str> = entries.iter().map(|(action, _)| action.as_str()).collect();
    expect_that!(saved["name"], eq(&json!("Renamed")));
    expect_that!(saved["context"], eq(&json!("About it")));
    expect_that!(
        actions,
        elements_are![eq(&"heap_created"), eq(&"heap_updated"), eq(&"heap_context_updated")]
    );
    expect_that!(
        entries.last().map(|(_, diff)| diff),
        some(eq(&json!({ "context": { "before": null, "after": "About it" } })))
    );
    expect_that!(saved["allowed_actions"], eq(&json!(HEAP_ACTIONS)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_context_is_refused_on_an_archived_heap_too_long_or_stale() -> Result<()> {
    // Arrange
    let w = two_people().await?;
    let before = w.read(&w.admin).await?;
    let exact = "é".repeat(20_000);

    // Act
    let at_limit = w.patch(&before["version"], json!({ "context": exact })).await?;
    let too_long = w
        .patch(&at_limit.body["version"], json!({ "context": "x".repeat(20_001) }))
        .await?;
    let stale = w.patch(&before["version"], json!({ "context": "Late" })).await?;
    w.app.set_heap_archived(&w.heap, true).await?;
    let archived_current = w.read(&w.member).await?;
    let on_archived_admin = w
        .patch(&archived_current["version"], json!({ "context": "No" }))
        .await?;

    // Assert
    expect_that!(at_limit.status, eq(StatusCode::OK));
    expect_that!(too_long.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(too_long.body["field"], eq(&json!("context")));
    expect_that!(stale.body["code"], eq(&json!("version_conflict")));
    expect_that!(on_archived_admin.body["code"], eq(&json!("heap_archived")));
    expect_that!(
        archived_current["allowed_actions"],
        eq(&json!(["unarchive", "set_priority", "view_history"]))
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_admin_saves_the_heaps_links_in_order_and_the_same_list_changes_nothing() -> Result<()> {
    // Arrange
    let w = two_people().await?;
    let before = w.read(&w.admin).await?;
    let links = json!([
        { "name": " Repo ", "url": "https://github.com/x/y" },
        { "name": "Docs", "url": "http://docs.example.com/a?b=c" },
    ]);

    // Act
    let set = w.patch(&before["version"], json!({ "links": links })).await?;
    let entries_after_set = w.app.audit_entries(&w.heap).await?;
    let same = w.patch(&set.body["version"], json!({ "links": links })).await?;
    let entries_after_same = w.app.audit_entries(&w.heap).await?.len();
    let omitted = w.patch(&set.body["version"], json!({ "links": links })).await?;
    let cleared = w.patch(&omitted.body["version"], json!({ "links": [] })).await?;
    let fetched = w.read(&w.admin).await?;

    // Assert
    expect_that!(before["links"], eq(&json!([])));
    expect_that!(set.status, eq(StatusCode::OK));
    expect_that!(
        set.body["links"],
        eq(&json!([
            { "name": "Repo", "url": "https://github.com/x/y" },
            { "name": "Docs", "url": "http://docs.example.com/a?b=c" },
        ]))
    );
    expect_that!(set.body["version"], eq(&version_after(&before)?));
    expect_that!(same.body["version"], eq(&set.body["version"]));
    expect_that!(entries_after_same, eq(entries_after_set.len()));
    expect_that!(omitted.body["links"], eq(&set.body["links"]));
    expect_that!(cleared.body["links"], eq(&json!([])));
    expect_that!(fetched["links"], eq(&json!([])));
    expect_that!(
        entries_after_set.last(),
        some(eq(&(
            "heap_context_updated".to_owned(),
            json!({ "links": { "before": [], "after": [
                "Repo <https://github.com/x/y>",
                "Docs <http://docs.example.com/a?b=c>",
            ] } })
        )))
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_context_and_the_links_changed_together_share_one_entry_and_one_version() -> Result<()> {
    // Act
    let (w, _) = saved_in_one_version(
        json!({ "context": "About it", "links": [{ "name": "Repo", "url": "https://example.com" }] }),
    )
    .await?;

    // Assert
    let entries = w.app.audit_entries(&w.heap).await?;
    expect_that!(entries, len(eq(2)));
    expect_that!(
        entries.last().map(|(_, diff)| diff),
        some(eq(&json!({
            "context": { "before": null, "after": "About it" },
            "links": { "before": [], "after": ["Repo <https://example.com>"] },
        })))
    );
    Ok(())
}

/// Two people with a heap, the session of someone outside their team, and the heap as it is.
async fn heap_and_an_outsider() -> Result<(TwoPeople, String, Value)> {
    let w = two_people().await?;
    let (outsider, _) = w.app.register("outsider@example.test").await?;
    let before = w.read(&w.admin).await?;
    Ok((w, outsider, before))
}

#[gtest]
#[tokio::test]
async fn bad_links_are_refused_whole_and_so_are_links_on_an_archived_heap_or_for_outsiders() -> Result<()> {
    // Arrange
    let (w, outsider, before) = heap_and_an_outsider().await?;
    let version = &before["version"];
    let good = json!({ "name": "Repo", "url": "https://example.com" });

    // Act
    let script = w
        .patch(
            version,
            json!({ "links": [good, { "name": "Evil", "url": "javascript:alert(1)" }] }),
        )
        .await?;
    let duplicate = w
        .patch(
            version,
            json!({ "links": [good, { "name": "Repo", "url": "https://example.org" }] }),
        )
        .await?;
    let multiline = w
        .patch(
            version,
            json!({ "links": [{ "name": "a\nb", "url": "https://example.com" }] }),
        )
        .await?;
    let by_outsider = w.patch_as(&outsider, version, json!({ "links": [good] })).await?;
    let unchanged = w.read(&w.admin).await?;
    w.app.set_heap_archived(&w.heap, true).await?;
    let archived_current = w.read(&w.admin).await?;
    let on_archived = w
        .patch(&archived_current["version"], json!({ "links": [good] }))
        .await?;

    // Assert
    expect_that!(script.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(script.body["code"], eq(&json!("invalid_fields")));
    expect_that!(script.body["field"], eq(&json!("url")));
    expect_that!(duplicate.status, eq(StatusCode::UNPROCESSABLE_ENTITY));
    expect_that!(duplicate.body["code"], eq(&json!("duplicate_link_name")));
    expect_that!(duplicate.body["field"], eq(&json!("links")));
    expect_that!(multiline.body["code"], eq(&json!("field_not_single_line")));
    expect_that!(multiline.body["field"], eq(&json!("link_name")));
    expect_that!(by_outsider.status, eq(StatusCode::NOT_FOUND));
    expect_that!(unchanged["version"], eq(version));
    expect_that!(unchanged["links"], eq(&json!([])));
    expect_that!(on_archived.body["code"], eq(&json!("heap_archived")));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_context_is_on_the_heap_and_in_the_teams_heap_list_and_outsiders_get_not_found() -> Result<()> {
    // Arrange
    let (w, outsider, before) = heap_and_an_outsider().await?;
    w.patch(&before["version"], json!({ "context": "About it" })).await?;

    // Act
    let team = w.app.get(&w.member, &w.app.team_url(&w.team).await?).await?;
    let fetched = w.read(&w.member).await?;
    let hidden = w
        .patch_as(&outsider, &fetched["version"], json!({ "context": "Mine" }))
        .await?;

    // Assert
    expect_that!(fetched["context"], eq(&json!("About it")));
    let listed = team.body["heaps"]
        .as_array()
        .and_then(|heaps| heaps.iter().find(|heap| heap["id"] == fetched["id"]))
        .context("the heap in the team's list")?;
    expect_that!(listed["context"], eq(&json!("About it")));
    expect_that!(listed["allowed_actions"], eq(&json!(HEAP_ACTIONS)));
    expect_that!(hidden.status, eq(StatusCode::NOT_FOUND));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_field_the_heap_patch_does_not_have_is_refused_and_nothing_is_saved() -> Result<()> {
    // Arrange
    let s = ops().await?;

    // Act
    let renamed = s.patch_new(json!({ "name": "Infra", "colour": "red" })).await?;
    let fetched = s.read().await?;

    // Assert
    expect_that!(renamed.status, eq(StatusCode::BAD_REQUEST));
    expect_that!(fetched["name"], eq(&json!("Ops")));
    expect_that!(fetched["version"], eq(&s.created["version"]));
    Ok(())
}
