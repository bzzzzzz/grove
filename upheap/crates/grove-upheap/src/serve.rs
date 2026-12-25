//! `grove upheap serve`: the graph's tasks in an in-memory database, answered over HTTP on localhost.
//!
//! The graph is the truth and the database an index of it. At the start the database is rebuilt from the graph; after
//! every request that changes something, it is written back, before the answer goes out; and when the
//! graph changes from outside, it is rebuilt again. All of that happens one at a time, under one mutex, so a write never
//! meets a rebuild half way.
//!
//! A write makes the graph match the database, so one made before an outside change is read would undo it. The server
//! therefore keeps what it last read or wrote of the graph, and before it changes anything it reads the graph again:
//! if that differs, the outside change is imported first. What differs is told by content, never by when.

use crate::config;
use crate::kept_tokens::{self, KeptTokens};
use crate::lock;
use crate::notices::Notices;
use crate::outside;
use crate::secret;
use crate::sign_in;
use crate::watch;
use crate::{Failure, assets};
use api::{AppState, CookieSettings};
use api_types::problem::Problem;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use domain::Duration as DomainDuration;
use graph::{GraphError, Grove, Records};
use service::auth::{NewAccount, TokenSecret};
use service::{Services, Settings, SystemClock};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError};
use std::time::Duration;
use store::DatabaseConnection;
use tokio::net::TcpListener;
use tokio::sync::Mutex;

/// What the owner's token is named in their list of tokens.
const TOKEN_NAME: &str = "This Mac";

/// How long a web session lasts, as Upheap's server does by default.
const SESSION_DAYS: u32 = 30;

/// What the handlers and the tasks around them share.
struct Server {
    db: DatabaseConnection,
    grove: Grove,
    /// Held while a change is made and written, and while the graph is read again.
    turn: Mutex<()>,
    /// What the graph held when the server last read or wrote it. Only used under the turn.
    snapshot: std::sync::Mutex<Records>,
    /// Whether the database may hold what the graph doesn't, and the graph can't be read to tell: it answers nothing
    /// until `catch_up` has read the graph again.
    unsure: AtomicBool,
}

/// What came of writing the database to the graph.
enum Written {
    /// It is in the graph, as far as the server knows, or the graph turned out to hold it after all.
    Kept,
    /// It isn't, and the database was rebuilt without it.
    NotKept,
    /// It may or may not be, and the graph can't be read to tell.
    Unsure,
}

pub async fn serve() -> Result<(), Failure> {
    let home = std::env::home_dir().unwrap_or_default();
    let path = config::path(&home);
    let served = config::read_served(&config::read(&path)?, &path, &home)?;
    let graph = served.graph;
    if !graph.join("graph.toml").is_file() {
        return Err(Failure::Said(format!(
            "{} is not a graph: there is no graph.toml in it. Run grove upheap setup.",
            graph.display()
        )));
    }
    let _lock = lock::take(&graph)?;
    let token = secret::token()?
        .ok_or_else(|| Failure::Said("There is no token in the Keychain. Run grove upheap setup.".to_owned()))?;
    let grove = Grove::new(secret::grove()?, &graph);
    init_tracing();

    let db = store::connect("sqlite::memory:", 1).await?;
    store::run_migrations(&db).await?;
    let base_url = format!("http://127.0.0.1:{}", served.port);
    let services = Services::new(db.clone(), Arc::new(SystemClock), settings(&base_url));
    let server = Arc::new(Server {
        db: db.clone(),
        grove,
        turn: Mutex::new(()),
        snapshot: std::sync::Mutex::default(),
        unsure: AtomicBool::new(false),
    });
    // The snapshot is taken before the graph is imported, so a change between the two is imported at the next request.
    server.try_import().await?;
    let (owner, folder, is_new) = match store::users::find_first_user(&db).await? {
        Some(user) => (user.id, served.folder.as_deref(), false),
        None => {
            let folder = served.folder.as_deref().unwrap_or(config::DEFAULT_FOLDER);
            (make_owner(&services).await?, Some(folder), true)
        }
    };
    let is_renamed = match folder {
        Some(folder) => services.name_first_heap(owner, folder).await?,
        None => false,
    };
    if is_new || is_renamed || server.has_old_layout() {
        server.try_write().await?;
    }
    let own = services
        .keep_personal_token(owner, TOKEN_NAME, &TokenSecret::from_client(token))
        .await?;
    kept_tokens::load(&home, &db, owner)
        .await
        .map_err(|error| Failure::Said(format!("the tokens made before can't be read: {error}")))?;
    let tokens = Arc::new(KeptTokens::new(&home, db.clone(), owner, own));

    // Watched after the import, and anything that came between is found by the snapshot.
    let watched = watch::watch(&graph).map_err(|source| Failure::Said(format!("can't watch the graph: {source}")))?;
    let notices = Notices::new(services.clone(), db, owner, secret::grove()?, graph.clone());
    let cookies = CookieSettings {
        secure: false,
        max_age: Duration::from_secs(u64::from(SESSION_DAYS) * 24 * 60 * 60),
    };
    let app = api::router(AppState {
        services: services.clone(),
        cookies: cookies.clone(),
    })
    .merge(sign_in::routes(services.clone(), cookies));
    let state = (Arc::clone(&server), Arc::new(notices));
    let inside = outside::Inside {
        port: served.port,
        services: services.clone(),
        grove: secret::grove()?,
        graph: graph.clone(),
    };
    let app = assets::app(app)
        .layer(middleware::from_fn_with_state((tokens, services), kept_tokens::keep))
        .layer(middleware::from_fn_with_state(state, write_back))
        // The last is asked first.
        .layer(middleware::from_fn_with_state(inside, outside::keep_out));

    let listener = TcpListener::bind(("127.0.0.1", served.port))
        .await
        .map_err(|source| Failure::Said(format!("can't listen on 127.0.0.1:{}: {source}", served.port)))?;
    tracing::info!("serving Upheap from {} on {base_url}", graph.display());
    tokio::spawn(read_when_changed(Arc::clone(&server), watched));
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .map_err(|source| Failure::Said(format!("the server failed: {source}")))?;

    let _turn = server.turn.lock().await;
    // Not what an outside change left of the graph undone.
    if server.catch_up().await {
        server.write().await;
    }
    Ok(())
}

