//! A person's item that an agent works on, for the tests of what its run may do.

use std::ops::Deref;

use anyhow::{Context, Result};
use axum::http::StatusCode;
use googletest::prelude::*;
use serde_json::json;

use super::{TestResponse, World, id_of, world};

/// A [`World`] with an item called "Held" in the heap, sent, and a live run on it.
pub struct Held {
    world: World,
    /// The item's key.
    pub held: String,
    pub item_id: String,
    pub run: String,
    /// The run's own token.
    pub token: String,
}

/// So that a test reads `s.app` and `s.session` as it does with a [`World`].
impl Deref for Held {
    type Target = World;

    fn deref(&self) -> &World {
        &self.world
    }
}

impl Held {
    /// The item in `added` was made in the run, as its history says.
    pub async fn expect_added_in_run(&self, added: &TestResponse) -> Result<()> {
        let runs = self.app.audit_runs(id_of(&added.body)).await?;
        expect_that!(runs, eq(&vec![("item_created".to_owned(), Some(self.run.clone()))]));
        Ok(())
    }
}

pub async fn held() -> Result<Held> {
    let w = world().await?;
    let item = w.app.new_item(&w.session, &w.heap, json!({ "title": "Held" })).await?;
    let held = item["key"].as_str().context("no key")?.to_owned();
    w.send_turn(&held).await?;
    let claimed = w.claim().await?.ensure(StatusCode::CREATED, "claim")?.body;
    Ok(Held {
        held,
        item_id: item["id"].as_str().context("no id")?.to_owned(),
        run: claimed["run"]["id"].as_str().context("no run")?.to_owned(),
        token: claimed["run_token"].as_str().context("no run token")?.to_owned(),
        world: w,
    })
}
