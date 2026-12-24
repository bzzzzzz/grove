//! Test harness: the real router over a fresh database and a manual clock.
//!
//! The database is in-memory SQLite, or a new MySQL or Postgres database when `TEST_DATABASE_URL` is set
//! (`store::testing`).
//!
//! Each test binary uses a different part of the harness, so unused items are expected.
#![allow(dead_code)]

use std::sync::Arc;
use std::time::Duration as StdDuration;

use anyhow::{Context, Result};
use api::{AppState, CookieSettings};
use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use domain::team::Membership;
use domain::{Duration, TeamId, Timestamp, UserId};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use service::auth::NewAccount;
use service::{Clock, ManualClock, RandomSource, Services, Settings, SystemRandom};
use store::{ConnectionTrait, DatabaseConnection, Statement};
use tower::ServiceExt;

/// The header every write from the app carries.
pub const CSRF: (&str, &str) = ("x-csrf-protection", "1");

/// 2027-01-01T12:00:00Z.
pub const START: i64 = 1_798_804_800_000;

/// Initialises tracing once per test binary; the level comes from `RUST_LOG`.
fn init_tracing() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
            .with_test_writer()
            .try_init();
    });
}

pub struct TestApp {
    router: Router,
    pub services: Services,
    pub clock: Arc<ManualClock>,
    /// The same database the router uses, for fixtures the API can't create yet.
    db: DatabaseConnection,
}

/// A response with its body parsed as JSON (`Null` when empty).
pub struct TestResponse {
    pub status: StatusCode,
    pub body: Value,
    pub session_cookie: Option<String>,
    pub retry_after: Option<String>,
    pub headers: axum::http::HeaderMap,
    /// The body as it came, which is all there is of an image.
    pub raw: Vec<u8>,
}

/// The settings every test server shares.
fn test_settings() -> Settings {
    Settings {
        session_ttl: Duration::from_days(30),
        base_url: "https://upheap.example".to_owned(),
        documents: service::DocumentLimits::default(),
    }
}

/// The session cookie settings every test server shares.
fn test_cookies() -> CookieSettings {
    CookieSettings {
        secure: true,
        max_age: StdDuration::from_secs(3600),
    }
}

impl TestApp {
    pub async fn start() -> Result<Self> {
        Self::start_with_random(Arc::new(SystemRandom)).await
    }

    /// [`TestApp::start`], with item keys drawn from `random`.
    pub async fn start_with_random(random: Arc<dyn RandomSource>) -> Result<Self> {
        Self::start_with(
            random,
            domain::item::MAX_HEAP_OPEN_ITEMS,
            service::across_heaps::MAX_HEAPS_PER_REQUEST,
        )
        .await
    }

    /// [`TestApp::start`], with a heap capped at `max_open_items` non-closed items.
    pub async fn start_with_max_open_items(max_open_items: usize) -> Result<Self> {
        Self::start_with(
            Arc::new(SystemRandom),
            max_open_items,
            service::across_heaps::MAX_HEAPS_PER_REQUEST,
        )
        .await
    }

    /// [`TestApp::start`], with a request ranking at most `max_heaps_per_request` heaps.
    pub async fn start_with_max_heaps_per_request(max_heaps_per_request: usize) -> Result<Self> {
        Self::start_with(
            Arc::new(SystemRandom),
            domain::item::MAX_HEAP_OPEN_ITEMS,
            max_heaps_per_request,
        )
        .await
    }

    async fn start_with(
        random: Arc<dyn RandomSource>,
        max_open_items: usize,
        max_heaps_per_request: usize,
    ) -> Result<Self> {
        init_tracing();
        let db = store::testing::fresh_database().await?;
        let clock = Arc::new(ManualClock::new(
            Timestamp::from_millis(START).context("start in range")?,
        ));
        let services = Services::new(db.clone(), clock.clone(), test_settings())
            .with_random(random)
            .with_max_open_items(max_open_items)
            .with_max_heaps_per_request(max_heaps_per_request);
        Ok(Self {
            router: api::router(AppState {
                services: services.clone(),
                cookies: test_cookies(),
            }),
            services,
            clock,
            db,
        })
    }

