//! A person's own open note, and what they do with it.

use anyhow::Result;
use serde_json::{Value, json};

use super::{TestApp, TestResponse, id_of, note};

pub struct OwnNote {
    pub app: TestApp,
    pub session: String,
    pub heap: String,
    pub key: String,
    pub id: String,
}

pub async fn own_note() -> Result<OwnNote> {
    let (app, session, heap, key) = note().await?;
    let id = id_of(&app.get_item(&session, &heap, &key).await?).to_owned();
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

    /// The note's history, newest first.
    pub async fn history(&self) -> Result<Value> {
        self.app.history(&self.session, &self.heap, &self.id).await
    }

    /// The note's audit entries, oldest first.
    pub async fn entries(&self) -> Result<Vec<(String, Value)>> {
        self.app.audit_entries(&self.id).await
    }
}
