//! `grove classify serve`: the review's API and web app on 127.0.0.1.
//!
//! Every request reads the graph again, and every step goes through the functions of the commands `accept`, `back`,
//! `retry` and `correct`. The graphs are those `grove` lets the classifier use and whose entry lists it.
//!
//! The log holds the start, and failures by their kind only: never a record's name, its content, nor what the agent
//! said.

use super::asked::{Asked, End};
use super::{content, thumbnail};
use crate::graph::{self, Refusal, Tg, Tree};
use crate::question::INBOX;
use crate::run::Outcome;
use crate::{Failure, agent, review, run, status};
use axum::extract::{Path as UrlPath, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use grove_local::app_path::AppPath;
use grove_local::graph_limit::GraphLimit;
use grove_local::guard::Guard;
use grove_local::own_link::{self, ASK_PATH, Ask, SPEND_PATH};
use grove_local::record_file::FileError;
use grove_local::session::{self, Sessions};
use grove_local::shell;
use grove_local::sign_in::{Codes, land, refused};
use grove_local::web_app::WebApp;
use grove_local::{asked_by_frame, html_block};
use rust_embed::Embed;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::Semaphore;

/// How long a session is good, if the server isn't started again.
const SESSION: Duration = Duration::from_secs(7 * 24 * 3600);

/// How long requests may go on once the server is asked to end. A step is one change by `grove`, which ends it by itself.
const ENDS_WITHIN: Duration = Duration::from_secs(2);

/// How many thumbnails are made at once.
const PICTURES: usize = 2;

#[derive(Embed)]
#[folder = "web/dist"]
#[allow_missing = true]
struct WebAssets;

/// What the handlers share.
struct Shared {
    grove: PathBuf,
    secret: String,
    own_pages: Guard,
    web_app: WebApp,
    /// Each for the page to land on.
    codes: Codes<AppPath>,
    sessions: Sessions,
    asked: Asked,
    pictures: Arc<Semaphore>,
    /// Where the copies are that pictures are made of.
    copies: PathBuf,
}

type App = State<Arc<Shared>>;

/// Writes a line to the log.
pub fn log(line: &str) {
    // Nowhere to report a failure to print it.
    let _ = crate::print(line);
}

/// Serves the page until the process is stopped.
pub fn serve() -> Result<(), Failure> {
    let failed = |what: &str, source: std::io::Error| Failure::Page(format!("{what}: {source}"));
    let (grove, port) = (super::grove()?, super::port()?);
    let runtime = tokio::runtime::Runtime::new().map_err(|source| failed("the server can't start", source))?;
    let copies = thumbnail::folder_of_copies();
    let served = runtime.block_on(async {
        let listener = TcpListener::bind(("127.0.0.1", port))
            .await
            .map_err(|source| failed(&format!("can't listen on 127.0.0.1:{port}"), source))?;
        // With the port taken, so that of two servers only one makes a secret.
        let secret = own_link::read_or_make_secret(&grove).map_err(|error| Failure::Page(error.to_string()))?;
        // The same, so that none is emptied under a server that uses it.
        if let Err(error) = thumbnail::empty_copies(&copies) {
            log(&format!("the folder for pictures can't be made: {}", error.kind()));
        }
        let mut terminated = signal(SignalKind::terminate()).map_err(|source| failed("the signals", source))?;
        let shared = Arc::new(Shared {
            grove,
            secret,
            // Mermaid's frame loads its scripts from the assets.
            own_pages: Guard::new(port).with_open_assets(),
            web_app: WebApp::new(
                |path| WebAssets::get(path).map(|file| file.data),
                "The web app wasn't built into this binary. Build it with bazelisk, or run `pnpm run build` in crates/classify/web and rebuild.",
            ),
            codes: Codes::default(),
            sessions: Sessions::new("classify", port, SESSION),
            asked: Asked::default(),
            pictures: Arc::new(Semaphore::new(PICTURES)),
            copies: copies.clone(),
        });
        let left = copies.clone();
        log(&format!("serving the review on http://127.0.0.1:{port}/"));
        axum::serve(listener, router(shared))
            .with_graceful_shutdown(async move {
                tokio::select! {
                    _ = terminated.recv() => {},
                    _ = tokio::signal::ctrl_c() => {},
                }
                thread::spawn(move || {
                    thread::sleep(ENDS_WITHIN);
                    let _ = thumbnail::remove_copies(&left);
                    std::process::exit(0);
                });
            })
            .await
            .map_err(|source| failed("the server failed", source))
    });
    // An agent may be thinking still, which isn't waited for.
    runtime.shutdown_background();
    // Nor is a picture. What can't be deleted now is at the next start.
    let _ = thumbnail::remove_copies(&copies);
    served
}

fn router(shared: Arc<Shared>) -> Router {
    Router::new()
        .route(ASK_PATH, post(make_code))
        .route(SPEND_PATH, get(spend_code))
        .route("/api/graphs", get(graphs))
        .route("/api/graphs/{graph}", get(list))
        .route("/api/graphs/{graph}/accept", post(accept))
        .route("/api/graphs/{graph}/back", post(back))
        .route("/api/graphs/{graph}/retry", post(retry))
        .route("/api/graphs/{graph}/correct", get(draft).post(correct))
        .route("/api/graphs/{graph}/content", get(describe_content))
        .route("/api/graphs/{graph}/image", get(image))
        .route("/api/graphs/{graph}/thumbnail", get(thumbnail))
        .route("/api/graphs/{graph}/frame", get(frame))
        .route("/api/{*rest}", get(no_such_api))
        .fallback(web_app)
        .layer(middleware::from_fn_with_state(Arc::clone(&shared), admit))
        .with_state(shared)
}

/// Lets in only the server's own pages, and those only with a session.
async fn admit(State(shared): App, request: Request, next: Next) -> Response {
    let (method, path) = (request.method(), request.uri().path());
    let needs_no_session = match *method {
        // Each has its own proof.
        Method::POST => path == ASK_PATH,
        // The app's code is the same for everyone, and Mermaid's frame, which has no cookies, loads it too. So is the
        // icon, which a phone may ask for without them.
        _ => path == SPEND_PATH || path == "/apple-touch-icon.png" || path.starts_with("/assets/"),
    };
    let mut response = if !shared.own_pages.admits(method, request.uri(), request.headers()) {
        Refused {
            status: StatusCode::FORBIDDEN,
            code: "forbidden",
            message: "Only the review's own pages may ask it.".to_owned(),
        }
        .into_response()
    } else if needs_no_session {
        next.run(request).await
    } else {
        match shared.sessions.check(method, request.headers(), Instant::now()) {
            Ok(()) => next.run(request).await,
            Err(session::Refusal::SignedOut) if !path.starts_with("/api/") => signed_out(),
            Err(refusal) => {
                let (status, code) = match refusal {
                    session::Refusal::SignedOut => (StatusCode::UNAUTHORIZED, "signed_out"),
                    session::Refusal::NoCsrfHeader => (StatusCode::FORBIDDEN, "forbidden"),
                };
                let message = refusal.to_string();
                Refused { status, code, message }.into_response()
            }
        }
    };
    let headers = response.headers_mut();
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    // What is said of a record is kept nowhere.
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    response
}

fn signed_out() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        [
            (header::CONTENT_SECURITY_POLICY, shell::framed("default-src 'none'")),
            (header::REFERRER_POLICY, "no-referrer".to_owned()),
        ],
        Html(
            "<!doctype html><title>Classifier</title><p>You are signed out. Open the page from Grove's menu, or run \
             <code>grove classify open</code>.",
        ),
    )
        .into_response()
}

