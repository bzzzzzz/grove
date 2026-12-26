//! What the tests of many files do as a person: make heaps and items, read their lists, and send items to an agent.

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use googletest::prelude::*;
use serde_json::{Value, json};

use super::{CSRF, TestApp, TestResponse};

/// What a member may do with a heap that isn't archived, but for the root heap of its team.
pub const HEAP_ACTIONS: [&str; 8] = [
    "rename",
    "archive",
    "edit_links",
    "edit_context",
    "edit_weights",
    "set_agents_prepare",
    "set_priority",
    "view_history",
];

impl TestApp {
    /// The body of a `GET` that must succeed.
    pub async fn read(&self, session: &str, path: &str) -> Result<Value> {
        Ok(self.get(session, path).await?.ensure(StatusCode::OK, path)?.body)
    }

    /// `method` with `version` (as the API returns it) in `If-Match`.
    pub async fn send_at(
        &self,
        method: Method,
        session: &str,
        path: &str,
        version: &Value,
        body: Option<Value>,
    ) -> Result<TestResponse> {
        let headers = [CSRF, ("if-match", &version.to_string())];
        self.send_with(method, path, Some(session), body, &headers).await
    }

    /// A request in `run`, as the CLI makes it.
    pub async fn send_in_run(
        &self,
        session: &str,
        run: &str,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<TestResponse> {
        let headers = [CSRF, ("upheap-run", run)];
        self.send_with(method, path, Some(session), body, &headers).await
    }

    pub async fn me(&self, session: &str) -> Result<Value> {
        self.read(session, "/api/v1/me").await
    }

    /// Registers a user with `email`, adds them to the team with `team_id` and returns their session.
    pub async fn register_member(&self, team_id: &str, email: &str) -> Result<String> {
        let (session, _) = self.register(email).await?;
        self.add_member(team_id, &self.user_id(&session).await?).await?;
        Ok(session)
    }

    /// The ID of the personal team of a user who is in no other team.
    pub async fn personal_team_id(&self, session: &str) -> Result<String> {
        let me = self.me(session).await?;
        Ok(me["teams"][0]["id"].as_str().context("no team")?.to_owned())
    }

    /// Makes a heap from `body` in the team with `team_id`, whatever the outcome.
    pub async fn create_heap(&self, session: &str, team_id: &str, body: Value) -> Result<TestResponse> {
        self.post(session, &format!("{}/heaps", self.team_url(team_id).await?), body)
            .await
    }

    /// Makes a heap from `body` that must succeed, and returns its ID.
    pub async fn new_heap(&self, session: &str, team_id: &str, body: Value) -> Result<String> {
        let created = self
            .create_heap(session, team_id, body)
            .await?
            .ensure(StatusCode::CREATED, "create heap")?;
        Ok(created.body["id"].as_str().context("heap has no id")?.to_owned())
    }

    pub async fn archive_heap(&self, session: &str, heap_id: &str) -> Result<()> {
        self.post_empty(session, &format!("{}/archive", self.heap_url(heap_id).await?))
            .await?
            .ensure(StatusCode::OK, "archive")?;
        Ok(())
    }

    /// Changes the heap at its current version, whatever the outcome.
    async fn edit_heap(&self, session: &str, heap_id: &str, body: Value) -> Result<TestResponse> {
        let path = self.heap_url(heap_id).await?;
        let version = self.read(session, &path).await?["version"].clone();
        self.patch(session, &path, &version, body).await
    }

    pub async fn rename_heap(&self, session: &str, heap_id: &str, name: &str) -> Result<()> {
        self.edit_heap(session, heap_id, json!({ "name": name }))
            .await?
            .ensure(StatusCode::OK, "rename")?;
        Ok(())
    }

    /// Turns the heap's `agents_prepare` setting to `on`.
    pub async fn set_prepare(&self, session: &str, heap_id: &str, on: bool) -> Result<TestResponse> {
        self.edit_heap(session, heap_id, json!({ "agents_prepare": on })).await
    }

    /// Adds an item from `body` that must succeed, and returns its key.
    pub async fn new_item_key(&self, session: &str, heap_id: &str, body: Value) -> Result<String> {
        let item = self.new_item(session, heap_id, body).await?;
        Ok(item["key"].as_str().context("item has no key")?.to_owned())
    }

    /// The heap's list, with `query` (like `?blocked=shown`, or empty).
    pub async fn items(&self, session: &str, heap_id: &str, query: &str) -> Result<Value> {
        self.read(session, &format!("{}/items{query}", self.heap_url(heap_id).await?))
            .await
    }

    /// Creates an item from `body`, whatever the outcome, and returns the heap's list after it too.
    pub async fn create_and_list(&self, session: &str, heap_id: &str, body: Value) -> Result<(TestResponse, Value)> {
        let response = self.create_item(session, heap_id, body).await?;
        let list = self.items(session, heap_id, "?reminders=shown").await?;
        Ok((response, list))
    }

    /// The heap's closed items.
    pub async fn closed_items(&self, session: &str, heap_id: &str) -> Result<Value> {
        self.items(session, heap_id, "/closed").await
    }

    /// The row of the item with `key` in the heap's list, unless it isn't listed.
    pub async fn listed_row(&self, session: &str, heap_id: &str, key: &str) -> Result<Option<Value>> {
        let list = self.items(session, heap_id, "").await?;
        Ok(["pinned", "ranked", "blocked"]
            .iter()
            .filter_map(|group| list[group].as_array())
            .flatten()
            .find(|row| row["item"]["key"] == json!(key))
            .cloned())
    }

    /// The item with `key` as the heap's list shows it.
    pub async fn listed_item(&self, session: &str, heap_id: &str, key: &str) -> Result<Value> {
        let row = self.listed_row(session, heap_id, key).await?;
        Ok(row.context("the item isn't listed")?["item"].clone())
    }

    /// The history of the heap, item or tag with ID `entity` in the heap, newest first.
    pub async fn history(&self, session: &str, heap_id: &str, entity: &str) -> Result<Value> {
        let path = format!("{}/audit?entity_id={entity}", self.heap_url(heap_id).await?);
        self.read(session, &path).await
    }

    /// Changes the item with `key` at its current version, whatever the outcome.
    pub async fn edit_item(&self, session: &str, heap_id: &str, key: &str, body: Value) -> Result<TestResponse> {
        let version = self.get_item(session, heap_id, key).await?["version"].clone();
        self.patch(session, &self.item_path(heap_id, key).await?, &version, body)
            .await
    }

    /// Asks a question on the item, or proposes or reviews, as `body` says.
    pub async fn ask(&self, session: &str, heap_id: &str, key: &str, body: Value) -> Result<TestResponse> {
        self.post(
            session,
            &format!("{}/questions", self.item_path(heap_id, key).await?),
            body,
        )
        .await
    }

    /// Changes question `number` of the item at `version`, as `body` says.
    pub async fn reply(
        &self,
        session: &str,
        heap_id: &str,
        key: &str,
        number: &str,
        version: &Value,
        body: Value,
    ) -> Result<TestResponse> {
        let path = format!("{}/questions/{number}", self.item_path(heap_id, key).await?);
        self.patch(session, &path, version, body).await
    }

    pub async fn comment(&self, session: &str, heap_id: &str, key: &str, body: Value) -> Result<TestResponse> {
        self.post(
            session,
            &format!("{}/comments", self.item_path(heap_id, key).await?),
            body,
        )
        .await
    }

    /// Sends the item to an agent, as `body` says.
    pub async fn send_turn(&self, session: &str, heap_id: &str, key: &str, body: Value) -> Result<TestResponse> {
        self.post(session, &format!("{}/turn", self.item_path(heap_id, key).await?), body)
            .await
    }

    /// Takes the item back from the agent.
    pub async fn take_back(&self, session: &str, heap_id: &str, key: &str) -> Result<TestResponse> {
        self.delete(session, &format!("{}/turn", self.item_path(heap_id, key).await?))
            .await
    }

    /// Claims the next item of the heap, whatever the outcome.
    pub async fn claim(&self, session: &str, heap_id: &str) -> Result<TestResponse> {
        let heaps = json!({ "heaps": [self.heap_ref(heap_id).await?] });
        self.post(session, "/api/v1/work/runs", heaps).await
    }

    /// Claims the next item of the heap, which must succeed, and returns the run's ID.
    pub async fn claimed(&self, session: &str, heap_id: &str) -> Result<String> {
        let claimed = self
            .claim(session, heap_id)
            .await?
            .ensure(StatusCode::CREATED, "claim")?;
        Ok(claimed.body["run"]["id"].as_str().context("no run")?.to_owned())
    }

    /// The actions of the audit entries about `entity_id`, oldest first.
    pub async fn audit_actions(&self, entity_id: &str) -> Result<Vec<String>> {
        let entries = self.audit_entries(entity_id).await?;
        Ok(entries.into_iter().map(|(action, _)| action).collect())
    }

    /// The diffs of the audit entries of `action` about `entity_id`, oldest first.
    pub async fn audit_diffs(&self, entity_id: &str, action: &str) -> Result<Vec<Value>> {
        let entries = self.audit_entries(entity_id).await?;
        Ok(entries
            .into_iter()
            .filter(|(got, _)| got == action)
            .map(|(_, diff)| diff)
            .collect())
    }
}

/// The text at `pointer` (like `/item/title`) in each row of `list` that has one, in order.
pub fn texts<'a>(list: &'a Value, pointer: &str) -> Vec<&'a str> {
    list.as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row.pointer(pointer).and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default()
}

