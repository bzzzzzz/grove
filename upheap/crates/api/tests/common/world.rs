//! A person with a heap that is open to their agents, and what the tests of items and runs do there.

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use super::{CSRF, TestApp, TestResponse, registered};

pub struct World {
    pub app: TestApp,
    pub session: String,
    /// The person's own heap, in the default set of their agents.
    pub heap: String,
    /// `team/heap` by slug, as the queue names it.
    pub heap_ref: String,
}

pub async fn world() -> Result<World> {
    let (app, session, heap) = registered().await?;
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

    /// Adds an item from `body` to the heap.
    pub async fn new_item(&self, body: Value) -> Result<Value> {
        self.app.new_item(&self.session, &self.heap, body).await
    }

    /// Has the heap prepare what is added to it.
    pub async fn prepare(&self) -> Result<()> {
        self.app
            .set_prepare(&self.session, &self.heap, true)
            .await?
            .ensure(StatusCode::OK, "prepare")?;
        Ok(())
    }

    /// Edits the item as the person, at its current version.
    pub async fn edit(&self, key: &str, body: Value) -> Result<TestResponse> {
        self.app.edit_item(&self.session, &self.heap, key, body).await
    }

    /// A task with context and `steps` steps, defined, so a turn sent now goes to done. Returns its key.
    pub async fn defined_task(&self, title: &str, steps: usize) -> Result<String> {
        let key = self
            .app
            .new_item_key(
                &self.session,
                &self.heap,
                json!({ "title": title, "description": "Why and how" }),
            )
            .await?;
        self.edit(&key, json!({ "kind": "task" }))
            .await?
            .ensure(StatusCode::OK, "to task")?;
        for n in 1..=steps {
            self.app
                .post(
                    &self.session,
                    &format!("{}/steps", self.item_path(&key).await?),
                    json!({ "title": format!("Step {n}") }),
                )
                .await?
                .ensure(StatusCode::CREATED, "step")?;
        }
        self.edit(&key, json!({ "stage": "defined" }))
            .await?
            .ensure(StatusCode::OK, "stage")?;
        Ok(key)
    }

    /// Sends the item to an agent, one stage on.
    pub async fn send_turn(&self, key: &str) -> Result<()> {
        self.send_turn_with(key, json!({ "reach": "one" })).await
    }

    pub async fn send_turn_with(&self, key: &str, body: Value) -> Result<()> {
        self.app
            .send_turn(&self.session, &self.heap, key, body)
            .await?
            .ensure(StatusCode::CREATED, "send")?;
        Ok(())
    }

    pub async fn claim(&self) -> Result<TestResponse> {
        self.app.claim(&self.session, &self.heap).await
    }

    /// Claims the next item and returns the run's ID.
    pub async fn claimed(&self) -> Result<String> {
        self.app.claimed(&self.session, &self.heap).await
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

    /// Makes the item a task in `run`, at the version it has now.
    pub async fn make_task_in_run(&self, run: &str, key: &str) -> Result<TestResponse> {
        let version = self.get(key).await?["version"].clone();
        let path = self.item_path(key).await?;
        self.in_run_at(
            run,
            Method::PATCH,
            &path,
            Some(&version),
            Some(json!({ "kind": "task" })),
        )
        .await
    }

    pub async fn add_step_in_run(&self, run: &str, key: &str) -> Result<TestResponse> {
        let path = format!("{}/steps", self.item_path(key).await?);
        self.in_run(run, Method::POST, &path, Some(json!({ "title": "Order the certs" })))
            .await
    }

    /// Another heap in the team of the person's own. Returns its ID.
    pub async fn new_heap(&self, name: &str) -> Result<String> {
        self.app.child_heap(&self.session, &self.heap, name).await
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
        let waiting = self.app.get(&self.session, "/api/v1/me/waiting").await?;
        Ok(waiting.body)
    }
}