/// What Upheap's server is set up with, for one person on this machine.
fn settings(base_url: &str) -> Settings {
    Settings {
        session_ttl: DomainDuration::from_days(i64::from(SESSION_DAYS)),
        base_url: base_url.to_owned(),
        documents: service::DocumentLimits::default(),
    }
}

/// Makes the owner, so the personal team and everything it makes exist, and returns their id. The owner has no
/// password: they get in by their token, and the web app by a link.
async fn make_owner(services: &Services) -> Result<domain::UserId, Failure> {
    let username = std::env::var("USER")
        .map_err(|_| Failure::Said("USER is not set, and the owner's username is it.".to_owned()))?;
    let owner = services
        .create_account(NewAccount {
            email: &format!("{username}@localhost"),
            username: &username,
            display_name: &username,
        })
        .await?;
    Ok(owner.id)
}

impl Server {
    /// Whether the graph still has the folder that Grove 0.2.0 kept the heaps in.
    fn has_old_layout(&self) -> bool {
        graph::is_old_layout(&self.snapshot.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// The graph's records, read off the async threads.
    async fn read(&self) -> Result<Records, GraphError> {
        let grove = self.grove.clone();
        tokio::task::spawn_blocking(move || graph::read(&grove)).await?
    }

    /// Rebuilds the database from the graph. The caller holds the turn.
    async fn try_import(&self) -> Result<(), GraphError> {
        let seen = self.read().await?;
        graph::import(&self.grove, &self.db).await?;
        *self.snapshot.lock().unwrap_or_else(PoisonError::into_inner) = seen;
        Ok(())
    }

    /// Writes the database to the graph, and takes the graph as it is as what was last written, when it is the database.
    /// The caller holds the turn.
    async fn try_write(&self) -> Result<(), GraphError> {
        let base = self.snapshot.lock().unwrap_or_else(PoisonError::into_inner).clone();
        graph::write(&self.grove, &self.db, &base).await?;
        // An outside change that came since the write is not what was written: it is left to `catch_up`.
        let seen = self.read().await?;
        let want = graph::export(&self.db).await?;
        if graph::plan(&seen, &want)?.is_empty() {
            *self.snapshot.lock().unwrap_or_else(PoisonError::into_inner) = seen;
        }
        Ok(())
    }

    /// Writes the database to the graph. When that fails it is not known that nothing was written: `grove` finishes an
    /// interrupted write the next time it runs. So the database is rebuilt from the graph, and what the request made is
    /// kept when the rebuilt database holds it. The caller holds the turn.
    async fn write(&self) -> Written {
        let Err(error) = self.try_write().await else {
            return Written::Kept;
        };
        tracing::error!(error = %loggable(&error), "can't write the database to the graph; rebuilding it from the graph");
        let before = graph::rows(&self.db).await;
        if let Err(error) = self.try_import().await {
            tracing::error!(error = %loggable(&error), "can't rebuild the database from the graph");
            // The database holds what the graph may not: nothing is known of the graph, so the next time it can be
            // read, it is imported.
            self.snapshot.lock().unwrap_or_else(PoisonError::into_inner).clear();
            self.unsure.store(true, Ordering::SeqCst);
            return Written::Unsure;
        }
        match (before, graph::rows(&self.db).await) {
            (Ok(before), Ok(after)) if before == after => {
                tracing::info!("the change was written to the graph after all");
                Written::Kept
            }
            _ => Written::NotKept,
        }
    }

    /// Rebuilds the database from the graph, when the graph isn't what the server last read or wrote. Whether the
    /// database now holds the graph: a graph that can't be read is left alone, and the database keeps its state until it
    /// can. The caller holds the turn.
    async fn catch_up(&self) -> bool {
        let seen = match self.read().await {
            Ok(seen) => seen,
            Err(error) => {
                tracing::error!(error = %loggable(&error), "can't read the graph; the database is kept as it is");
                return false;
            }
        };
        if *self.snapshot.lock().unwrap_or_else(PoisonError::into_inner) == seen {
            self.unsure.store(false, Ordering::SeqCst);
            return true;
        }
        match self.try_import().await {
            Ok(()) => {
                self.unsure.store(false, Ordering::SeqCst);
                tracing::info!("read the graph again");
                true
            }
            Err(error) => {
                tracing::error!(error = %loggable(&error), "can't read the graph again; the database is kept as it is");
                false
            }
        }
    }
}

/// What a graph error says in the log: which `grove` command failed and how, or what kind of trouble, and never what
/// `grove` printed or which record it was about, as a record's name is its title.
pub(crate) fn loggable(error: &GraphError) -> String {
    match error {
        GraphError::Grove { command, status, .. } => format!("grove {command} failed ({status})"),
        GraphError::File { .. } => "a file of the graph can't be read".to_owned(),
        GraphError::NoId { .. } => "a record has no upheap_id".to_owned(),
        GraphError::UnknownType { kind, .. } => format!("a record has the type {kind}, which the mirror doesn't know"),
        GraphError::UnknownField { table, field, .. } => format!("a field {field} is no column of {table}"),
        GraphError::BadField { field, expected, .. } => format!("the field {field} of a record isn't a {expected}"),
        GraphError::NameClash { .. } => "two records have the same name, even with their key added".to_owned(),
        GraphError::ParentMissing { .. } => "a record comes before its parent".to_owned(),
        GraphError::ImageType { .. } => "an image has a type a document doesn't take".to_owned(),
        GraphError::BlobBytes { table, .. } => format!("a row of {table} holds bytes the mirror can't read"),
        GraphError::Blocks { id, .. } => format!("the version {id} holds no blocks"),
        GraphError::Json(source) => format!(
            "grove printed JSON that can't be read ({:?} error, line {})",
            source.classify(),
            source.line()
        ),
        GraphError::Database(source) => format!("the database failed ({})", store::database_error_kind(source)),
        GraphError::ColumnType { table, column, .. } => {
            format!("the column {table}.{column} has a type the mirror doesn't map")
        }
        GraphError::Orphan { table, id, .. } => format!("the row {id} of {table} belongs to one that isn't there"),
        // Its text holds what the task said when it panicked.
        GraphError::Task(source) if source.is_panic() => "a task panicked".to_owned(),
        GraphError::Task(_) => "a task was stopped".to_owned(),
        GraphError::Spawn { .. } => error.to_string(),
    }
}

/// After a request that changes something, writes the graph before the answer is sent, on top of what the graph holds
/// by then. When the graph can't be taken as it is, or the write fails and the rebuilt database doesn't hold what the
/// request made, the answer is 503, and it says whether the change was kept. While it isn't known, nothing is answered.
///
/// What it left for the owner is told once it is written.
async fn write_back(
    State((server, notices)): State<(Arc<Server>, Arc<Notices>)>,
    request: Request,
    next: Next,
) -> Response {
    if matches!(*request.method(), Method::GET | Method::HEAD | Method::OPTIONS) {
        if server.unsure.load(Ordering::SeqCst) {
            return refusal(Refusal::Unsure, request.headers().get("x-request-id"));
        }
        return next.run(request).await;
    }
    let asked = request.headers().get("x-request-id").cloned();
    let _turn = server.turn.lock().await;
    if !server.catch_up().await {
        return refusal(Refusal::NotKept, asked.as_ref());
    }
    // After the graph was read again, so what came with that isn't new.
    let before = match notices.agents(&request) {
        Some(request) => notices.look(request).await,
        None => None,
    };
    let response = next.run(request).await;
    match server.write().await {
        Written::Kept => {
            if let Some(before) = before.filter(|_| response.status().is_success()) {
                notices.tell(before).await;
            }
            response
        }
        Written::NotKept => refusal(Refusal::NotKept, response.headers().get("x-request-id")),
        Written::Unsure => refusal(Refusal::Unsure, response.headers().get("x-request-id")),
    }
}

enum Refusal {
    NotKept,
    Unsure,
}

/// The answer to a change that wasn't kept, or may not have been, in the API's problem shape.
fn refusal(why: Refusal, request_id: Option<&HeaderValue>) -> Response {
    let (code, title) = match why {
        Refusal::NotKept => (
            "graph_not_written",
            "The change couldn't be written to the graph, so it was not kept",
        ),
        Refusal::Unsure => (
            "graph_write_unsure",
            "The change may not have been written to the graph, which can't be read now; try again later",
        ),
    };
    let problem = Problem {
        code: code.to_owned(),
        title: title.to_owned(),
        status: StatusCode::SERVICE_UNAVAILABLE.as_u16(),
        field: None,
        hint: None,
        item_key: None,
        highest: None,
        merge_reach: None,
        descendants: None,
        request_id: request_id.and_then(|id| id.to_str().ok()).map(str::to_owned),
    };
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::CONTENT_TYPE, "application/problem+json")],
        axum::Json(problem),
    )
        .into_response()
}