/// Why a request isn't answered, as `{code, message}`.
#[derive(Debug)]
pub struct Refused {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
}

impl Refused {
    pub fn missing(message: &str) -> Refused {
        Refused {
            status: StatusCode::NOT_FOUND,
            code: "not_found",
            message: message.to_owned(),
        }
    }
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        let said = json!({"code": self.code, "message": self.message});
        (self.status, Json(said)).into_response()
    }
}

impl From<Failure> for Refused {
    fn from(failure: Failure) -> Refused {
        let (status, code) = match &failure {
            Failure::Tg { code: 4, .. } => (StatusCode::NOT_FOUND, "not_found"),
            Failure::NotOn => (StatusCode::CONFLICT, "not_on"),
            Failure::Tg { code: 3, .. }
            | Failure::Refused(_)
            | Failure::Unusable(_)
            | Failure::NoAgent(_)
            | Failure::Config(_) => (StatusCode::CONFLICT, "refused"),
            _ => {
                log(&failure.kind());
                (StatusCode::BAD_GATEWAY, "failed")
            }
        };
        Refused {
            status,
            code,
            message: say(failure),
        }
    }
}

impl From<FileError> for Refused {
    fn from(error: FileError) -> Refused {
        if let FileError::Io(source) = &error {
            log(&format!("a record's file can't be read: {}", source.kind()));
        }
        Refused::missing(&format!("{error}."))
    }
}

