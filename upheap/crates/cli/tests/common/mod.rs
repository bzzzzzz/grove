//! Test harness: the real API router on in-memory SQLite, served on a localhost port, and the CLI
//! run against it with a personal token, an in-memory token store, a temporary config directory and captured output.
//!
//! Each test binary uses a different part of the harness, so unused items are expected.
#![allow(dead_code)]

use std::future::Future;
use std::io::Write;
use std::pin::Pin;
use std::process::ExitCode;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration as StdDuration;

mod round_trip;

use anyhow::{Context, Result};
use api::AppState;
use cli::{
    AgentTools, Deps, Environment, HttpClients, Interrupt, Machine, PullRequestError, PullRequests, SignIn, SignedIn,
    TokenInSight, TokenStore, TokenStoreError, Tool, ToolError, ToolReport, ToolStart, WorkDeps,
};
use domain::Duration;
use googletest::expect_that;
use googletest::prelude::{contains_substring, ends_with, eq, starts_with};
use serde_json::{Value, json};
use service::auth::NewAccount;
use service::{RandomSource, Services, SystemRandom};
use tokio::sync::mpsc::UnboundedReceiver;
#[allow(unused_imports)] // Not every test file uses it.
pub use upheap_testing::START;
use upheap_testing::{ManualClock, ScriptedKeys, TestServices};

const CSRF: (&str, &str) = ("x-csrf-protection", "1");

pub const HEAP: &str = "ada/personal";

/// One run of `work run` with Claude and no review.
pub const ONCE: &[&str] = &["work", "run", "--tool", "claude", "--no-review", "--once"];

/// Ada's personal heap, one of her agent's heaps, with three open items, keyed in the order they were added: a
/// small tagged one with a description, a large one, and one without sizes.
pub async fn ada_with_items(server: &TestServer) -> Result<(TestUser, Vec<Value>)> {
    let ada = server.register("ada", "Ada").await?;
    let tag = server
        .send(
            &ada,
            "POST",
            "/teams/ada/heaps/personal/tags",
            Some(json!({ "name": "Infra" })),
        )
        .await?;
    let items = vec![
        server
            .add_item(
                &ada,
                HEAP,
                json!({
                    "title": "Rotate the staging certs", "description": "Before they expire",
                    "effort": "s", "impact": "l", "need": "critical", "tag_ids": [tag["id"]],
                }),
            )
            .await?,
        server
            .add_item(
                &ada,
                HEAP,
                json!({ "title": "Write the migration guide", "effort": "l", "impact": "m" }),
            )
            .await?,
        server
            .add_item(&ada, HEAP, json!({ "title": "Tidy the wiki", "need": "idea" }))
            .await?,
    ];
    // A send is refused in a heap outside the agent's heaps.
    take_work_from_the_heap(server, &ada).await?;
    Ok((ada, items))
}

/// A new server with Ada, her three items ([`ada_with_items`]) and the CLI in her personal heap: how most tests start.
pub async fn ada_in_heap() -> Result<(TestServer, TestUser, Vec<Value>, TestCli)> {
    let server = TestServer::start().await?;
    let (ada, items) = ada_with_items(&server).await?;
    let cli = cli_in_heap(&server, &ada).await?;
    Ok((server, ada, items, cli))
}

/// [`ada_in_heap`], but `UPHEAP_HEAP` names no heap.
pub async fn ada_with_no_heap_set() -> Result<(TestServer, TestUser, Vec<Value>, TestCli)> {
    let (server, ada, items, mut cli) = ada_in_heap().await?;
    cli.env.heap = None;
    Ok((server, ada, items, cli))
}

/// [`ada_in_heap`], but the heap has no items or tags, and Ada's agent takes work from no heap.
pub async fn ada_in_an_empty_heap() -> Result<(TestServer, TestUser, TestCli)> {
    let (server, ada, mut cli) = ada_signed_in().await?;
    cli.env.heap = Some(HEAP.to_owned());
    Ok((server, ada, cli))
}

/// A new server with Ada, who has no items, and the CLI signed in as Ada with no heap set.
pub async fn ada_signed_in() -> Result<(TestServer, TestUser, TestCli)> {
    let server = TestServer::start().await?;
    let ada = server.register("ada", "Ada").await?;
    let cli = TestCli::signed_in(&server, &ada).await?;
    Ok((server, ada, cli))
}

/// A new server and a CLI with nobody signed in.
pub async fn signed_out() -> Result<(TestServer, TestCli)> {
    let server = TestServer::start().await?;
    let cli = TestCli::new(&server)?;
    Ok((server, cli))
}

/// Runs `command`, which names nothing to change, without and with `-q`: it says `says`. Nobody is signed in and no
/// server is set, so any request or setting lookup would fail. Returns the CLI.
pub async fn expect_nothing_to_change(command: &[&str], says: &str) -> Result<TestCli> {
    let (_server, mut cli) = signed_out().await?;
    cli.env.server = None;

    let human = cli.run(command).await;
    let quiet = cli.run(&[command, &["-q"]].concat()).await;

    expect_that!(human.stdout, eq(says));
    expect_that!(human.exited(0), eq(true));
    expect_that!((quiet.stdout.as_str(), quiet.exited(0)), eq(("", true)));
    Ok(cli)
}

/// [`ada_in_heap`], with the item at `index` changed by `patch` through the API.
pub async fn with_edited_item(index: usize, patch: Value) -> Result<(TestServer, TestUser, Vec<Value>, TestCli)> {
    let (server, ada, items, cli) = ada_in_heap().await?;
    server.edit_item(&ada, HEAP, key(&items[index])?, patch).await?;
    Ok((server, ada, items, cli))
}

/// [`ada_in_heap`], with the second item blocked by the first.
pub async fn with_a_blocked_item() -> Result<(TestServer, TestUser, Vec<Value>, TestCli)> {
    let (server, ada, items, cli) = ada_in_heap().await?;
    block_on(&server, &ada, key(&items[1])?, &items[0]).await?;
    Ok((server, ada, items, cli))
}