/// Reads the graph again after each change made from outside, once the changes that come together have come.
async fn read_when_changed(server: Arc<Server>, mut watched: watch::Watched) {
    while watched.changes.recv().await.is_some() {
        tokio::time::sleep(watch::GATHER).await;
        while watched.changes.try_recv().is_ok() {}
        let _turn = server.turn.lock().await;
        server.catch_up().await;
    }
}

/// The log is one line at the start and the errors: what the service prints, and no content of the graph. It is set by
/// `RUST_LOG` when that is set.
fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn,grove_upheap=info"));
    // The service puts the time on each line it prints.
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .without_time()
        .with_ansi(false)
        .with_target(false)
        .init();
}

/// Resolves on SIGTERM or Ctrl-C. In-flight requests then drain before the server stops.
async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            tracing::warn!(%error, "can't listen for Ctrl-C");
            std::future::pending::<()>().await;
        }
    };
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => {
                tracing::warn!(%error, "can't listen for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    const TEXT: &str = "Water the plants";

    #[gtest]
    #[tokio::test]
    async fn the_log_quotes_nothing_of_the_graph() -> googletest::Result<()> {
        let json = serde_json::from_str::<u32>(&format!("\"{TEXT}\"")).err().or_fail()?;
        assert!(json.to_string().contains(TEXT));
        let task = tokio::spawn(async { std::panic::resume_unwind(Box::new(TEXT)) });
        let task = task.await.err().or_fail()?;
        assert!(task.to_string().contains(TEXT));
        let errors = [
            (
                GraphError::Json(json),
                "grove printed JSON that can't be read (Data error, line 1)",
            ),
            (
                GraphError::Database(store::DbErr::Type(TEXT.to_owned())),
                "the database failed (type error)",
            ),
            (
                GraphError::ColumnType {
                    table: "items".to_owned(),
                    column: "title".to_owned(),
                    declared: TEXT.to_owned(),
                },
                "the column items.title has a type the mirror doesn't map",
            ),
            (
                GraphError::Orphan {
                    table: "items".to_owned(),
                    id: "7".to_owned(),
                    owner: TEXT.to_owned(),
                },
                "the row 7 of items belongs to one that isn't there",
            ),
            (GraphError::Task(task), "a task panicked"),
        ];

        for (error, said) in errors {
            expect_that!(loggable(&error), eq(said));
        }
        Ok(())
    }

    /// What the server prints when it can't start.
    #[gtest]
    fn a_failed_start_quotes_no_value() {
        let corrupt = || store::StoreError::corrupt("items", "7", format!("unknown state {TEXT:?}"));

        let store = Failure::from(corrupt());
        let service = Failure::from(service::ServiceError::Store(corrupt()));

        expect_that!(store.to_string(), eq("row 7 in items is invalid"));
        expect_that!(service.to_string(), eq("storage failed"));
    }
}