    pub fn with_settings(&self, settings: Settings) -> TestApp {
        let services = Services::new(self.db.clone(), self.clock.clone(), settings);
        TestApp {
            router: api::router(AppState {
                services: services.clone(),
                cookies: test_cookies(),
            }),
            services,
            clock: self.clock.clone(),
            db: self.db.clone(),
        }
    }

    /// The same server reached over plain HTTP: a second router over the same database and clock, whose cookies are
    /// neither `Secure` nor `__Host-` prefixed.
    pub fn with_plain_http(&self) -> TestApp {
        TestApp {
            router: api::router(AppState {
                services: self.services.clone(),
                cookies: CookieSettings {
                    secure: false,
                    ..test_cookies()
                },
            }),
            services: self.services.clone(),
            clock: self.clock.clone(),
            db: self.db.clone(),
        }
    }

    /// How many questions wait for the user with `user_id`, and how many rows the list holds when it is capped at
    /// `max_rows`, which the cap's real size makes too many questions to make in a test.
    pub async fn waiting_capped(&self, user_id: &str, max_rows: usize) -> Result<(u32, usize)> {
        let principal = service::Principal {
            user_id: UserId::from_uuid(user_id.parse()?),
            run: None,
            review: None,
        };
        let waiting = self.services.list_waiting_capped(principal, max_rows).await?;
        Ok((waiting.count, waiting.rows.len()))
    }

    /// How many items the list across all heaps counts for the user with `user_id` (default view), and how many rows
    /// it holds when it is capped at `max_rows`, which the cap's real size makes too many items to make in a test.
    pub async fn across_heaps_capped(&self, user_id: &str, max_rows: usize) -> Result<(u32, usize)> {
        let principal = service::Principal {
            user_id: UserId::from_uuid(user_id.parse()?),
            run: None,
            review: None,
        };
        let list = self
            .services
            .list_ranked_across_heaps_capped(principal, None, &domain::list_view::ListView::default(), None, max_rows)
            .await?;
        Ok((list.count, list.pinned.len() + list.ranked.len() + list.blocked.len()))
    }

    /// How many rows a search for `text` holds for the user with `user_id` when it is capped at `max_rows`, and
    /// whether it says more matched, which the cap's real size makes too many items to make in a test.
    pub async fn search_capped(&self, user_id: &str, text: &str, max_rows: usize) -> Result<(usize, bool)> {
        let principal = service::Principal {
            user_id: UserId::from_uuid(user_id.parse()?),
            run: None,
            review: None,
        };
        let found = self.services.search_items_capped(principal, text, max_rows).await?;
        Ok((found.rows.len(), found.truncated))
    }

    /// The runs of the user's history, newest first, read `page_size` at a time: the run IDs of each page.
    pub async fn results_in_pages(&self, user_id: &str, page_size: u64) -> Result<Vec<Vec<String>>> {
        let principal = service::Principal {
            user_id: UserId::from_uuid(user_id.parse()?),
            run: None,
            review: None,
        };
        let mut pages = Vec::new();
        let mut after = None;
        loop {
            let page = self.services.list_results_paged(principal, after, page_size).await?;
            pages.push(page.rows.iter().map(|row| row.run.id.to_string()).collect());
            after = page.next;
            if after.is_none() {
                return Ok(pages);
            }
        }
    }

    /// What the run `run_id` reached, as stored.
    pub async fn run_reached(&self, run_id: &str) -> Result<Option<String>> {
        let id: uuid::Uuid = run_id.parse()?;
        let sql = format!("SELECT reached FROM item_runs WHERE id = '{id}'");
        let row = self
            .db
            .query_one_raw(Statement::from_string(self.db.get_database_backend(), sql))
            .await?
            .context("no run row")?;
        Ok(row.try_get("", "reached")?)
    }

    /// The agent the run `run_id` was claimed by, as stored.
    pub async fn run_agent_id(&self, run_id: &str) -> Result<Option<String>> {
        let id: uuid::Uuid = run_id.parse()?;
        let sql = format!("SELECT agent_id FROM item_runs WHERE id = '{id}'");
        let row = self
            .db
            .query_one_raw(Statement::from_string(self.db.get_database_backend(), sql))
            .await?
            .context("no run row")?;
        Ok(row.try_get("", "agent_id")?)
    }