/// A failure as a sentence for the person.
fn say(failure: Failure) -> String {
    match failure {
        Failure::Tg { message, .. } => Refusal::read(&message).map_or(message, Refusal::reason),
        other => other.to_string(),
    }
}

type Answer = Result<Response, Refused>;

/// Does what reads files and runs `grove` beside the requests.
async fn beside<T: Send + 'static>(work: impl FnOnce() -> Result<T, Refused> + Send + 'static) -> Result<T, Refused> {
    tokio::task::spawn_blocking(work).await.unwrap_or_else(|_| {
        log("a request failed");
        Err(Refused {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            code: "failed",
            message: "Something went wrong.".to_owned(),
        })
    })
}

async fn make_code(State(shared): App, headers: HeaderMap, Json(ask): Json<Ask>) -> Response {
    own_link::answer(&shared.codes, &shared.secret, &headers, &ask)
}

#[derive(Deserialize)]
struct Spent {
    #[serde(default)]
    code: String,
}

/// Spends a code: starts a session and goes to the page the code was made for.
async fn spend_code(State(shared): App, Query(spent): Query<Spent>) -> Response {
    let now = Instant::now();
    match shared.codes.spend(&spent.code, now) {
        Some(path) => land(shared.sessions.start(now), &path),
        None => refused("Classifier", "grove classify open"),
    }
}

async fn web_app(State(shared): App, uri: Uri, request: HeaderMap) -> Response {
    shared.web_app.answer(&uri, &request)
}

async fn no_such_api() -> Refused {
    Refused::missing("There is no such address in the API.")
}

fn open(shared: &Shared, root: PathBuf) -> Tg {
    Tg {
        bin: shared.grove.clone(),
        root,
        quiet: true,
    }
}

/// Each graph the page goes over: its name, and what its status says, or why it can't be told.
async fn graphs(State(shared): App, limit: GraphLimit) -> Answer {
    let listed = beside(move || {
        let listed = graph::list_graphs(&shared.grove)?;
        Ok(thread::scope(|scope| {
            let told: Vec<_> = listed
                .into_iter()
                .filter(|graph| limit.admits(&graph.name))
                .map(|graph| scope.spawn(|| tell_graph(&shared, graph)))
                .collect();
            told.into_iter().filter_map(|told| told.join().ok()).collect::<Vec<_>>()
        }))
    })
    .await?;
    Ok(Json(listed).into_response())
}

fn tell_graph(shared: &Shared, graph: graph::Listed) -> Value {
    let name = graph.name;
    if let Some(problem) = graph.problem {
        return json!({"name": name, "problem": problem});
    }
    let grove = open(shared, graph.root);
    match grove.tree() {
        Ok(tree) => {
            let mut told = status::count(&grove, &tree);
            told["name"] = json!(name);
            told
        }
        Err(failure) => json!({"name": name, "problem": Refused::from(failure).message}),
    }
}

/// The graph named so. `grove graphs` gives no two graphs one name.
fn find_graph(shared: &Shared, limit: &GraphLimit, name: &str) -> Result<Tg, Refused> {
    let graph = graph::list_graphs(&shared.grove)?
        .into_iter()
        .find(|graph| graph.name == name && limit.admits(name))
        .ok_or_else(|| Refused {
            status: StatusCode::NOT_FOUND,
            code: "unknown_graph",
            message: format!(
                "The classifier isn't on for a graph named {name}. If you run it there by hand, grove classify review \
                 goes over it in Terminal."
            ),
        })?;
    match graph.problem {
        None => Ok(open(shared, graph.root)),
        Some(message) => Err(Refused {
            status: StatusCode::CONFLICT,
            code: "unusable",
            message,
        }),
    }
}

