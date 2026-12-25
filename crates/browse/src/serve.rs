//! `grove browse serve`: the API and the web app on 127.0.0.1.
//!
//! Every request asks `grove` again, with no cache here: `grove serve` keeps the graphs read, and answers from what is
//! on disk. An open page is told when its graph changes, and asks again. Nothing is ever written.
//!
//! The log holds the start, and errors by kind only: never a record's text, name or path, nor a graph's folder, as
//! some graphs are private (their content must not reach a log).

use crate::grove::{self, Graph, Grove, GroveError};
use crate::{Failure, assets};
use axum::body::Body;
use axum::extract::{Path as UrlPath, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::stream;
use grove_local::fences::MAX_HTML_BYTES;
use grove_local::graph_limit::GraphLimit;
use grove_local::guard::Guard;
use grove_local::record_file::{self, FileError, TextKind};
use grove_local::{asked_by_frame, blocks, html_block};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::watch;

/// What the handlers share.
struct App {
    grove: Grove,
    /// Turns true as the server ends, for the answers that have no end of their own.
    is_ending: watch::Receiver<bool>,
}

pub async fn serve() -> Result<(), Failure> {
    let home = std::env::home_dir().unwrap_or_default();
    let port = crate::port(&home)?;
    let grove = std::env::var_os("GROVE_BIN")
        .map(|bin| Grove::new(bin.into()))
        .ok_or_else(|| Failure::Said("run this as `grove browse`: GROVE_BIN is not set".to_owned()))?;
    init_tracing();
    let listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|source| Failure::Said(format!("can't listen on 127.0.0.1:{port}: {source}")))?;
    tracing::info!("serving the graphs on http://127.0.0.1:{port}/");
    let (end, is_ending) = watch::channel(false);
    axum::serve(listener, router(Arc::new(App { grove, is_ending }), port))
        .with_graceful_shutdown(async move {
            shutdown_signal().await;
            end.send_replace(true);
        })
        .await
        .map_err(|source| Failure::Said(format!("the server failed: {source}")))
}

fn router(app: Arc<App>, port: u16) -> Router {
    let api = Router::new()
        .route("/api/graphs", get(graphs))
        .route("/api/graphs/{graph}/records", get(root_record))
        .route("/api/graphs/{graph}/records/", get(root_record))
        .route("/api/graphs/{graph}/records/{*path}", get(record))
        .route("/api/graphs/{graph}/children", get(root_children))
        .route("/api/graphs/{graph}/children/", get(root_children))
        .route("/api/graphs/{graph}/children/{*path}", get(children))
        .route("/api/graphs/{graph}/blob/{*path}", get(blob))
        .route("/api/graphs/{graph}/named-blob", get(named_blob))
        .route("/api/graphs/{graph}/resolve", get(resolve))
        .route("/api/graphs/{graph}/search", get(search))
        .route("/api/graphs/{graph}/changes", get(changes))
        .route("/api/graphs/{graph}/frames", get(root_frame))
        .route("/api/graphs/{graph}/frames/", get(root_frame))
        .route("/api/graphs/{graph}/frames/{*path}", get(frame))
        .route("/api", get(no_such_api))
        .route("/api/{*rest}", get(no_such_api))
        .with_state(app);
    // Mermaid's frame loads its scripts from the assets.
    let own_pages = Guard::new(port).with_open_assets();
    assets::app(api).layer(middleware::from_fn_with_state(own_pages, guard))
}

/// Answers the reader's own pages alone, with no token (`Guard`). No response but the app's built assets carries CORS
/// headers, so no other origin may read any other.
async fn guard(State(own_pages): State<Guard>, request: Request, next: Next) -> Response {
    if own_pages.admits(request.uri(), request.headers()) {
        next.run(request).await
    } else {
        ApiError::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only the reader's own pages may ask it.",
        )
        .into_response()
    }
}

/// An error of the API: `{code, message}`.
#[derive(Debug)]
struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
}

impl ApiError {
    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> ApiError {
        ApiError {
            status,
            code,
            message: message.into(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            [(header::CACHE_CONTROL, "no-store")],
            Json(json!({"code": self.code, "message": self.message})),
        )
            .into_response()
    }
}

impl From<GroveError> for ApiError {
    fn from(error: GroveError) -> ApiError {
        match error {
            GroveError::NotFound(message) => ApiError::new(StatusCode::NOT_FOUND, "not_found", message),
            GroveError::Refused { ref code, .. } => {
                let code = if code == "ambiguous" { "ambiguous" } else { "refused" };
                ApiError::new(StatusCode::CONFLICT, code, error.to_string())
            }
            error => {
                tracing::error!(error = %error.loggable(), "grove failed");
                ApiError::new(StatusCode::BAD_GATEWAY, "grove_failed", error.to_string())
            }
        }
    }
}

impl From<FileError> for ApiError {
    fn from(error: FileError) -> ApiError {
        match error {
            FileError::Escapes => ApiError::new(StatusCode::NOT_FOUND, "not_found", error.to_string()),
            FileError::Io(ref source) => {
                tracing::error!(error = %source.kind(), "a record's file can't be read");
                ApiError::new(StatusCode::BAD_GATEWAY, "unreadable", error.to_string())
            }
        }
    }
}

type Answer = Result<Response, ApiError>;

async fn no_such_api() -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "not_found",
        "There is no such address in the API.",
    )
}

