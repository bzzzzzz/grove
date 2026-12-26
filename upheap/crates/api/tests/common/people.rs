//! What several test files start from: a person with two heaps, and two people with one.

use anyhow::Result;
use serde_json::json;

use super::TestApp;

/// Ada, a team's admin, with two heaps in it: `first`, called "Shared", and `second`, called "Second".
pub struct TwoHeaps {
    pub app: TestApp,
    pub session: String,
    pub team: String,
    pub first: String,
    pub second: String,
}

pub async fn two_heaps() -> Result<TwoHeaps> {
    let app = TestApp::start().await?;
    let (session, _) = app.register("ada@example.test").await?;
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

pub async fn two_people() -> Result<TwoPeople> {
    let app = TestApp::start().await?;
    let (admin, _) = app.register("ada@example.test").await?;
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