/// The actions of audit `entries`, in order.
pub fn actions(entries: &[(String, Value)]) -> Vec<&str> {
    entries.iter().map(|(action, _)| action.as_str()).collect()
}

/// The diff of the first of audit `entries` with `action`.
pub fn diff_of<'a>(entries: &'a [(String, Value)], action: &str) -> Result<&'a Value> {
    entries
        .iter()
        .find(|(got, _)| got == action)
        .map(|(_, diff)| diff)
        .with_context(|| format!("no {action} entry"))
}

/// What an agent leaving heaps answers: whether it was done (`changed`) or only previewed, and that the turn of the
/// item with `key` is the first it takes back.
pub fn expect_takes_back(response: &TestResponse, changed: bool, key: &Value) {
    expect_that!(response.status, eq(StatusCode::OK));
    expect_that!(response.body["changed"], eq(changed));
    expect_that!(response.body["taken_back"][0]["key"], eq(key));
}

/// `body` with the fields of `extra`, which win.
pub fn with_fields(mut body: Value, extra: Value) -> Value {
    if let (Value::Object(body), Value::Object(extra)) = (&mut body, extra) {
        body.extend(extra);
    }
    body
}

/// The ID of what the API returned, or nothing.
pub fn id_of(body: &Value) -> &str {
    body["id"].as_str().unwrap_or_default()
}

/// Question `number` of the item, or `null`.
pub fn question(item: &Value, number: u64) -> &Value {
    item["questions"]
        .as_array()
        .and_then(|all| all.iter().find(|question| question["number"] == json!(number)))
        .unwrap_or(&Value::Null)
}