/// Each graph's name, whether it can be used, and why not.
async fn graphs(State(app): State<Arc<App>>, limit: GraphLimit) -> Answer {
    let listed: Vec<Value> = app
        .grove
        .graphs()
        .await?
        .into_iter()
        .filter(|graph| limit.admits(&graph.name))
        .map(|graph| json!({"name": graph.name, "usable": graph.usable, "problem": graph.problem}))
        .collect();
    Ok(Json(listed).into_response())
}

/// The graph named so in the URL. `grove graphs` gives no two graphs one name.
async fn find_graph(app: &App, limit: &GraphLimit, name: &str) -> Result<Graph, ApiError> {
    let graph = app
        .grove
        .graphs()
        .await?
        .into_iter()
        .find(|graph| graph.name == name && limit.admits(name))
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::NOT_FOUND,
                "unknown_graph",
                format!("There is no graph {name}."),
            )
        })?;
    if !graph.usable {
        let problem = graph.problem.clone().unwrap_or_else(|| "it can't be read".to_owned());
        return Err(ApiError::new(StatusCode::CONFLICT, "unusable", problem));
    }
    Ok(graph)
}

/// The content's media type and extension, when the record has content.
fn content_of(record: &Value) -> Option<(&str, Option<&str>)> {
    let content = record.get("content")?;
    let media = content.get("mediaType")?.as_str()?;
    Some((media, content.get("extension").and_then(Value::as_str)))
}

/// The file that holds the record's content, found from the record as `grove` printed it.
fn file_of(graph: &Graph, record: &Value) -> Result<std::path::PathBuf, ApiError> {
    let path = record.get("path").and_then(Value::as_str).unwrap_or_default();
    let name = record.get("name").and_then(Value::as_str).unwrap_or_default();
    let extension = content_of(record).and_then(|(_, extension)| extension);
    Ok(record_file::own_file(&graph.root, path, name, extension)?)
}

async fn root_record(
    state: State<Arc<App>>,
    limit: GraphLimit,
    UrlPath(graph): UrlPath<String>,
    or: Query<Or>,
) -> Answer {
    record(state, limit, UrlPath((graph, String::new())), or).await
}

/// Another path to try when the one in the URL finds nothing: a link in text names its record from where the text is,
/// and if nothing is there, from the root (model-spec.md, links in text, rule 1). The app sends the first as the path
/// and the second as `or`, so the link costs a second `grove get` only when the first finds nothing.
#[derive(Deserialize)]
struct Or {
    or: Option<String>,
}

/// The record at `path`, or when there is none, at `or`.
async fn get_either(app: &App, graph: &Graph, path: &str, or: Option<&str>) -> Result<Value, ApiError> {
    match (app.grove.get(&graph.root, path).await, or) {
        (Err(GroveError::NotFound(_)), Some(or)) => Ok(app.grove.get(&graph.root, or).await?),
        (found, _) => Ok(found?),
    }
}

/// The record's text and its kind, when it is text. A Markdown file's block of fields is the record's fields, not its
/// text, so it is left out.
async fn text_of(graph: &Graph, record: &Value) -> Result<Option<(TextKind, String)>, ApiError> {
    let Some(kind) = content_of(record).and_then(|(media, _)| TextKind::of(media)) else {
        return Ok(None);
    };
    let file = file_of(graph, record)?;
    let bytes = tokio::fs::read(&file).await.map_err(FileError::Io)?;
    Ok(Some((kind, kind.text(&bytes))))
}

/// The record as `grove get` prints it, with its text when it is text: `textKind` is `markdown`, or `plain` for any
/// other `text/*`, which the app shows as code; `blocks`, a Markdown text's parts (`blocks::parts`); and `folder`, whether
/// the record is a folder. With `or`, the record there when `path` finds none (`Or`).
async fn record(
    State(app): State<Arc<App>>,
    limit: GraphLimit,
    UrlPath((graph, path)): UrlPath<(String, String)>,
    Query(Or { or }): Query<Or>,
) -> Answer {
    let graph = find_graph(&app, &limit, &graph).await?;
    let record = get_either(&app, &graph, &path, or.as_deref()).await?;
    let Some((kind, text)) = text_of(&graph, &record).await? else {
        return Ok(Json(json!({"record": record})).into_response());
    };
    // A folder's own file is in it, so its text's relative links are read from the record itself (model-spec.md,
    // links in text, rule 1).
    let own_path = record.get("path").and_then(Value::as_str).unwrap_or_default();
    let folder = graph.root.join(own_path).is_dir();
    let answer = match kind {
        TextKind::Markdown => json!({
            "record": record, "text": text, "textKind": "markdown", "blocks": blocks::parts(&text), "folder": folder,
        }),
        TextKind::Plain => json!({"record": record, "text": text, "textKind": "plain", "folder": folder}),
    };
    Ok(Json(answer).into_response())
}

