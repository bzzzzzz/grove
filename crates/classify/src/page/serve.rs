//! `grove classify serve`: the review's API and web app on 127.0.0.1.
//!
//! Every request reads the graph again, and every step is one of `grove suggestions` or `grove capture`. The graphs are
//! those whose entry lists the classifier, and those it may use that have suggestions of others.
//!
//! The log holds the start, and failures by their kind only: never a record's name, its content, nor what the agent
//! said.

use super::{content, thumbnail, upload};
use crate::form::{Form, path_of};
use crate::graph::{self, Refusal, Tg, Tree};
use crate::question::INBOX;
use crate::run::{self, Reading};
use crate::{Failure, agent, on, review, status};
use axum::extract::{Path as UrlPath, Query, Request, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use grove_local::answer::{Refused, guard_headers, plain_page};
use grove_local::graph_limit::GraphLimit;
use grove_local::guard::Guard;
use grove_local::own_link::{self, ASK_PATH, Ask, SPEND_PATH, Spent};
use grove_local::record_file::FileError;
use grove_local::server::listen;
use grove_local::session::{self, Sessions};
use grove_local::shell;
use grove_local::sign_in::Codes;
use grove_local::web_app::WebApp;
use grove_local::{asked_by_frame, embedded_web_app, html_block};
use grove_pages::app_path::AppPath;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::Semaphore;

/// How long a session is good, if the server isn't started again.
const SESSION: Duration = Duration::from_secs(7 * 24 * 3600);

/// How long requests may go on once the server is asked to end. A step is one change by `grove`, which ends it by itself.
const ENDS_WITHIN: Duration = Duration::from_secs(2);

/// How many thumbnails are made at once.
const PICTURES: usize = 2;

/// What the handlers share.
struct Shared {
    grove: PathBuf,
    secret: String,
    own_pages: Guard,
    web_app: WebApp,
    /// Each for the page to land on.
    codes: Codes<AppPath>,
    sessions: Sessions,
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
        let listener = listen(port).await.map_err(Failure::Page)?;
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
            web_app: embedded_web_app!("web/dist", "crates/classify/web"),
            codes: Codes::default(),
            sessions: Sessions::new("classify", port, SESSION),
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
        .route("/api/graphs/{graph}/choices", get(choices))
        .route("/api/graphs/{graph}/accept", post(accept))
        .route("/api/graphs/{graph}/reject", post(reject))
        .route("/api/graphs/{graph}/comment", post(comment))
        .route("/api/graphs/{graph}/correct", post(correct))
        .route("/api/graphs/{graph}/change", post(change))
        .route("/api/graphs/{graph}/file", post(add_file))
        .route("/api/graphs/{graph}/note", post(add_note))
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
        Refused::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only the review's own pages may ask it.",
        )
        .into_response()
    } else if needs_no_session {
        next.run(request).await
    } else {
        match shared.sessions.check(method, request.headers(), Instant::now()) {
            Ok(()) => next.run(request).await,
            Err(session::Refusal::SignedOut) if !path.starts_with("/api/") => signed_out(),
            Err(refusal) => Refused::from(refusal).into_response(),
        }
    };
    // What is said of a record is kept nowhere.
    guard_headers(response.headers_mut());
    response
}

fn signed_out() -> Response {
    let said = "You are signed out. Open the page from Grove's menu, or run <code>grove classify open</code>.";
    let policy = shell::framed("default-src 'none'");
    plain_page(StatusCode::UNAUTHORIZED, "Classifier", said, Some(&policy))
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
        Refused::new(status, code, say(failure))
    }
}

pub fn unreadable(error: impl Into<FileError>) -> Refused {
    let error = error.into();
    if let FileError::Io(source) = &error {
        log(&format!("a record's file can't be read: {}", source.kind()));
    }
    Refused::missing(format!("{error}."))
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
        Err(Refused::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "failed",
            "Something went wrong.",
        ))
    })
}

