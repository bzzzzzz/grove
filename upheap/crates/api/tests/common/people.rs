//! What several test files start from: a person with two heaps, in one team or in two, and two people with
//! one.

use anyhow::Result;
use googletest::prelude::*;
use serde_json::{Value, json};

use super::{TestApp, registered};

/// Ada, a team's admin, with two heaps in it: `first`, called "Shared", and `second`, called "Second".
pub struct TwoHeaps {
    pub app: TestApp,
    pub session: String,
    pub team: String,
    pub first: String,
    pub second: String,
}

pub async fn two_heaps() -> Result<TwoHeaps> {
    let (app, session, _) = registered().await?;
    let (team, first) = app.shared_heap(&session).await?;
    let second = app.new_heap(&session, &team, json!({ "name": "Second" })).await?;
    Ok(TwoHeaps {
        app,
        session,
        team,
        first,
        second,
    })
}

/// Ada, a team's admin, and Bob, another member of it, by their sessions, with the team's heap, called "Shared". It is
/// in neither's agent heaps yet.
pub struct TwoPeople {
    pub app: TestApp,
    pub admin: String,
    pub member: String,
    pub team: String,
    pub heap: String,
}

impl TwoPeople {
    /// The heap as the user of `session` reads it.
    pub async fn read(&self, session: &str) -> Result<Value> {
        self.app.read(session, &self.app.heap_url(&self.heap).await?).await
    }
}

pub async fn two_people() -> Result<TwoPeople> {
    let (app, admin, _) = registered().await?;
    let (team, heap) = app.shared_heap(&admin).await?;
    let member = app.register_member(&team, "bob@example.test").await?;
    Ok(TwoPeople {
        app,
        admin,
        member,
        team,
        heap,
    })
}

/// Ada with her personal heap, and a team's heap called "Shared". Returns the app, her session and the two heaps' IDs.
pub async fn own_and_shared() -> Result<(TestApp, String, String, String)> {
    let (app, session, personal) = registered().await?;
    let (_, shared) = app.shared_heap(&session).await?;
    Ok((app, session, personal, shared))
}

/// Checks that `heap`, as a row names it, is the one with ID `shared` that [`own_and_shared`] made.
pub fn expect_shared(heap: &Value, shared: &str) {
    expect_that!(heap["id"], eq(&json!(shared)));
    expect_that!(heap["team_slug"], eq(&json!("shared")));
    expect_that!(heap["team_name"], eq(&json!("Shared")));
}

/// Ada in a team with the heaps "Beta" and "Alpha", made in that order, so neither creation order nor ID order is the
/// name order. Returns the app, her session and the two heaps' IDs.
pub async fn beta_and_alpha() -> Result<(TestApp, String, String, String)> {
    let (app, session, _) = registered().await?;
    let (team, _) = app.shared_heap(&session).await?;
    let beta = app.new_heap(&session, &team, json!({ "name": "Beta" })).await?;
    let alpha = app.new_heap(&session, &team, json!({ "name": "Alpha" })).await?;
    Ok((app, session, beta, alpha))
}