/// Blocks `item`, in Ada's personal heap, on `blocker` (as the API returned it).
pub async fn block_on(server: &TestServer, ada: &TestUser, item: &str, blocker: &Value) -> Result<()> {
    let patch = json!({ "state": "blocked", "blocked_by_item_id": blocker["id"] });
    server.edit_item(ada, HEAP, item, patch).await?;
    Ok(())
}

/// [`ada_in_heap`], with the key of the first item.
pub async fn with_item() -> Result<(TestServer, TestUser, TestCli, String)> {
    let (server, ada, items, cli) = ada_in_heap().await?;
    let item = key(&items[0])?.to_owned();
    Ok((server, ada, cli, item))
}

/// [`with_item`], once `upheap item <verb>` ran on the item.
pub async fn with_item_after(verb: &str) -> Result<(TestServer, TestUser, TestCli, String)> {
    let (server, ada, cli, item) = with_item().await?;
    cli.run(&["item", verb, &item]).await;
    Ok((server, ada, cli, item))
}

/// [`with_item`], with the CLI in a run on the item, with `work` as its working directory.
pub async fn with_item_in_a_run(work: &std::path::Path) -> Result<(TestServer, TestUser, TestCli, String)> {
    let server = TestServer::start().await?;
    let (ada, items) = ada_with_items(&server).await?;
    let item = key(&items[0])?.to_owned();
    let cli = cli_in_a_run(&server, &ada, &item, work).await?;
    Ok((server, ada, cli, item))
}

/// [`with_item_in_a_run`], with a file beside the run's working directory, which the run may not read.
pub struct RunBesideAFile {
    pub server: TestServer,
    pub ada: TestUser,
    pub cli: TestCli,
    pub item: String,
    /// The run's working directory, empty.
    pub work: std::path::PathBuf,
    /// The file's path. From the working directory it is `../<name>`.
    pub outside: String,
    /// Holds both, until the test ends.
    _outer: tempfile::TempDir,
}

/// A [`RunBesideAFile`] whose file is called `name` and holds `content`.
pub async fn in_a_run_beside(name: &str, content: &[u8]) -> Result<RunBesideAFile> {
    let outer = tempfile::tempdir()?;
    let work = outer.path().join("work");
    std::fs::create_dir(&work)?;
    let outside = outer.path().join(name);
    std::fs::write(&outside, content)?;
    let (server, ada, cli, item) = with_item_in_a_run(&work).await?;
    Ok(RunBesideAFile {
        server,
        ada,
        cli,
        item,
        work,
        outside: outside.to_string_lossy().into_owned(),
        _outer: outer,
    })
}

/// Checks that a file outside the working directory was refused, by the name `named`.
pub fn expect_outside_refused(refused: &Outcome, named: &str) {
    expect_that!(refused.exited(2), eq(true), "{named}");
    expect_that!(refused.stderr, contains_substring(named));
    expect_that!(refused.stderr, contains_substring("working directory"), "{named}");
}

/// Checks that the file `path`, which isn't there, was refused as the value of `flag`.
pub fn expect_unreadable(refused: &Outcome, path: &str, flag: &str) {
    expect_that!(refused.exited(2), eq(true), "{path}");
    expect_that!(
        refused.stderr,
        contains_substring(format!("can't read {path} for {flag}"))
    );
}

/// What `item show` says of `item`, and what it prints with `--json`.
pub async fn show_item(cli: &TestCli, item: &str) -> Result<(Outcome, Value)> {
    let shown = cli.run(&["item", "show", item]).await;
    let json = cli.run(&["item", "show", item, "--json"]).await;
    Ok((shown, serde_json::from_str(&json.stdout)?))
}

/// Checks that a command on an item that isn't there points to the list of items.
pub fn expect_unknown_item(refused: &Outcome) {
    expect_that!(refused.exited(4), eq(true));
    expect_that!(refused.stderr, contains_substring("upheap item list"));
}

/// Checks that each of `runs` went well, and that the rows of `item`'s `list` have `texts` in `field`, in this order.
pub fn expect_texts(runs: &[&Outcome], item: &Value, (list, field): (&str, &str), texts: &[&str]) {
    for (index, run) in runs.iter().enumerate() {
        expect_that!(run.exited(0), eq(true), "{list} {index}");
    }
    for (index, text) in texts.iter().enumerate() {
        expect_that!(item[list][index][field], eq(*text), "{list} {index}");
    }
}

/// Checks that a change to the closed item `key` was refused with how to reopen it, and with `--json` as the problem.
pub fn expect_closed(refused: &Outcome, as_json: &Outcome, key: &str) -> Result<()> {
    expect_that!(refused.exited(3), eq(true));
    expect_that!(refused.stderr, contains_substring("(item_closed)"));
    expect_that!(
        refused.stderr,
        ends_with(format!(
            "hint: reopen it first with `upheap item reopen ada/personal/{key}`\n"
        ))
    );
    let problem: Value = serde_json::from_str(&as_json.stderr)?;
    expect_that!(problem["code"], eq("item_closed"));
    Ok(())
}

/// Checks that `item add` said it added `what`, such as `task "Rotate certs"`, and returns the new item's key.
pub fn expect_added<'a>(added: &'a Outcome, what: &str) -> Result<&'a str> {
    expect_that!(added.exited(0), eq(true), "{what}");
    expect_that!(added.stderr, eq(""), "{what}");
    expect_that!(added.stdout, starts_with(format!("Added {what} (")));
    let (_, rest) = added.stdout.split_once(" (").context("a key in the output")?;
    let (key, _) = rest.split_once(')').context("the key's end")?;
    Ok(key)
}