async fn make_code(State(shared): App, headers: HeaderMap, Json(ask): Json<Ask>) -> Response {
    own_link::answer(&shared.codes, &shared.secret, &headers, &ask)
}

async fn spend_code(State(shared): App, Query(spent): Query<Spent>) -> Response {
    own_link::spend(
        &shared.codes,
        &shared.sessions,
        &spent,
        "Classifier",
        "grove classify open",
    )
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
                .filter(|graph| limit.admits(&graph.name) && graph.is_gone_over())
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
    match grove.tree().and_then(|tree| status::count(&grove, tree)) {
        Ok(mut told) => {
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
        .find(|graph| graph.name == name && limit.admits(name) && graph.is_gone_over())
        .ok_or_else(|| {
            let message = format!(
                "There is nothing to go over in a graph named {name}, and the classifier isn't on for it. If you run it \
                 there by hand, grove classify review goes over it in Terminal."
            );
            Refused::new(StatusCode::NOT_FOUND, "unknown_graph", message)
        })?;
    match graph.problem {
        None => Ok(open(shared, graph.root)),
        Some(message) => Err(Refused::new(StatusCode::CONFLICT, "unusable", message)),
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

/// What there is to go over in the graph, as `grove classify list` has it; how many captures wait for a run; who is asked
/// about them, and where the files go then; and why the last run failed, if it did.
async fn list(State(shared): App, limit: GraphLimit, UrlPath(graph): UrlPath<String>) -> Answer {
    // Through `grove share`, which names the graphs, the page is read on another computer.
    let from_elsewhere = limit.is_set();
    let listed = on_graph(&shared, limit, graph, move |_, grove| {
        let reading = Reading::of(&grove)?;
        let mut items = review::items(&grove, &reading);
        for item in items.iter_mut().filter_map(Value::as_object_mut) {
            // The page asks for a record's file by the record.
            item.remove("file");
        }
        let is_on = on::is_on(&reading.tree);
        // One that can't be asked says so in the last run.
        let agent = agent::read(&grove).ok().filter(|_| is_on);
        Ok(json!({
            "items": items,
            "waiting": if is_on { reading.waiting().len() } else { 0 },
            "agent": agent.as_ref().map(agent::Agent::name),
            "destination": agent.as_ref().map_or_else(|| json!({"kind": "nothing"}), |agent| agent.destination(from_elsewhere)),
            "last_run": run::read_end(&grove),
        }))
    })
    .await?;
    Ok(Json(listed).into_response())
}

/// What the form offers: the places with what each declares, and the records a link may come from.
async fn choices(State(shared): App, limit: GraphLimit, UrlPath(graph): UrlPath<String>) -> Answer {
    let offered = on_graph(&shared, limit, graph, |_, grove| {
        let tree = grove.tree()?;
        let mut records = Vec::new();
        list_records(&tree, &mut records);
        Ok(json!({"places": crate::question::list_places(&tree), "records": records}))
    })
    .await?;
    Ok(Json(offered).into_response())
}

fn list_records(tree: &Tree, records: &mut Vec<String>) {
    if tree.record.path == INBOX {
        return;
    }
    if !tree.record.path.is_empty() {
        records.push(path_of(&tree.record));
    }
    tree.children.iter().for_each(|child| list_records(child, records));
}

/// A suggestion as the list gave it.
#[derive(Deserialize)]
struct Step {
    id: String,
    basis: String,
}

#[derive(Deserialize)]
struct Corrected {
    id: String,
    basis: String,
    form: Form,
}

/// What becomes of one of a suggestion's edits: another value, or without one it is taken out.
#[derive(Deserialize)]
struct Changed {
    id: String,
    basis: String,
    edit: usize,
    value: Option<Value>,
}

#[derive(Deserialize)]
struct Commented {
    id: String,
    text: String,
}

fn done() -> Answer {
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn accept(
    State(shared): App,
    limit: GraphLimit,
    UrlPath(graph): UrlPath<String>,
    Json(step): Json<Step>,
) -> Answer {
    on_graph(&shared, limit, graph, move |_, grove| {
        Ok(grove.accept(&step.id, &step.basis)?)
    })
    .await?;
    done()
}

async fn reject(
    State(shared): App,
    limit: GraphLimit,
    UrlPath(graph): UrlPath<String>,
    Json(step): Json<Step>,
) -> Answer {
    on_graph(&shared, limit, graph, move |_, grove| {
        let reading = Reading::of(&grove)?;
        let suggestion = review::find(&reading, &step.id, &step.basis)?;
        Ok(grove.settle("reject", suggestion, &Value::Null)?)
    })
    .await?;
    done()
}

/// Has the classifier look again. `grove serve` sees the change and runs it, and the list tells when it is done.
async fn comment(
    State(shared): App,
    limit: GraphLimit,
    UrlPath(graph): UrlPath<String>,
    Json(said): Json<Commented>,
) -> Answer {
    on_graph(&shared, limit, graph, move |_, grove| {
        Ok(grove.comment(&said.id, &said.text)?)
    })
    .await?;
    done()
}

/// Puts the form in the suggestion's place, and answers with the suggestion then.
async fn correct(
    State(shared): App,
    limit: GraphLimit,
    UrlPath(graph): UrlPath<String>,
    Json(corrected): Json<Corrected>,
) -> Answer {
    let Corrected { id, basis, form } = corrected;
    let item = on_graph(&shared, limit, graph, move |_, grove| {
        let mut reading = Reading::of(&grove)?;
        let kept = review::correct(&grove, &reading, &id, &basis, form)?;
        reading.suggestions.clear();
        Ok(review::item(&grove, &reading, &kept))
    })
    .await?;
    Ok(Json(item).into_response())
}

/// Changes one of the edits, or takes it out, and answers with the suggestion then.
async fn change(
    State(shared): App,
    limit: GraphLimit,
    UrlPath(graph): UrlPath<String>,
    Json(changed): Json<Changed>,
) -> Answer {
    let item = on_graph(&shared, limit, graph, move |_, grove| {
        let reading = Reading::of(&grove)?;
        let suggestion = review::find(&reading, &changed.id, &changed.basis)?;
        let kept = review::change(&grove, suggestion, changed.edit, changed.value)?;
        Ok(review::item(&grove, &reading, &kept))
    })
    .await?;
    Ok(Json(item).into_response())
}

/// Puts the file that the body is in the inbox. Its name and the person's note come in headers.
async fn add_file(State(shared): App, limit: GraphLimit, UrlPath(graph): UrlPath<String>, request: Request) -> Answer {
    let (parts, body) = request.into_parts();
    // Before the file is taken in, which may be long.
    let grove = on_graph(&shared, limit, graph, |_, grove| Ok(grove)).await?;
    let file = upload::receive(&parts.headers, body).await?;
    beside(move || Ok(file.capture(&grove)?)).await?;
    done()
}

#[derive(Deserialize)]
struct Note {
    text: String,
}

/// Puts a text in the inbox, as a note of its own.
async fn add_note(
    State(shared): App,
    limit: GraphLimit,
    UrlPath(graph): UrlPath<String>,
    Json(note): Json<Note>,
) -> Answer {
    if note.text.trim().is_empty() {
        return Err(Refused::new(
            StatusCode::BAD_REQUEST,
            "empty",
            "There is nothing to add.",
        ));
    }
    on_graph(&shared, limit, graph, move |_, grove| {
        Ok(grove.capture(&["--text".as_ref(), note.text.as_ref()], None)?)
    })
    .await?;
    done()
}

#[derive(Deserialize)]
struct Of {
    path: String,
    /// Another path to try when the first finds nothing.
    or: Option<String>,
    /// The number of an `html` block.
    block: Option<usize>,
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
