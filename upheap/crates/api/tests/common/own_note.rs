//! A person's own open note, and what they do with it.

use anyhow::{Context, Result};
use googletest::prelude::*;
use serde_json::{Value, json};

use super::{TestApp, TestResponse, id_of, key_of, registered};

pub struct OwnNote {
    pub app: TestApp,
    pub session: String,
    pub heap: String,
    pub key: String,
    pub id: String,
}

pub async fn own_note() -> Result<OwnNote> {
    own_item(json!({ "title": "Rotate the certs" })).await
}

/// [`own_note`] made from `body`.
pub async fn own_item(body: Value) -> Result<OwnNote> {
    let (app, session, heap) = registered().await?;
    let item = app.new_item(&session, &heap, body).await?;
    let (key, id) = (key_of(&item).to_owned(), id_of(&item).to_owned());
    Ok(OwnNote {
        app,
        session,
        heap,
        key,
        id,
    })
}

impl OwnNote {
    /// The note as it is now.
    pub async fn get(&self) -> Result<Value> {
        self.app.get_item(&self.session, &self.heap, &self.key).await
    }

    /// Changes the note at its current version.
    pub async fn edit(&self, body: Value) -> Result<TestResponse> {
        self.app.edit_item(&self.session, &self.heap, &self.key, body).await
    }

    /// Changes the note at `version`.
    pub async fn patch(&self, version: &Value, body: Value) -> Result<TestResponse> {
        let path = self.app.item_path(&self.heap, &self.key).await?;
        self.app.patch(&self.session, &path, version, body).await
    }

    pub async fn ask(&self, body: Value) -> Result<TestResponse> {
        self.app.ask(&self.session, &self.heap, &self.key, body).await
    }

    /// Asks the plain question "Why?", which is number 1 on a new note.
    pub async fn ask_why(&self) -> Result<TestResponse> {
        self.ask(json!({ "kind": "question", "text": "Why?" })).await
    }

    /// Changes question `number` at `version`, as `body` says.
    pub async fn reply(&self, number: &str, version: &Value, body: Value) -> Result<TestResponse> {
        self.app
            .reply(&self.session, &self.heap, &self.key, number, version, body)
            .await
    }

    pub async fn comment(&self, body: Value) -> Result<TestResponse> {
        self.app.comment(&self.session, &self.heap, &self.key, body).await
    }

    pub async fn send_turn(&self, body: Value) -> Result<TestResponse> {
        self.app.send_turn(&self.session, &self.heap, &self.key, body).await
    }

    pub async fn take_back(&self) -> Result<TestResponse> {
        self.app.take_back(&self.session, &self.heap, &self.key).await
    }

    /// Checks that the rows of the heap's list leave `field` of their items out.
    pub async fn expect_rows_without(&self, field: &str) -> Result<()> {
        let list = self.app.items(&self.session, &self.heap, "").await?;
        let rows = list["ranked"].as_array().context("no rows")?;
        expect_that!(rows.is_empty(), eq(false));
        for row in rows {
            expect_that!(row["item"][field], eq(&Value::Null), "{field}");
        }
        Ok(())
    }

    /// The note's history, newest first.
    pub async fn history(&self) -> Result<Value> {
        self.app.history(&self.session, &self.heap, &self.id).await
    }

    /// The note's audit entries, oldest first.
    pub async fn entries(&self) -> Result<Vec<(String, Value)>> {
        self.app.audit_entries(&self.id).await
    }
}