/// A server with Ada and her items, the first of which is a task. Returns the first item's key too.
pub async fn with_task() -> Result<(TestServer, TestUser, Vec<Value>, String)> {
    let server = TestServer::start().await?;
    let (ada, items) = ada_with_items(&server).await?;
    let task = key(&items[0])?.to_owned();
    server.edit_item(&ada, HEAP, &task, json!({ "kind": "task" })).await?;
    Ok((server, ada, items, task))
}

/// A server with Ada and a heap that prepares every new note, but no agent that takes work from it yet.
pub async fn with_preparing_heap() -> Result<(TestServer, TestUser)> {
    let server = TestServer::start().await?;
    let ada = server.register("ada", "Ada").await?;
    change_heap(&server, &ada, HEAP, json!({ "agents_prepare": true })).await?;
    Ok((server, ada))
}

/// Puts Ada's personal heap among her default heaps, the ones her agents take work from.
pub async fn take_work_from_the_heap(server: &TestServer, ada: &TestUser) -> Result<()> {
    server.send(ada, "PUT", "/teams/ada/heaps/personal/agent", None).await?;
    Ok(())
}

/// Adds the note "Rotate the certs" to Ada's personal heap, and signs the CLI in there. Returns the note's key too.
pub async fn with_a_note(server: &TestServer, ada: &TestUser) -> Result<(TestCli, String)> {
    let note = add_note(server, ada, "Rotate the certs").await?;
    Ok((cli_in_heap(server, ada).await?, note))
}

/// Makes the heap `ada/house`, named House.
pub async fn add_house(server: &TestServer, ada: &TestUser) -> Result<()> {
    server
        .send(ada, "POST", "/teams/ada/heaps", Some(json!({ "name": "House" })))
        .await?;
    Ok(())
}

/// Names no heap to the CLI any more, and makes Ada's personal heap its default.
pub async fn with_personal_as_default(cli: &mut TestCli) {
    cli.env.heap = None;
    cli.run(&["heap", "use", "personal"]).await;
}

/// Adds a note to Ada's personal heap, and returns its key.
pub async fn add_note(server: &TestServer, ada: &TestUser, title: &str) -> Result<String> {
    let note = server.add_item(ada, HEAP, json!({ "title": title })).await?;
    Ok(key(&note)?.to_owned())
}

/// Adds a step to `task`, in Ada's personal heap, through the API.
pub async fn add_step(server: &TestServer, user: &TestUser, task: &str, title: &str) -> Result<Value> {
    server
        .send(
            user,
            "POST",
            &format!("/teams/ada/heaps/personal/items/{task}/steps"),
            Some(json!({ "title": title })),
        )
        .await
}

/// Replies to question `number` of `item`, in Ada's personal heap, through the API.
pub async fn reply(server: &TestServer, user: &TestUser, item: &str, number: u32, reply: Value) -> Result<Value> {
    server
        .send_with(
            user,
            "PATCH",
            &format!("/teams/ada/heaps/personal/items/{item}/questions/{number}"),
            Some(json!({ "reply": reply })),
            &[("if-match", "1")],
        )
        .await
}

/// Sends `item`, in Ada's personal heap, to an agent for one stage.
pub async fn send_to_agent(server: &TestServer, user: &TestUser, item: &str) -> Result<()> {
    send_to_agent_in(server, user, HEAP, item).await
}

/// [`send_to_agent`], for an item in `heap` (`team/slug`).
async fn send_to_agent_in(server: &TestServer, user: &TestUser, heap: &str, item: &str) -> Result<()> {
    let (team, slug) = heap.split_once('/').context("a heap is team/slug")?;
    server
        .send(
            user,
            "POST",
            &format!("/teams/{team}/heaps/{slug}/items/{item}/turn"),
            Some(json!({ "accept_heap": true, "reach": "one" })),
        )
        .await?;
    Ok(())
}

/// Takes `item`, in Ada's personal heap, back from the agent.
pub async fn take_back(server: &TestServer, user: &TestUser, item: &str) -> Result<()> {
    server
        .send(
            user,
            "DELETE",
            &format!("/teams/ada/heaps/personal/items/{item}/turn"),
            None,
        )
        .await?;
    Ok(())
}

/// Writes `text` to a file in `dir` and returns its path.
pub fn file(dir: &tempfile::TempDir, name: &str, text: &str) -> Result<String> {
    let path = dir.path().join(name);
    std::fs::write(&path, text)?;
    Ok(path.to_string_lossy().into_owned())
}

pub fn key(item: &Value) -> Result<&str> {
    item["key"].as_str().context("item has a key")
}

/// The CLI signed in as `user`, working in Ada's personal heap through `UPHEAP_HEAP`.
pub async fn cli_in_heap(server: &TestServer, user: &TestUser) -> Result<TestCli> {
    let mut cli = TestCli::signed_in(server, user).await?;
    cli.env.heap = Some(HEAP.to_owned());
    Ok(cli)
}

/// A CLI in a run claimed on `item`, with `working_dir` as its working directory.
pub async fn cli_in_a_run(
    server: &TestServer,
    user: &TestUser,
    item: &str,
    working_dir: &std::path::Path,
) -> Result<TestCli> {
    cli_in_a_run_in(server, user, HEAP, item, working_dir).await
}

/// A CLI in a run claimed on `item` in `heap` (`team/slug`), with `working_dir` as its working directory.
pub async fn cli_in_a_run_in(
    server: &TestServer,
    user: &TestUser,
    heap: &str,
    item: &str,
    working_dir: &std::path::Path,
) -> Result<TestCli> {
    send_to_agent_in(server, user, heap, item).await?;
    let mut cli = TestCli::signed_in(server, user).await?;
    cli.env.heap = Some(heap.to_owned());
    cli.accept_and_claim(heap).await;
    cli.env.working_dir = Some(working_dir.to_path_buf());
    Ok(cli)
}

pub fn lines_with<'a>(text: &'a str, needle: &str) -> Vec<&'a str> {
    text.lines().filter(|line| line.contains(needle)).collect()
}