async fn root_children(state: State<Arc<App>>, limit: GraphLimit, UrlPath(graph): UrlPath<String>) -> Answer {
    children(state, limit, UrlPath((graph, String::new()))).await
}

/// The record's children, for the tree: each one's path and title, whether it has children of its own, and its
/// content's media type when it has content.
async fn children(
    State(app): State<Arc<App>>,
    limit: GraphLimit,
    UrlPath((graph, path)): UrlPath<(String, String)>,
) -> Answer {
    let graph = find_graph(&app, &limit, &graph).await?;
    let tree = app.grove.children(&graph.root, &path).await?;
    let listed: Vec<Value> = tree
        .get("children")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|child| child.get("record"))
        .map(|record| {
            json!({
                "path": record.get("path"),
                "title": record.get("title"),
                "hasChildren": record.get("children").and_then(Value::as_array).is_some_and(|c| !c.is_empty()),
                "mediaType": content_of(record).map(|(media, _)| media),
            })
        })
        .collect();
    Ok(Json(listed).into_response())
}

/// The record's content as bytes. The file is found from the record `grove` resolved, never from the URL as written,
/// and must be in the graph. The answer is never run as a page: `nosniff`, a policy that allows nothing in a sandbox,
/// and every type but a few images saved, not shown.
/// With `or`, the record there when `path` finds none (`Or`).
async fn blob(
    State(app): State<Arc<App>>,
    limit: GraphLimit,
    UrlPath((graph, path)): UrlPath<(String, String)>,
    Query(Or { or }): Query<Or>,
) -> Answer {
    let graph = find_graph(&app, &limit, &graph).await?;
    let record = get_either(&app, &graph, &path, or.as_deref()).await?;
    send_blob(&graph, &record).await
}

/// The bytes of the one record named `name`, as an embed by name (`![[photo.png]]`) finds it (`find_named`).
async fn named_blob(
    State(app): State<Arc<App>>,
    limit: GraphLimit,
    UrlPath(graph): UrlPath<String>,
    Query(Named { name }): Query<Named>,
) -> Answer {
    let graph = find_graph(&app, &limit, &graph).await?;
    let path = find_named(&app, &graph, &name).await?;
    let record = app.grove.get(&graph.root, &path).await?;
    send_blob(&graph, &record).await
}

async fn send_blob(graph: &Graph, record: &Value) -> Answer {
    let Some((media, extension)) = content_of(record) else {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "no_content",
            "The record holds no file.",
        ));
    };
    let file = file_of(graph, record)?;
    let bytes = tokio::fs::read(&file).await.map_err(FileError::Io)?;
    let name = record.get("name").and_then(Value::as_str).unwrap_or("file");
    Ok(record_file::response(media, name, extension, bytes))
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

/// The path of the one record named `name`, compared by key, as a wikilink finds it: 404 when none is, 409 when
/// several are.
async fn resolve(
    State(app): State<Arc<App>>,
    limit: GraphLimit,
    UrlPath(graph): UrlPath<String>,
    Query(Named { name }): Query<Named>,
) -> Answer {
    let graph = find_graph(&app, &limit, &graph).await?;
    let path = find_named(&app, &graph, &name).await?;
    Ok(Json(json!({"path": path})).into_response())
}

/// The path of the one record named `name`, as core's name index finds it (crates/core/src/links.rs, `name_index`): by
/// its name, or when none has it, by its name and its file's extension, so `report.pdf` finds the blob `report`.
async fn find_named(app: &App, graph: &Graph, name: &str) -> Result<String, ApiError> {
    let mut found = app.grove.query(&graph.root, &grove::named(name)).await?;
    if found.as_array().is_some_and(Vec::is_empty)
        && let Some((stem, extension)) = name.rsplit_once('.')
        && !stem.is_empty()
        && !extension.is_empty()
    {
        found = app
            .grove
            .query(&graph.root, &grove::named_with_extension(stem, extension))
            .await?;
    }
    match found.as_array().map(Vec::as_slice) {
        Some([one]) => Ok(one.get("path").and_then(Value::as_str).unwrap_or_default().to_owned()),
        Some([]) => Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("Nothing is named {name}."),
        )),
        _ => Err(ApiError::new(
            StatusCode::CONFLICT,
            "ambiguous",
            format!("More than one record is named {name}."),
        )),
    }
}