/// Does one thing on the graph of the address, beside the requests.
async fn on_graph<T: Send + 'static>(
    shared: &Arc<Shared>,
    limit: GraphLimit,
    graph: String,
    work: impl FnOnce(&Shared, Tg) -> Result<T, Refused> + Send + 'static,
) -> Result<T, Refused> {
    let shared = Arc::clone(shared);
    beside(move || {
        let grove = find_graph(&shared, &limit, &graph)?;
        work(&shared, grove)
    })
    .await
}

/// How long a list waits for a record that is being moved. The move itself takes an instant.
const MOVING: Duration = Duration::from_secs(2);

/// What a list is made of.
struct Listing {
    tree: Tree,
    items: Vec<Value>,
    /// Where the captures went that were filed.
    moved: Vec<Value>,
}

/// Reads the graph again while an answer is just being put in it. Read meanwhile, a file may be gone from under the
/// reading, or a record from the list before it is known where to, and the page would stop looking.
fn read_settled(shared: &Shared, grove: &Tg) -> Result<Listing, Failure> {
    let until = Instant::now() + MOVING;
    loop {
        let asked = shared.asked.open(&grove.root);
        let read = review::ready(grove).map(|tree| {
            let mut items = review::items(grove, &tree);
            let moved = shared.asked.tell(&grove.root, &mut items);
            Listing { tree, items, moved }
        });
        // What was being asked about before the reading is still there, and still asked about after it.
        let is_settled = asked.iter().all(|path| {
            read.as_ref().is_ok_and(|listing| {
                let mut items = listing.items.iter();
                items.any(|item| item["path"] == path.as_str() && item["asking"] == true)
            })
        });
        if is_settled || Instant::now() >= until {
            return read;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// What there is to go over in the graph, as `grove classify list` has it, with what the agent is being asked again; how
/// many captures wait for a run; and why the last run failed, if it did.
async fn list(State(shared): App, limit: GraphLimit, UrlPath(graph): UrlPath<String>) -> Answer {
    let listed = on_graph(&shared, limit, graph, |shared, grove| {
        let Listing { tree, mut items, moved } = read_settled(shared, &grove)?;
        for item in items.iter_mut().filter_map(Value::as_object_mut) {
            // The page asks for a record's file by the record.
            item.remove("file");
        }
        Ok(json!({
            "items": items,
            "moved": moved,
            "waiting": run::waiting(&tree).len(),
            "last_run": run::read_end(&grove),
        }))
    })
    .await?;
    Ok(Json(listed).into_response())
}

/// A record as the list gave it.
#[derive(Deserialize)]
struct Step {
    path: String,
    revision: String,
}

#[derive(Deserialize)]
struct Corrected {
    path: String,
    revision: String,
    text: String,
}

/// Where a record is after a step.
fn landed(path: &str) -> Answer {
    Ok(Json(json!({"path": path})).into_response())
}

async fn accept(
    State(shared): App,
    limit: GraphLimit,
    UrlPath(graph): UrlPath<String>,
    Json(step): Json<Step>,
) -> Answer {
    let path = on_graph(&shared, limit, graph, move |_, grove| {
        Ok(review::accept_one(&grove, &step.path, &step.revision)?)
    });
    landed(&path.await?)
}

async fn back(
    State(shared): App,
    limit: GraphLimit,
    UrlPath(graph): UrlPath<String>,
    Json(step): Json<Step>,
) -> Answer {
    let path = on_graph(&shared, limit, graph, move |_, grove| {
        Ok(review::back_one(&grove, &step.path, &step.revision)?)
    });
    landed(&path.await?)
}

async fn correct(
    State(shared): App,
    limit: GraphLimit,
    UrlPath(graph): UrlPath<String>,
    Json(step): Json<Corrected>,
) -> Answer {
    let path = on_graph(&shared, limit, graph, move |_, grove| {
        Ok(review::correct_one(&grove, &step.path, &step.revision, &step.text)?)
    });
    landed(&path.await?)
}

/// Has the agent asked again about a record that failed, and answers at once: the list tells when it is done.
async fn retry(
    State(shared): App,
    limit: GraphLimit,
    UrlPath(graph): UrlPath<String>,
    Json(step): Json<Step>,
) -> Answer {
    let Step { path, revision } = step;
    let (asked, read) = (path.clone(), revision.clone());
    let (grove, agent, record) = on_graph(&shared, limit, graph, move |_, grove| {
        let record = review::find_to_retry(&grove, &asked, &read)?;
        let agent = agent::read(&grove)?;
        Ok((grove, agent, record))
    })
    .await?;
    // From here on nothing is waited for, so what begins is always ended.
    if shared.asked.begin(&grove.root, &path, &revision) {
        tokio::spawn(async move {
            let root = grove.root.clone();
            let is_capture = record.starts_with(&format!("{INBOX}/"));
            let ended = tokio::task::spawn_blocking(move || run::file(&grove, &agent, &record)).await;
            let end = match ended {
                Ok(Ok((Outcome::Filed, to))) if is_capture => End {
                    to: Some(to),
                    why: None,
                },
                Ok(Ok((Outcome::Left, why))) => End {
                    to: None,
                    why: Some(why),
                },
                // It is on the record.
                Ok(Ok(_)) => End::default(),
                Ok(Err(failure)) => End {
                    to: None,
                    why: Some(Refused::from(failure).message),
                },
                Err(_) => End {
                    to: None,
                    why: Some("Something went wrong.".to_owned()),
                },
            };
            shared.asked.end(&root, &path, end);
        });
    }
    Ok(StatusCode::ACCEPTED.into_response())
}

#[derive(Deserialize)]
struct Of {
    path: String,
    /// Another path to try when the first finds nothing.
    or: Option<String>,
    /// The number of an `html` block.
    block: Option<usize>,
}

/// The text to correct.
async fn draft(State(shared): App, limit: GraphLimit, UrlPath(graph): UrlPath<String>, Query(of): Query<Of>) -> Answer {
    let text = on_graph(&shared, limit, graph, move |_, grove| {
        Ok(review::draft_one(&grove, &of.path)?)
    })
    .await?;
    Ok(Json(json!({"text": text})).into_response())
}

async fn describe_content(
    State(shared): App,
    limit: GraphLimit,
    UrlPath(graph): UrlPath<String>,
    Query(of): Query<Of>,
) -> Answer {
    let shown = on_graph(&shared, limit, graph, move |_, grove| {
        content::describe(&grove, &of.path)
    })
    .await?;
    Ok(Json(shown).into_response())
}

async fn image(State(shared): App, limit: GraphLimit, UrlPath(graph): UrlPath<String>, Query(of): Query<Of>) -> Answer {
    on_graph(&shared, limit, graph, move |_, grove| {
        content::image(&grove, &of.path, of.or.as_deref())
    })
    .await
}

async fn thumbnail(
    State(shared): App,
    limit: GraphLimit,
    UrlPath(graph): UrlPath<String>,
    Query(of): Query<Of>,
) -> Answer {
    // Waited for here, so a page that has gone on doesn't have its pictures made. The semaphore is never closed.
    let permit = Arc::clone(&shared.pictures).acquire_owned().await.ok();
    on_graph(&shared, limit, graph, move |shared, grove| {
        // Until the picture is made, also when the page has gone on by then.
        let _permit = permit;
        content::picture(&grove, &of.path, &shared.copies)
    })
    .await
}

/// An `html` block of a record's text as a page (`html_block::response`), sent only to a frame.
async fn frame(
    State(shared): App,
    limit: GraphLimit,
    UrlPath(graph): UrlPath<String>,
    Query(of): Query<Of>,
    request: HeaderMap,
) -> Answer {
    let block = of.block.filter(|_| asked_by_frame(&request));
    let n = block.ok_or_else(|| Refused::missing("There is no such HTML block."))?;
    let html = on_graph(&shared, limit, graph, move |_, grove| {
        content::html(&grove, &of.path, n)
    })
    .await?;
    Ok(html_block::response(&html))
}