/// Patches the heap at `heap` (`team/slug`) as `user`, at its current version.
pub async fn change_heap(server: &TestServer, user: &TestUser, heap: &str, patch: Value) -> Result<()> {
    let (team, slug) = heap.split_once('/').context("a heap is team/slug")?;
    let path = format!("/teams/{team}/heaps/{slug}");
    let current = server.send(user, "GET", &path, None).await?;
    server
        .send_with(
            user,
            "PATCH",
            &path,
            Some(patch),
            &[("if-match", &current["version"].to_string())],
        )
        .await?;
    Ok(())
}

/// The server, listening on a free localhost port until the test ends.
pub struct TestServer {
    /// `http://127.0.0.1:<port>`.
    pub url: String,
    http: reqwest::Client,
    clock: Arc<ManualClock>,
    /// How many heartbeats the server has heard: answered `204`.
    heard: Arc<AtomicUsize>,
    services: Services,
    /// The server's database, which `Drop` checks survives a round trip through a graph.
    db: store::DatabaseConnection,
}

impl Drop for TestServer {
    /// Writes the database to a graph, rebuilds a fresh one from it and compares the two (round_trip.rs). It runs on a
    /// thread of its own, as `drop` can't wait inside the test's runtime, and fails the test when the check does. Not
    /// while the test is already failing, which would abort the process.
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        let db = self.db.clone();
        let checked = std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(round_trip::check(&db))
        })
        .join();
        match checked {
            Ok(Ok(())) => {}
            Ok(Err(error)) => panic!("the database doesn't survive a round trip through a graph: {error:#}"),
            Err(_) => panic!("the round trip check of the database panicked"),
        }
    }
}

/// A registered user, signed in to the web app.
pub struct TestUser {
    pub username: String,
    pub session: String,
}

/// Counts the heartbeats the server answers `204`, so a test can wait for one it has heard.
async fn count_heard_heartbeats(
    heard: Arc<AtomicUsize>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let is_heartbeat = request.method() == axum::http::Method::POST && request.uri().path().ends_with("/heartbeat");
    let response = next.run(request).await;
    if is_heartbeat && response.status() == axum::http::StatusCode::NO_CONTENT {
        heard.fetch_add(1, Ordering::SeqCst);
    }
    response
}

impl TestServer {
    pub async fn start() -> Result<Self> {
        Self::start_drawing(Arc::new(SystemRandom)).await
    }

    /// [`TestServer::start`], where new items draw their keys from `keys`.
    pub async fn start_with_keys(keys: Arc<ScriptedKeys>) -> Result<Self> {
        Self::start_drawing(keys).await
    }

    async fn start_drawing(random: Arc<dyn RandomSource>) -> Result<Self> {
        let TestServices { services, clock, db } = TestServices::new(random, "http://localhost").await?;
        let router = api::router(AppState {
            services: services.clone(),
        });
        let heard = Arc::new(AtomicUsize::new(0));
        let counted = heard.clone();
        let router = router.layer(axum::middleware::from_fn(move |request, next| {
            count_heard_heartbeats(counted.clone(), request, next)
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}", listener.local_addr()?);
        tokio::spawn(async move { axum::serve(listener, router).await });
        Ok(Self {
            url,
            http: local_client()?,
            clock,
            heard,
            services,
            db,
        })
    }

    /// How many heartbeats the server has heard so far.
    pub fn heard_heartbeats(&self) -> usize {
        self.heard.load(Ordering::SeqCst)
    }

    /// Moves the server's clock on by `by`. Tokens signed in before it may have expired by then.
    pub fn advance(&self, by: Duration) {
        self.clock.advance(by);
    }

    /// Registers `username` with the display name `display_name`, and signs them in to the web app.
    pub async fn register(&self, username: &str, display_name: &str) -> Result<TestUser> {
        let email = format!("{username}@example.test");
        let user = self
            .services
            .create_account(NewAccount {
                email: &email,
                username,
                display_name,
            })
            .await?;
        let grant = self.services.start_session(user.id).await?;
        Ok(TestUser {
            username: username.to_owned(),
            session: grant.token.expose().to_owned(),
        })
    }

    /// Makes a personal token for `user` that never expires, and returns its secret: what `UPHEAP_TOKEN` holds.
    pub async fn personal_token(&self, user: &TestUser) -> Result<String> {
        let made = self
            .send(
                user,
                "POST",
                "/me/personal-tokens",
                Some(json!({ "name": "test", "expires_in": "never" })),
            )
            .await?;
        Ok(made["secret"].as_str().context("no secret")?.to_owned())
    }

    /// Sends a request to `/api/v1<path>` as `user`'s web session, and returns the JSON body (`Null` when empty).
    /// Fails unless the answer is a success.
    pub async fn send(&self, user: &TestUser, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
        self.send_with(user, method, path, body, &[]).await
    }

    pub async fn send_with(
        &self,
        user: &TestUser,
        method: &str,
        path: &str,
        body: Option<Value>,
        headers: &[(&str, &str)],
    ) -> Result<Value> {
        let mut request = self
            .http
            .request(method.parse()?, format!("{}/api/v1{path}", self.url))
            .header(CSRF.0, CSRF.1)
            .header("cookie", format!("heap_session={}", user.session));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await?;
        let status = response.status();
        let text = response.text().await?;
        anyhow::ensure!(status.is_success(), "{method} {path} failed with {status}: {text}");
        Ok(if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text)?
        })
    }

    /// Adds an item to `heap` (`team/heap`) as `user`, and returns it.
    pub async fn add_item(&self, user: &TestUser, heap: &str, body: Value) -> Result<Value> {
        let (team, heap) = heap.split_once('/').context("heap is team/heap")?;
        let mut body = body;
        if let Value::Object(fields) = &mut body {
            fields.entry("need").or_insert_with(|| Value::from("expected"));
        }
        self.send(user, "POST", &format!("/teams/{team}/heaps/{heap}/items"), Some(body))
            .await
    }

