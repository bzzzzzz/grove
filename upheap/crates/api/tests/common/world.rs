//! A person with a heap that is open to their agents, and what the tests of items and runs do there.

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use super::{CSRF, TestApp, TestResponse};

pub struct World {
    pub app: TestApp,
    pub session: String,
    /// The person's own heap, in the default set of their agents.
    pub heap: String,
    /// `team/heap` by slug, as the queue names it.
    pub heap_ref: String,
}

pub async fn world() -> Result<World> {
    let app = TestApp::start().await?;
    let (session, heap) = app.register("ada@example.test").await?;
    app.accept_heap(&session, &heap).await?;
    let heap_ref = app.heap_ref(&heap).await?;
    Ok(World {
        app,
        session,
        heap,
        heap_ref,
    })
}

impl World {
    pub async fn item_path(&self, key: &str) -> Result<String> {
        self.app.item_path(&self.heap, key).await
    }

    pub async fn get(&self, key: &str) -> Result<Value> {
        self.app.get_item(&self.session, &self.heap, key).await
    }

    /// Edits the item as the person, at its current version.
    pub async fn edit(&self, key: &str, body: Value) -> Result<TestResponse> {
        let version = self.get(key).await?["version"].clone();
        self.app
            .patch(&self.session, &self.item_path(key).await?, &version, body)
            .await
    }

    /// A task with context and `steps` steps, defined, so a turn sent now goes to done. Returns its key.
    pub async fn defined_task(&self, title: &str, steps: usize) -> Result<String> {
        let item = self
            .app
            .new_item(
                &self.session,
                &self.heap,
                json!({ "title": title, "description": "Why and how" }),
            )
            .await?;
        let key = item["key"].as_str().context("no key")?.to_owned();
        let made = self.edit(&key, json!({ "kind": "task" })).await?;
        anyhow::ensure!(made.status == StatusCode::OK, "to task failed: {}", made.body);
        for n in 1..=steps {
            let step = self
                .app
                .send(
                    Method::POST,
                    &format!("{}/steps", self.item_path(&key).await?),
                    Some(&self.session),
                    Some(json!({ "title": format!("Step {n}") })),
                )
                .await?;
            anyhow::ensure!(step.status == StatusCode::CREATED, "step failed: {}", step.body);
        }
        let defined = self.edit(&key, json!({ "stage": "defined" })).await?;
        anyhow::ensure!(defined.status == StatusCode::OK, "stage failed: {}", defined.body);
        Ok(key)
    }

    /// Sends the item to an agent, one stage on.
    pub async fn send_turn(&self, key: &str) -> Result<()> {
        self.send_turn_with(key, json!({ "reach": "one" })).await
    }

    pub async fn send_turn_with(&self, key: &str, body: Value) -> Result<()> {
        let sent = self
            .app
            .send(
                Method::POST,
                &format!("{}/turn", self.item_path(key).await?),
                Some(&self.session),
                Some(body),
            )
            .await?;
        anyhow::ensure!(sent.status == StatusCode::CREATED, "send failed: {}", sent.body);
        Ok(())
    }

    pub async fn claim(&self) -> Result<TestResponse> {
        self.app
            .send(
                Method::POST,
                "/api/v1/work/runs",
                Some(&self.session),
                Some(json!({ "heaps": [self.heap_ref] })),
            )
            .await
    }

    /// Claims the next item and returns the run's ID.
    pub async fn claimed(&self) -> Result<String> {
        let claimed = self.claim().await?;
        anyhow::ensure!(claimed.status == StatusCode::CREATED, "claim failed: {}", claimed.body);
        Ok(claimed.body["run"]["id"].as_str().context("no run")?.to_owned())
    }

    /// A request in `run`, as the CLI makes it.
    pub async fn in_run(&self, run: &str, method: Method, path: &str, body: Option<Value>) -> Result<TestResponse> {
        self.in_run_at(run, method, path, None, body).await
    }

    /// [`World::in_run`], with the version of what it changes.
    pub async fn in_run_at(
        &self,
        run: &str,
        method: Method,
        path: &str,
        if_match: Option<&Value>,
        body: Option<Value>,
    ) -> Result<TestResponse> {
        let version = if_match.map(Value::to_string);
        let mut headers = vec![CSRF, ("upheap-run", run)];
        if let Some(version) = &version {
            headers.push(("if-match", version));
        }
        self.app
            .send_with(method, path, Some(&self.session), body, &headers)
            .await
    }

    pub async fn ask_in_run(&self, run: &str, key: &str, body: Value) -> Result<TestResponse> {
        self.in_run(
            run,
            Method::POST,
            &format!("{}/questions", self.item_path(key).await?),
            Some(body),
        )
        .await
    }

    /// The person's reply to question `number`, picking `pick`.
    pub async fn reply(&self, key: &str, number: u64, pick: u32, comment: Option<&str>) -> Result<TestResponse> {
        let item = self.get(key).await?;
        let question = item["questions"]
            .as_array()
            .and_then(|all| all.iter().find(|q| q["number"] == json!(number)))
            .context("no such question")?;
        let mut reply = json!({ "picked": [pick] });
        if let Some(comment) = comment {
            reply["comment"] = json!(comment);
        }
        self.app
            .patch(
                &self.session,
                &format!("{}/questions/{number}", self.item_path(key).await?),
                &question["version"],
                json!({ "reply": reply }),
            )
            .await
    }

    /// A task with a done turn and a live run on it. Returns the key and the run.
    pub async fn task_in_a_done_run(&self, steps: usize) -> Result<(String, String)> {
        let key = self.defined_task("Paint the fence", steps).await?;
        self.send_turn(&key).await?;
        let run = self.claimed().await?;
        Ok((key, run))
    }

    /// What waits for the person.
    pub async fn waiting(&self) -> Result<Value> {
        let waiting = self
            .app
            .send(Method::GET, "/api/v1/me/waiting", Some(&self.session), None)
            .await?;
        Ok(waiting.body)
    }
}