#[derive(Deserialize)]
struct Searched {
    #[serde(default)]
    q: String,
}

/// The most records a search answers with. The palette shows the best of them; more words narrow the rest.
const MAX_FOUND: usize = 50;

/// The records where every word of `q` appears, best first, as `grove search` finds them: each one's path, title and
/// type, at most `MAX_FOUND`, and `truncated` when more were found. Blank words find nothing. The words are never
/// logged.
async fn search(
    State(app): State<Arc<App>>,
    limit: GraphLimit,
    UrlPath(graph): UrlPath<String>,
    Query(Searched { q }): Query<Searched>,
) -> Answer {
    let graph = find_graph(&app, &limit, &graph).await?;
    let words = q.trim();
    if words.is_empty() {
        return Ok(Json(json!({"records": [], "truncated": false})).into_response());
    }
    let found = app.grove.search(&graph.root, words).await?;
    let found = found.as_array().map(Vec::as_slice).unwrap_or_default();
    let records: Vec<Value> = found
        .iter()
        .take(MAX_FOUND)
        .map(|record| {
            json!({
                "path": record.get("path"),
                "title": record.get("title"),
                "type": record.get("resolved").and_then(|resolved| resolved.get("name")),
            })
        })
        .collect();
    Ok(Json(json!({"records": records, "truncated": found.len() > MAX_FOUND})).into_response())
}

/// Server-sent events, one after each change to the graph, until the page goes. What changed isn't said: the page asks
/// again for what it shows.
async fn changes(State(app): State<Arc<App>>, limit: GraphLimit, UrlPath(graph): UrlPath<String>) -> Answer {
    let graph = find_graph(&app, &limit, &graph).await?;
    let mut child = app.grove.watch(&graph.root)?;
    let lines = child.stdout.take().map(|out| BufReader::new(out).lines());
    // The child goes with the stream, and the stream with the connection.
    let events = stream::unfold(
        (child, lines, app.is_ending.clone()),
        |(child, mut lines, mut is_ending)| async move {
            let line = tokio::select! {
                line = lines.as_mut()?.next_line() => line.ok()??,
                _ = is_ending.wait_for(|is_ending| *is_ending) => return None,
            };
            // The first line, that it watches, is a comment, which starts the answer and is no event.
            let event = if line.contains("changed") {
                "data: changed\n\n"
            } else {
                ": watching\n\n"
            };
            Some((Ok::<_, std::convert::Infallible>(event), (child, lines, is_ending)))
        },
    );
    let headers = [
        (header::CONTENT_TYPE, "text/event-stream"),
        (header::CACHE_CONTROL, "no-store"),
    ];
    Ok((headers, Body::from_stream(events)).into_response())
}

#[derive(Deserialize)]
struct Framed {
    block: Option<String>,
}

async fn root_frame(
    state: State<Arc<App>>,
    limit: GraphLimit,
    UrlPath(graph): UrlPath<String>,
    query: Query<Framed>,
    request: HeaderMap,
) -> Answer {
    frame(state, limit, UrlPath((graph, String::new())), query, request).await
}

/// The `block`th top-level `html` block of the record's Markdown text, from 0, as a page (`html_block::response`): in a
/// sandbox with no origin, running only the height script, framed only by the app, and sent only to a frame. Anything
/// else gets a 404, and so do a record that isn't Markdown and a number with no block. A block of more than 256 KB is
/// refused, as Upheap refuses to publish one.
async fn frame(
    State(app): State<Arc<App>>,
    limit: GraphLimit,
    UrlPath((graph, path)): UrlPath<(String, String)>,
    Query(Framed { block }): Query<Framed>,
    request: HeaderMap,
) -> Answer {
    let no_block = || ApiError::new(StatusCode::NOT_FOUND, "not_found", "There is no such HTML block.");
    if !asked_by_frame(&request) {
        return Err(no_block());
    }
    let n: usize = block.and_then(|block| block.parse().ok()).ok_or_else(no_block)?;
    let graph = find_graph(&app, &limit, &graph).await?;
    let record = app.grove.get(&graph.root, &path).await?;
    let Some((TextKind::Markdown, text)) = text_of(&graph, &record).await? else {
        return Err(no_block());
    };
    let html = blocks::nth_html(&text, n).ok_or_else(no_block)?;
    if html.len() > MAX_HTML_BYTES {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "too_large",
            "The HTML block holds more than 256 KB, and is shown as code.",
        ));
    }
    Ok(html_block::response(html))
}

/// The log is one line at the start and the errors, by kind. It is set by `RUST_LOG` when that is set.
fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn,grove_browse=info"));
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
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
}