    /// The item with `key` in `heap` (`team/heap`), as `user` reads it.
    pub async fn read_item(&self, user: &TestUser, heap: &str, key: &str) -> Result<Value> {
        let (team, heap) = heap.split_once('/').context("heap is team/heap")?;
        self.send(user, "GET", &format!("/teams/{team}/heaps/{heap}/items/{key}"), None)
            .await
    }

    /// Changes the item with `key` in `heap` (`team/heap`) as `user`: sends `patch` with the item's current version.
    pub async fn edit_item(&self, user: &TestUser, heap: &str, key: &str, patch: Value) -> Result<Value> {
        let (team, heap_slug) = heap.split_once('/').context("heap is team/heap")?;
        let version = self.read_item(user, heap, key).await?["version"].to_string();
        self.send_with(
            user,
            "PATCH",
            &format!("/teams/{team}/heaps/{heap_slug}/items/{key}"),
            Some(patch),
            &[("if-match", &version)],
        )
        .await
    }

    /// Moves `item` (as the API returned it) of `heap` to `state` as `user`.
    pub async fn set_state(&self, user: &TestUser, heap: &str, item: &Value, state: &str) -> Result<Value> {
        let (team, heap) = heap.split_once('/').context("heap is team/heap")?;
        let key = item["key"].as_str().context("item has a key")?;
        let version = item["version"].to_string();
        self.send_with(
            user,
            "PATCH",
            &format!("/teams/{team}/heaps/{heap}/items/{key}"),
            Some(json!({ "state": state })),
            &[("if-match", &version)],
        )
        .await
    }
}

/// The CLI's HTTP clients, one set for every machine and run in the test binary, as each build reads the system's
/// root certificates, which is slow when many tests ask at once.
fn shared_http() -> HttpClients {
    static SHARED: std::sync::LazyLock<HttpClients> = std::sync::LazyLock::new(HttpClients::default);
    SHARED.clone()
}

/// An HTTP client for the test server, which ignores any proxy the environment names, as the CLI does for a server on
/// this machine. Built once and shared, as the CLI's is: each build reads the system's root certificates, which is slow
/// when many tests ask at once.
fn local_client() -> Result<reqwest::Client> {
    static SHARED: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    if let Some(http) = SHARED.get() {
        return Ok(http.clone());
    }
    let http = reqwest::Client::builder().no_proxy().build()?;
    Ok(SHARED.get_or_init(|| http).clone())
}

/// A port on this machine that listens and never answers, standing for a server the CLI must not reach.
pub struct OtherServer {
    listener: std::net::TcpListener,
    pub url: String,
}

impl OtherServer {
    pub fn listen() -> Result<Self> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let url = format!("http://{}", listener.local_addr()?);
        Ok(Self { listener, url })
    }

    /// Whether anything connected: the kernel queues a connection even though nobody accepts it.
    pub fn was_reached(&self) -> bool {
        self.listener.accept().is_ok()
    }
}

/// Captured output.
#[derive(Clone, Default)]
pub struct Buffer(Arc<Mutex<Vec<u8>>>);

impl Buffer {
    /// Everything written so far, left in place: for a test that watches a command that is still running.
    pub fn contents(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)).into_owned()
    }

    fn take(&self) -> String {
        let mut bytes = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        String::from_utf8_lossy(&std::mem::take(&mut *bytes)).into_owned()
    }
}

impl Write for Buffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// What a run of the CLI did.
#[derive(Debug)]
pub struct Outcome {
    pub code: ExitCode,
    pub stdout: String,
    pub stderr: String,
}

impl Outcome {
    pub fn exited(&self, code: u8) -> bool {
        self.code == ExitCode::from(code)
    }
}

/// The local token in memory.
#[derive(Default)]
pub struct MemoryTokenStore {
    local: Option<String>,
}

impl MemoryTokenStore {
    /// A store that holds `token` as the owner's token for the local server.
    fn with_local_token(token: impl Into<String>) -> Self {
        Self {
            local: Some(token.into()),
        }
    }
}

impl TokenStore for MemoryTokenStore {
    fn local_token(&self) -> Result<Option<String>, TokenStoreError> {
        Ok(self.local.clone())
    }
}

/// One machine with the CLI on it: its keychain, config directory and environment, kept across runs.
pub struct TestCli {
    pub tokens: Arc<MemoryTokenStore>,
    pub config_dir: tempfile::TempDir,
    pub env: Environment,
    /// What the CLI reads from stdin; nothing by default.
    pub stdin: Vec<u8>,
    /// How often `work run` tells the server a run is alive. Long by default, so a run that has said it reached its
    /// goal is not mistaken for one taken back while its tool is still ending; a test of heartbeats shortens it.
    pub heartbeat_every: StdDuration,
    /// How often `work run --root` sweeps its root after the sweep it does when it starts. Long by default, so a
    /// looping test doesn't ask the server about every kept directory between claims; a test of that shortens it.
    pub sweep_every: StdDuration,
    /// How often `work run` looks at the clock for a heartbeat that is due, and waits to try a failed one again.
    pub heartbeat_check: StdDuration,
    /// The pull requests `work run` reads for its watches. A machine where `gh` isn't installed by default.
    pub pull_requests: StandInPullRequests,
    /// What a worker asks of its machine: signed in to everything, with nothing in sight, by default.
    pub machine: StandInMachine,
    /// Milliseconds the CLI's clock runs ahead of the real one, so a test can have the machine "sleep".
    pub clock_offset: Arc<AtomicI64>,
}