    /// The database's backend, for a test that only means something on MySQL or Postgres.
    pub fn backend(&self) -> store::DbBackend {
        self.db.get_database_backend()
    }

    /// Opens a transaction that holds the heap `heap_id`'s lock, as a write in it does, until it is dropped or
    /// ended. On SQLite the whole database locks instead, so a test that waits on it runs on MySQL or Postgres only.
    pub async fn hold_heap_lock(&self, heap_id: &str) -> Result<store::DatabaseTransaction> {
        use store::TransactionTrait;
        let txn = self.db.begin().await?;
        let id = domain::HeapId::from_uuid(heap_id.parse()?);
        store::heaps::lock_heap(&txn, id).await?.context("no heap")?;
        Ok(txn)
    }

    /// Moves the end of the run `run_id` to `ended_at` (UTC milliseconds), so a test can put it long ago.
    pub async fn set_run_ended_at(&self, run_id: &str, ended_at: i64) -> Result<()> {
        let id: uuid::Uuid = run_id.parse()?;
        self.db
            .execute_unprepared(&format!("UPDATE item_runs SET ended_at = {ended_at} WHERE id = '{id}'"))
            .await
            .context("set run ended at")?;
        Ok(())
    }

    /// Clears what the run `run_id` reached, as it is for a run that ended before it was recorded.
    pub async fn clear_run_reached(&self, run_id: &str) -> Result<()> {
        let id: uuid::Uuid = run_id.parse()?;
        self.db
            .execute_unprepared(&format!("UPDATE item_runs SET reached = NULL WHERE id = '{id}'"))
            .await
            .context("clear run reached")?;
        Ok(())
    }

    /// Sends a request as the app does: with the CSRF and timezone headers.
    pub async fn send(
        &self,
        method: Method,
        path: &str,
        session: Option<&str>,
        body: Option<Value>,
    ) -> Result<TestResponse> {
        self.send_with(method, path, session, body, &[CSRF]).await
    }