impl TestCli {
    /// A machine whose `UPHEAP_SERVER` is `server`'s, with no token and no config file.
    pub fn new(server: &TestServer) -> Result<Self> {
        let config_dir = tempfile::tempdir()?;
        Ok(Self {
            tokens: Arc::new(MemoryTokenStore::default()),
            env: Environment {
                server: Some(server.url.clone()),
                heap: None,
                run: None,
                review: None,
                token: None,
                no_color: false,
                stdout_is_terminal: false,
                stderr_is_terminal: false,
                time_zone: Some("Europe/Berlin".to_owned()),
                config_dir: Some(config_dir.path().to_path_buf()),
                local_server_port: None,
                hostname: Some("ada-laptop".to_owned()),
                working_dir: None,
                now: jiff::Timestamp::now(),
            },
            config_dir,
            stdin: Vec::new(),
            heartbeat_every: StdDuration::from_secs(60),
            sweep_every: StdDuration::from_secs(60 * 60),
            heartbeat_check: StdDuration::from_millis(5),
            pull_requests: StandInPullRequests::not_installed(),
            machine: StandInMachine::default(),
            clock_offset: Arc::new(AtomicI64::new(0)),
        })
    }

    /// A machine with a personal token of `user`'s in `UPHEAP_TOKEN`.
    pub async fn signed_in(server: &TestServer, user: &TestUser) -> Result<Self> {
        let mut cli = Self::new(server)?;
        cli.env.token = Some(server.personal_token(user).await?);
        Ok(cli)
    }

    /// A machine with a personal token of `user`'s kept as the local server's token, as `grove upheap setup` keeps it,
    /// and no `UPHEAP_TOKEN`, so a `--server` flag may name another server.
    pub async fn signed_in_locally(server: &TestServer, user: &TestUser) -> Result<Self> {
        let mut cli = Self::new(server)?;
        let port = server.url.rsplit(':').next().context("a port")?.parse()?;
        cli.tokens = Arc::new(MemoryTokenStore::with_local_token(server.personal_token(user).await?));
        cli.env.local_server_port = Some(port);
        Ok(cli)
    }

    /// Runs `upheap <args>`.
    pub async fn run(&self, args: &[&str]) -> Outcome {
        let stdout = Buffer::default();
        let mut outcome = self.run_into(args, Box::new(stdout.clone())).await;
        outcome.stdout = stdout.take();
        outcome
    }

    /// Claims the next item and works in its run from then on, as `UPHEAP_RUN` says it. Returns the run's ID.
    pub async fn claim(&mut self) -> String {
        let claimed = self.run(&["work", "claim", "--quiet"]).await;
        let run = claimed.stdout.trim().to_owned();
        self.env.run = Some(run.clone());
        run
    }

    /// [`TestCli::claim`], once the agent takes work from `heap`.
    pub async fn accept_and_claim(&mut self, heap: &str) -> String {
        self.run(&["work", "accept", heap]).await;
        self.claim().await
    }

    /// Runs `upheap <args>` with its stdout going to `stdout`. The outcome's `stdout` is empty. A machine with no
    /// agent tool.
    pub async fn run_into(&self, args: &[&str], stdout: Box<dyn Write + Send>) -> Outcome {
        let (_, no_interrupts) = tokio::sync::mpsc::unbounded_channel();
        let work = self.work_deps(&StandIn::not_installed(), no_interrupts);
        self.run_with(args, stdout, &Buffer::default(), work).await
    }

    /// [`TestCli::run_into`], with the agent tools, interruptions and waits `work` has, and a `stderr` the test
    /// keeps hold of. The outcome's `stderr` is what is left in it.
    pub async fn run_with(
        &self,
        args: &[&str],
        stdout: Box<dyn Write + Send>,
        stderr: &Buffer,
        work: WorkDeps,
    ) -> Outcome {
        let offset = self.clock_offset.clone();
        let deps = Deps {
            env: self.env.clone(),
            tokens: self.tokens.clone(),
            stdin: Box::new(std::io::Cursor::new(self.stdin.clone())),
            stdout,
            stderr: Box::new(stderr.clone()),
            clock: Arc::new(move || {
                let ahead = jiff::SignedDuration::from_millis(offset.load(Ordering::SeqCst));
                jiff::Timestamp::now()
                    .checked_add(ahead)
                    .unwrap_or_else(|_| jiff::Timestamp::now())
            }),
            work,
            http: shared_http(),
        };
        // Boxed: the whole command's future is large in a debug build, and a test thread's stack is 2 MiB.
        let code = Box::pin(cli::run(std::iter::once("upheap").chain(args.iter().copied()), deps)).await;
        Outcome {
            code,
            stdout: String::new(),
            stderr: stderr.take(),
        }
    }

    /// What `work run` takes from outside: `tools`, `interrupts`, and waits of a few milliseconds, so a test that
    /// waits for something does not wait long.
    pub fn work_deps(&self, tools: &StandIn, interrupts: UnboundedReceiver<Interrupt>) -> WorkDeps {
        WorkDeps {
            tools: Box::new(tools.clone()),
            machine: Box::new(self.machine.clone()),
            interrupts: Box::new(move || interrupts),
            idle_wait: StdDuration::from_millis(20),
            heartbeat_every: self.heartbeat_every,
            heartbeat_check: self.heartbeat_check,
            finish_retry: StdDuration::from_millis(5),
            sweep_every: self.sweep_every,
            pull_requests: Box::new(self.pull_requests.clone()),
            watch_every: StdDuration::from_secs(60 * 60),
            join_every: StdDuration::from_millis(5),
            worker_check: StdDuration::from_millis(20),
            sign_in_check: StdDuration::from_millis(20),
        }
    }

    /// Runs `upheap <args>` with `tools` as the agent tool, and nobody interrupting.
    pub async fn run_work(&self, args: &[&str], tools: &StandIn) -> Outcome {
        let (_, no_interrupts) = tokio::sync::mpsc::unbounded_channel();
        let (stdout, stderr) = (Buffer::default(), Buffer::default());
        self.run_work_watched(args, tools, no_interrupts, &stdout, &stderr)
            .await
    }

    /// [`TestCli::run_work`], with `interrupts`, `stdout` and `stderr` that the test keeps hold of: it can read what
    /// the command has printed so far while it runs.
    pub async fn run_work_watched(
        &self,
        args: &[&str],
        tools: &StandIn,
        interrupts: UnboundedReceiver<Interrupt>,
        stdout: &Buffer,
        stderr: &Buffer,
    ) -> Outcome {
        let work = self.work_deps(tools, interrupts);
        let mut outcome = self.run_with(args, Box::new(stdout.clone()), stderr, work).await;
        outcome.stdout = stdout.take();
        outcome
    }

    /// The hands of an agent on this machine: the same token, config and server, to run `upheap` as a run does.
    pub fn agent(&self) -> Agent {
        Agent {
            tokens: self.tokens.clone(),
            env: self.env.clone(),
        }
    }

    /// The config file's text, empty when there's none.
    pub fn config_text(&self) -> String {
        std::fs::read_to_string(self.config_dir.path().join("config.toml")).unwrap_or_default()
    }
}

/// Waits, for at most ten seconds, until `condition` holds.
pub async fn wait_until(what: &str, mut condition: impl FnMut() -> bool) -> Result<()> {
    let waited = tokio::time::timeout(StdDuration::from_secs(10), async {
        while !condition() {
            tokio::time::sleep(StdDuration::from_millis(5)).await;
        }
    })
    .await;
    anyhow::ensure!(waited.is_ok(), "timed out waiting for {what}");
    Ok(())
}

/// What `start` sets the environment variable `name` to.
pub fn env_of<'a>(start: &'a ToolStart, name: &str) -> Option<&'a str> {
    start
        .env
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

/// Takes what an agent has kept for the test to look at.
pub fn taken<T: Default>(kept: &Mutex<T>) -> Result<T> {
    let mut kept = kept.lock().map_err(|_| anyhow::anyhow!("poisoned"))?;
    Ok(std::mem::take(&mut *kept))
}

/// A run of an agent tool, on its way to a report.
pub type AgentRun = Pin<Box<dyn Future<Output = Result<ToolReport, ToolError>> + Send>>;

/// An agent tool for tests: what `script` does with each run plays the agent, usually by running `upheap` through an
/// [`Agent`]. Keeps what it was started with and counts the runs it was stopped in.
#[derive(Clone)]
pub struct StandIn {
    script: Arc<dyn Fn(ToolStart) -> AgentRun + Send + Sync>,
    installed: bool,
    starts: Arc<Mutex<Vec<ToolStart>>>,
    stopped: Arc<AtomicUsize>,
    /// When set, [`AgentTools::settled`] waits for a permit, as a tool still ending would hold it up.
    settle_gate: Option<Arc<tokio::sync::Semaphore>>,
    settles_asked: Arc<AtomicUsize>,
}

impl StandIn {
    /// A tool that plays `script` for each run.
    pub fn new<F, Fut>(script: F) -> Self
    where
        F: Fn(ToolStart) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<ToolReport, ToolError>> + Send + 'static,
    {
        Self {
            script: Arc::new(move |start| Box::pin(script(start))),
            installed: true,
            starts: Arc::default(),
            stopped: Arc::default(),
            settle_gate: None,
            settles_asked: Arc::default(),
        }
    }

    /// A tool whose stopped runs take as long to be gone as `gate` has no permits: [`AgentTools::settled`] waits for
    /// one. Without a gate it is ready at once.
    pub fn with_settle_gate(mut self, gate: Arc<tokio::sync::Semaphore>) -> Self {
        self.settle_gate = Some(gate);
        self
    }

    /// How many times the loop asked whether the stopped tools are gone.
    pub fn settles_asked(&self) -> usize {
        self.settles_asked.load(Ordering::SeqCst)
    }

    /// A machine where the tool isn't installed.
    pub fn not_installed() -> Self {
        Self {
            installed: false,
            ..Self::new(|_| async { Ok(ToolReport::default()) })
        }
    }

    /// What each run started it with, oldest first.
    pub fn starts(&self) -> Vec<ToolStart> {
        self.starts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// How many runs ended by dropping the tool's future before it was done.
    pub fn stopped(&self) -> usize {
        self.stopped.load(Ordering::SeqCst)
    }
}

impl AgentTools for StandIn {
    fn check(&self, tool: Tool) -> Pin<Box<dyn Future<Output = Result<(), ToolError>> + Send + '_>> {
        Box::pin(std::future::ready(if self.installed {
            Ok(())
        } else {
            Err(ToolError::NotInstalled { tool })
        }))
    }

    fn settled(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        self.settles_asked.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            if let Some(gate) = &self.settle_gate {
                // The permit goes back when it is dropped, so an open gate stays open.
                let _ = gate.acquire().await;
            }
        })
    }

    fn run(&self, start: ToolStart) -> AgentRun {
        self.starts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(start.clone());
        let playing = (self.script)(start);
        let stopped = self.stopped.clone();
        Box::pin(async move {
            // Counts the run if the future is dropped before it is done.
            struct CountIfDropped(Arc<AtomicUsize>, bool);
            impl Drop for CountIfDropped {
                fn drop(&mut self) {
                    if !self.1 {
                        self.0.fetch_add(1, Ordering::SeqCst);
                    }
                }
            }
            let mut guard = CountIfDropped(stopped, false);
            let report = playing.await;
            guard.1 = true;
            report
        })
    }
}

/// A machine for tests.
#[derive(Clone, Default)]
pub struct StandInMachine {
    /// The sign-ins that are gone. A test changes them while the loop runs.
    pub signed_out_of: Arc<Mutex<Vec<SignIn>>>,
    /// Whether another program has the token in its environment.
    pub token_in_sight: bool,
}