    pub async fn send_with(
        &self,
        method: Method,
        path: &str,
        session: Option<&str>,
        body: Option<Value>,
        headers: &[(&str, &str)],
    ) -> Result<TestResponse> {
        let mut request = Request::builder().method(method).uri(path);
        // Berlin, unless the test sends a time zone of its own.
        if !headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("time-zone")) {
            request = request.header("time-zone", "Europe/Berlin");
        }
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        if let Some(session) = session {
            request = request.header(header::COOKIE, format!("__Host-heap_session={session}"));
        }
        let request = match body {
            Some(body) => request
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))?,
            None => request.body(Body::empty())?,
        };
        self.dispatch(request).await
    }

    /// Sends `bytes` as the body of the request, as an upload does: `application/octet-stream`, with the CSRF header.
    pub async fn send_bytes(
        &self,
        method: Method,
        path: &str,
        session: Option<&str>,
        bytes: Vec<u8>,
        headers: &[(&str, &str)],
    ) -> Result<TestResponse> {
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::CONTENT_TYPE, "application/octet-stream");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        if let Some(session) = session {
            request = request.header(header::COOKIE, format!("__Host-heap_session={session}"));
        }
        self.dispatch(request.body(Body::from(bytes))?).await
    }

    async fn dispatch(&self, request: Request<Body>) -> Result<TestResponse> {
        let response = self.router.clone().oneshot(request).await?;
        let status = response.status();
        let session_cookie = response
            .headers()
            .get(header::SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.strip_prefix("__Host-").unwrap_or(v))
            .and_then(|v| v.strip_prefix("heap_session="))
            .and_then(|v| v.split(';').next())
            .filter(|v| !v.is_empty())
            .map(str::to_owned);
        let retry_after = response
            .headers()
            .get(header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let headers = response.headers().clone();
        let bytes = response.into_body().collect().await?.to_bytes();
        let is_raw = headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("image/") || v.starts_with("text/html"));
        let body = if bytes.is_empty() || is_raw {
            Value::Null
        } else {
            serde_json::from_slice(&bytes)?
        };
        Ok(TestResponse {
            status,
            body,
            session_cookie,
            retry_after,
            headers,
            raw: bytes.to_vec(),
        })
    }

    /// Creates an item in `heap` from `body`, whatever the outcome. A body without a `need` gets `"expected"`, so
    /// tests about other fields don't have to say it; send the request yourself to leave it out.
    pub async fn create_item(&self, session: &str, heap: &str, mut body: Value) -> Result<TestResponse> {
        if let Value::Object(fields) = &mut body {
            fields.entry("need").or_insert_with(|| Value::from("expected"));
        }
        self.send(
            Method::POST,
            &format!("{}/items", self.heap_url(heap).await?),
            Some(session),
            Some(body),
        )
        .await
    }

    /// Creates an item that must succeed, and returns its body.
    pub async fn new_item(&self, session: &str, heap: &str, body: Value) -> Result<Value> {
        let created = self.create_item(session, heap, body).await?;
        anyhow::ensure!(
            created.status == StatusCode::CREATED,
            "create item failed: {}",
            created.body
        );
        Ok(created.body)
    }

    /// Creates a tag named `name` in `heap`, whatever the outcome.
    pub async fn create_tag(&self, session: &str, heap: &str, name: &str) -> Result<TestResponse> {
        self.send(
            Method::POST,
            &format!("{}/tags", self.heap_url(heap).await?),
            Some(session),
            Some(serde_json::json!({ "name": name })),
        )
        .await
    }

    /// Creates a tag that must succeed, and returns its ID.
    pub async fn new_tag_id(&self, session: &str, heap: &str, name: &str) -> Result<String> {
        let created = self.create_tag(session, heap, name).await?;
        anyhow::ensure!(
            created.status == StatusCode::CREATED,
            "create tag failed: {}",
            created.body
        );
        Ok(created.body["id"].as_str().context("tag has no id")?.to_owned())
    }

    /// Sends a `PATCH` to `path` with `version` (as the API returns it) in `If-Match`.
    pub async fn patch(&self, session: &str, path: &str, version: &Value, body: Value) -> Result<TestResponse> {
        self.send_with(
            Method::PATCH,
            path,
            Some(session),
            Some(body),
            &[CSRF, ("if-match", &version.to_string())],
        )
        .await
    }

    /// Registers a user and returns their session token and personal heap ID. Their username is made from the
    /// email's local part.
    pub async fn register(&self, email: &str) -> Result<(String, String)> {
        self.register_as(email, "Tester").await
    }

    /// Registers a user called `display_name` and returns their session token and personal heap ID. Their username
    /// is made from the email's local part: `ada@example.test` is `ada`.
    pub async fn register_as(&self, email: &str, display_name: &str) -> Result<(String, String)> {
        let username = username_for(email);
        let user = self
            .services
            .create_account(NewAccount {
                email,
                username: &username,
                display_name,
            })
            .await?;
        let session = self.services.start_session(user.id).await?.token.expose().to_owned();
        let me = self.send(Method::GET, "/api/v1/me", Some(&session), None).await?;
        let heap = me.body["teams"][0]["heaps"][0]["id"]
            .as_str()
            .context("no heap")?
            .to_owned();
        Ok((session, heap))
    }

    /// Makes a personal token as the user of `session`, with `expires_in` when given.
    pub async fn make_personal_token(
        &self,
        session: &str,
        name: &str,
        expires_in: Option<&str>,
    ) -> Result<TestResponse> {
        let mut body = json!({ "name": name });
        if let Some(expires_in) = expires_in {
            body["expires_in"] = json!(expires_in);
        }
        self.send(Method::POST, "/api/v1/me/personal-tokens", Some(session), Some(body))
            .await
    }

    /// Sends a request authenticated by `token` alone, as the CLI does: no cookie and no CSRF header.
    pub async fn send_bearer(
        &self,
        method: Method,
        path: &str,
        token: &str,
        body: Option<Value>,
    ) -> Result<TestResponse> {
        let authorization = format!("Bearer {token}");
        self.send_with(method, path, None, body, &[("authorization", &authorization)])
            .await
    }

    /// Makes a team called "Shared" with a heap called "Shared" as the user of `session`, who is its admin, and returns
    /// their IDs. Personal teams take no members, so tests that share a heap use one of these.
    pub async fn shared_heap(&self, session: &str) -> Result<(String, String)> {
        let team = self
            .send(
                Method::POST,
                "/api/v1/teams",
                Some(session),
                Some(serde_json::json!({ "name": "Shared" })),
            )
            .await?;
        anyhow::ensure!(team.status == StatusCode::CREATED, "create team failed: {}", team.body);
        let slug = team.body["slug"].as_str().context("team has no slug")?;
        let heap = self
            .send(
                Method::POST,
                &format!("/api/v1/teams/{slug}/heaps"),
                Some(session),
                Some(serde_json::json!({ "name": "Shared" })),
            )
            .await?;
        anyhow::ensure!(heap.status == StatusCode::CREATED, "create heap failed: {}", heap.body);
        let team_id = team.body["id"].as_str().context("team has no id")?.to_owned();
        let heap_id = heap.body["id"].as_str().context("heap has no id")?.to_owned();
        Ok((team_id, heap_id))
    }

    /// Makes a heap called `name` in the team of the heap `beside`, with no parent given so it sits under the team's
    /// root, and returns its ID. The root itself can't be renamed or archived, so tests that do that use one of these.
    pub async fn child_heap(&self, session: &str, beside: &str, name: &str) -> Result<String> {
        let url = self.heap_url(beside).await?;
        let team = url.split("/heaps/").next().context("heap url")?;
        let heap = self
            .send(
                Method::POST,
                &format!("{team}/heaps"),
                Some(session),
                Some(serde_json::json!({ "name": name })),
            )
            .await?;
        anyhow::ensure!(heap.status == StatusCode::CREATED, "create heap failed: {}", heap.body);
        Ok(heap.body["id"].as_str().context("heap has no id")?.to_owned())
    }

    /// `PUT …/priority` on the heap with `heap_id`, as the user of `session`.
    pub async fn set_priority(&self, session: &str, heap_id: &str, priority: i64) -> Result<TestResponse> {
        let path = format!("{}/priority", self.heap_url(heap_id).await?);
        self.send(
            Method::PUT,
            &path,
            Some(session),
            Some(serde_json::json!({ "priority": priority })),
        )
        .await
    }

    /// `PUT …/default` on the heap with `heap_id`, as the user of `session`.
    pub async fn set_default(&self, session: &str, heap_id: &str) -> Result<TestResponse> {
        let path = format!("{}/default", self.heap_url(heap_id).await?);
        self.send(Method::PUT, &path, Some(session), None).await
    }

    /// `DELETE …/default` on the heap with `heap_id`, as the user of `session`.
    pub async fn clear_default(&self, session: &str, heap_id: &str) -> Result<TestResponse> {
        let path = format!("{}/default", self.heap_url(heap_id).await?);
        self.send(Method::DELETE, &path, Some(session), None).await
    }

    /// `PUT …/agent` on the heap with `heap_id`, as the user of `session`.
    pub async fn accept_heap(&self, session: &str, heap_id: &str) -> Result<TestResponse> {
        let path = format!("{}/agent", self.heap_url(heap_id).await?);
        self.send(Method::PUT, &path, Some(session), None).await
    }

    /// `DELETE …/agent` on the heap with `heap_id`, as the user of `session`.
    pub async fn leave_heap(&self, session: &str, heap_id: &str) -> Result<TestResponse> {
        let path = format!("{}/agent", self.heap_url(heap_id).await?);
        self.send(Method::DELETE, &path, Some(session), None).await
    }

    /// `/api/v1/teams/{team}` for the team with `team_id`, from its slug in the database.
    pub async fn team_url(&self, team_id: impl AsRef<str>) -> Result<String> {
        let id: uuid::Uuid = team_id.as_ref().parse()?;
        let slug = self
            .query_text(&format!("SELECT slug FROM teams WHERE id = '{id}'"), "slug")
            .await?;
        Ok(format!("/api/v1/teams/{slug}"))
    }

    /// `/api/v1/teams/{team}/heaps/{heap}` for the heap with `heap_id`, from the slugs in the database.
    pub async fn heap_url(&self, heap_id: impl AsRef<str>) -> Result<String> {
        let id: uuid::Uuid = heap_id.as_ref().parse()?;
        let team_id = self
            .query_text(&format!("SELECT team_id FROM heaps WHERE id = '{id}'"), "team_id")
            .await?;
        let slug = self
            .query_text(&format!("SELECT slug FROM heaps WHERE id = '{id}'"), "slug")
            .await?;
        Ok(format!("{}/heaps/{slug}", self.team_url(&team_id).await?))
    }

    /// `…/items/{key}` for the item with `item_id`, from the handles in the database.
    pub async fn item_url(&self, item_id: impl AsRef<str>) -> Result<String> {
        let id: uuid::Uuid = item_id.as_ref().parse()?;
        let heap_id = self
            .query_text(&format!("SELECT heap_id FROM items WHERE id = '{id}'"), "heap_id")
            .await?;
        // `key` is reserved on MySQL, but not after a table name.
        let key = self
            .query_text(
                &format!("SELECT items.key AS item_key FROM items WHERE id = '{id}'"),
                "item_key",
            )
            .await?;
        Ok(format!("{}/items/{key}", self.heap_url(&heap_id).await?))
    }

    /// `/api/v1/teams/{team}/members/{username}` for `user_id` in the team with `team_id`.
    pub async fn member_url(&self, team_id: impl AsRef<str>, user_id: impl AsRef<str>) -> Result<String> {
        let id: uuid::Uuid = user_id.as_ref().parse()?;
        let username = self
            .query_text(
                &format!("SELECT slug FROM teams WHERE personal_user_id = '{id}'"),
                "slug",
            )
            .await?;
        Ok(format!("{}/members/{username}", self.team_url(team_id).await?))
    }

    /// The one text value `column` of the first row `sql` returns.
    async fn query_text(&self, sql: &str, column: &str) -> Result<String> {
        let row = self
            .db
            .query_one_raw(Statement::from_string(self.db.get_database_backend(), sql.to_owned()))
            .await?
            .with_context(|| format!("no row for {sql}"))?;
        Ok(row.try_get("", column)?)
    }

    /// Adds `user_id` to `team_id` straight in the database, since nothing in the API adds a member. It writes no
    /// audit entry.
    pub async fn add_member(&self, team_id: &str, user_id: &str) -> Result<()> {
        let membership = Membership {
            team_id: TeamId::from_uuid(team_id.parse()?),
            user_id: UserId::from_uuid(user_id.parse()?),
            joined_at: self.clock.now(),
        };
        store::teams::insert_membership(&self.db, &membership)
            .await
            .context("add member")?;
        Ok(())
    }

    /// Read straight from the database, so it sees every entry whatever the caller's role; `tests/audit.rs` covers the
    /// endpoints.
    pub async fn audit_entries(&self, entity_id: &str) -> Result<Vec<(String, Value)>> {
        let id: uuid::Uuid = entity_id.parse()?;
        let sql = format!("SELECT action, diff FROM audit_log WHERE entity_id = '{id}' ORDER BY created_at, id");
        let rows = self
            .db
            .query_all_raw(Statement::from_string(self.db.get_database_backend(), sql))
            .await?;
        rows.into_iter()
            .map(|row| {
                let action: String = row.try_get("", "action")?;
                let diff: String = row.try_get("", "diff")?;
                Ok((action, serde_json::from_str(&diff)?))
            })
            .collect()
    }

    /// The heap each audit entry about `entity_id` is stamped with, oldest first, as `(action, heap ID)`.
    pub async fn audit_heaps(&self, entity_id: &str) -> Result<Vec<(String, Option<String>)>> {
        let id: uuid::Uuid = entity_id.parse()?;
        let sql = format!("SELECT action, heap_id FROM audit_log WHERE entity_id = '{id}' ORDER BY created_at, id");
        let rows = self
            .db
            .query_all_raw(Statement::from_string(self.db.get_database_backend(), sql))
            .await?;
        rows.into_iter()
            .map(|row| Ok((row.try_get("", "action")?, row.try_get("", "heap_id")?)))
            .collect()
    }

    /// The run each audit entry about `entity_id` was made in, oldest first, as `(action, run ID)`.
    pub async fn audit_runs(&self, entity_id: &str) -> Result<Vec<(String, Option<String>)>> {
        let id: uuid::Uuid = entity_id.parse()?;
        let sql = format!("SELECT action, run_id FROM audit_log WHERE entity_id = '{id}' ORDER BY created_at, id");
        let rows = self
            .db
            .query_all_raw(Statement::from_string(self.db.get_database_backend(), sql))
            .await?;
        rows.into_iter()
            .map(|row| Ok((row.try_get("", "action")?, row.try_get("", "run_id")?)))
            .collect()
    }

    /// How many rows `table` holds. Read straight from the database, like [`TestApp::audit_entries`], so it sees rows
    /// no endpoint lists. `table` is spliced into the query, so pass a literal.
    pub async fn count_rows(&self, table: &str) -> Result<i64> {
        let sql = format!("SELECT COUNT(*) AS n FROM {table}");
        let row = self
            .db
            .query_one_raw(Statement::from_string(self.db.get_database_backend(), sql))
            .await?
            .context("no count row")?;
        Ok(row.try_get("", "n")?)
    }

    /// An item's `arrives_at` as stored, in UTC milliseconds, which the API shows only for reminders. Read straight
    /// from the database.
    pub async fn item_arrives_at(&self, item_id: &str) -> Result<Option<i64>> {
        let id: uuid::Uuid = item_id.parse()?;
        let sql = format!("SELECT arrives_at FROM items WHERE id = '{id}'");
        let row = self
            .db
            .query_one_raw(Statement::from_string(self.db.get_database_backend(), sql))
            .await?
            .context("no item row")?;
        Ok(row.try_get("", "arrives_at")?)
    }

    /// Sets an item's stage straight in the database, without the version change, turn handling or audit entry of the
    /// edit, so a test can put an item at a turn's goal the way the edit never would. `stage` is a stage code.
    pub async fn set_item_stage(&self, item_id: &str, stage: &str) -> Result<()> {
        let id: uuid::Uuid = item_id.parse()?;
        self.db
            .execute_unprepared(&format!("UPDATE items SET stage = '{stage}' WHERE id = '{id}'"))
            .await
            .context("set item stage")?;
        Ok(())
    }

    /// Removes the heap's name from every audit diff of `entity_id` straight in the database, as entries written before
    /// the name was recorded are.
    pub async fn strip_audit_names(&self, entity_id: &str) -> Result<()> {
        let id: uuid::Uuid = entity_id.parse()?;
        let sql = format!("SELECT id, diff FROM audit_log WHERE entity_id = '{id}'");
        let found = self
            .db
            .query_all_raw(Statement::from_string(self.db.get_database_backend(), sql))
            .await?;
        for row in found {
            let row_id: String = row.try_get("", "id")?;
            let diff: String = row.try_get("", "diff")?;
            let mut diff: Value = serde_json::from_str(&diff)?;
            if let Some(map) = diff.as_object_mut() {
                map.remove("name");
            }
            self.db
                .execute_unprepared(&format!(
                    "UPDATE audit_log SET diff = '{}' WHERE id = '{row_id}'",
                    diff.to_string().replace('\'', "''")
                ))
                .await
                .context("strip audit names")?;
        }
        Ok(())
    }

    /// Archives or unarchives a heap straight in the database, without the version change or audit entry of the
    /// endpoints, so the access-control test can wrap any call in it.
    pub async fn set_heap_archived(&self, heap_id: &str, archived: bool) -> Result<()> {
        let archived_at = if archived {
            self.clock.now().as_millis().to_string()
        } else {
            "NULL".to_owned()
        };
        let id: uuid::Uuid = heap_id.parse()?;
        self.db
            .execute_unprepared(&format!(
                "UPDATE heaps SET archived_at = {archived_at} WHERE id = '{id}'"
            ))
            .await
            .context("set heap archived")?;
        Ok(())
    }
}

/// The username tests register with `email` under: its local part, lowercased, with anything but letters and digits
/// made a dash.
pub fn username_for(email: &str) -> String {
    let local = email.split('@').next().unwrap_or(email);
    local
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}