impl StandInMachine {
    /// Signs the machine out of these, and in to the others.
    pub fn sign_out_of(&self, sign_ins: &[SignIn]) {
        *self
            .signed_out_of
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = sign_ins.to_vec();
    }
}

impl Machine for StandInMachine {
    fn has_grove(&self) -> bool {
        true
    }

    fn hide(&self) {}

    fn token_in_sight(&self, _token: &str) -> Option<TokenInSight> {
        self.token_in_sight.then(|| TokenInSight::InProgram {
            program: "sh".to_owned(),
            pid: 1,
        })
    }

    fn signed_in(&self, sign_in: SignIn) -> Pin<Box<dyn Future<Output = SignedIn> + Send + '_>> {
        let gone = self
            .signed_out_of
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(&sign_in);
        Box::pin(std::future::ready(match (gone, sign_in) {
            (true, _) => SignedIn::No,
            (false, SignIn::GitHub) => SignedIn::As(Some("ada".to_owned())),
            (false, SignIn::Claude) => SignedIn::As(None),
        }))
    }
}

type ViewResult = Result<String, PullRequestError>;

/// The pull requests of a machine for tests: what `answer` says for each address plays `gh`. Keeps the
/// addresses it was asked about.
#[derive(Clone)]
pub struct StandInPullRequests {
    answer: Arc<dyn Fn(&str) -> ViewResult + Send + Sync>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl StandInPullRequests {
    /// Pull requests that are `answer`ed for each address.
    pub fn new(answer: impl Fn(&str) -> ViewResult + Send + Sync + 'static) -> Self {
        Self {
            answer: Arc::new(answer),
            asked: Arc::default(),
        }
    }

    /// A machine without `gh`.
    pub fn not_installed() -> Self {
        Self::new(|_| Err(PullRequestError("gh isn't installed, or isn't on PATH".to_owned())))
    }

    /// The addresses `gh` was asked about, oldest first.
    pub fn asked(&self) -> Vec<String> {
        self.asked
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl PullRequests for StandInPullRequests {
    fn view(&self, url: &str) -> Pin<Box<dyn Future<Output = ViewResult> + Send + '_>> {
        self.asked
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(url.to_owned());
        Box::pin(std::future::ready((self.answer)(url)))
    }
}

/// The hands of an agent: runs `upheap` as a run does, with the run, server and heap its tool was started with.
#[derive(Clone)]
pub struct Agent {
    tokens: Arc<MemoryTokenStore>,
    env: Environment,
}

impl Agent {
    /// Runs `upheap <args>` in the run `start` belongs to.
    pub async fn upheap(&self, start: &ToolStart, args: &[&str]) -> Outcome {
        self.upheap_with_stdin(start, args, "").await
    }

    /// [`Agent::upheap`], with `stdin` for a `-` file.
    pub async fn upheap_with_stdin(&self, start: &ToolStart, args: &[&str], stdin: &str) -> Outcome {
        self.upheap_as(start, args, stdin, true).await
    }

    /// Runs `upheap <args>` as the person at the same machine would, outside the run `start` belongs to: the server and
    /// heap are the run's, but neither `UPHEAP_RUN` nor `UPHEAP_REVIEW` is set.
    pub async fn upheap_outside(&self, start: &ToolStart, args: &[&str]) -> Outcome {
        self.upheap_as(start, args, "", false).await
    }

    async fn upheap_as(&self, start: &ToolStart, args: &[&str], stdin: &str, in_run: bool) -> Outcome {
        let var = |name: &str| env_of(start, name).map(str::to_owned);
        let mut env = self.env.clone();
        env.run = var("UPHEAP_RUN").filter(|_| in_run);
        env.review = var("UPHEAP_REVIEW").filter(|_| in_run);
        if in_run && let Some(token) = var("UPHEAP_TOKEN") {
            env.token = Some(token);
        }
        env.server = var("UPHEAP_SERVER");
        env.heap = var("UPHEAP_HEAP");
        let (stdout, stderr) = (Buffer::default(), Buffer::default());
        let (_, no_interrupts) = tokio::sync::mpsc::unbounded_channel();
        let deps = Deps {
            env,
            tokens: self.tokens.clone(),
            stdin: Box::new(std::io::Cursor::new(stdin.as_bytes().to_vec())),
            stdout: Box::new(stdout.clone()),
            stderr: Box::new(stderr.clone()),
            clock: Arc::new(jiff::Timestamp::now),
            http: shared_http(),
            work: WorkDeps {
                tools: Box::new(StandIn::not_installed()),
                machine: Box::new(StandInMachine::default()),
                interrupts: Box::new(move || no_interrupts),
                idle_wait: StdDuration::from_millis(1),
                heartbeat_every: StdDuration::from_millis(1),
                heartbeat_check: StdDuration::from_millis(1),
                finish_retry: StdDuration::from_millis(1),
                sweep_every: StdDuration::ZERO,
                pull_requests: Box::new(StandInPullRequests::not_installed()),
                watch_every: StdDuration::from_secs(60 * 60),
                join_every: StdDuration::from_millis(5),
                worker_check: StdDuration::from_millis(20),
                sign_in_check: StdDuration::from_millis(20),
            },
        };
        // A task of its own, not polled inside the `work run` that started the agent: the two commands' futures are
        // large in a debug build, and nested they outgrow a test thread's 2 MiB stack.
        let args: Vec<String> = std::iter::once("upheap")
            .chain(args.iter().copied())
            .map(str::to_owned)
            .collect();
        let code = tokio::spawn(cli::run(args, deps))
            .await
            .unwrap_or_else(|err| std::panic::resume_unwind(err.into_panic()));
        Outcome {
            code,
            stdout: stdout.take(),
            stderr: stderr.take(),
        }
    }
}

/// A pipe whose reader has gone, as `upheap … | head -1` leaves it after the first line.
pub struct ClosedPipe;

impl Write for ClosedPipe {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Err(std::io::ErrorKind::BrokenPipe.into())
    }
}
