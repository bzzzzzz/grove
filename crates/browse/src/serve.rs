//! `grove browse serve`: the API and the web app on 127.0.0.1.
//!
//! Every request asks `grove` again, with no cache here: `grove serve` keeps the graphs read, and answers from what is
//! on disk. An open page is told when its graph changes, and asks again.
//!
//! Anyone who reaches the port may read, and only a session may write: a program of another person on this computer
//! reaches it too. One thing is written, a record's text, by `grove apply`.
//!
//! The log holds the start, and errors by kind only: never a record's text, name or path, nor a graph's folder, as
//! some graphs are private (their content must not reach a log).

use crate::grove::{self, Graph, Grove, GroveError};
use crate::{Failure, assets};
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path as UrlPath, Query, Request, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures_util::{StreamExt, stream};
use grove_local::graph_limit::GraphLimit;
use grove_local::guard::Guard;
use grove_local::own_link::{self, ASK_PATH, Ask, SPEND_PATH};
use grove_local::record_file::{self, FileError, TextKind};
use grove_local::session::{self, Sessions};
use grove_local::sign_in::{Codes, land, refused};
use grove_local::{asked_by_frame, blocks, html_block};
use grove_pages::app_path::AppPath;
use grove_pages::fences::MAX_HTML_BYTES;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::watch;

/// How long a session is good, if the server isn't started again.
const SESSION: Duration = Duration::from_secs(7 * 24 * 3600);

/// The longest text that is edited, and the longest file shown as text by its name alone.
const LONGEST_TEXT: usize = 1024 * 1024;

/// The most a request to write holds: such a text as JSON, in which a character may take six bytes.
const LONGEST_REQUEST: usize = 8 * LONGEST_TEXT;

/// What the handlers share.
struct App {
    grove: Grove,
    /// What `url` shows who it is by; `None` when it can't be kept, and then nobody signs in.
    secret: Option<String>,
    /// Each for the page to land on.
    codes: Codes<AppPath>,
    sessions: Sessions,
    /// Turns true as the server ends, for the answers that have no end of their own.
    is_ending: watch::Receiver<bool>,
}

pub async fn serve() -> Result<(), Failure> {
    let home = std::env::home_dir().unwrap_or_default();
    let port = crate::port(&home)?;
    let grove = std::env::var_os("GROVE_BIN")
        .map(PathBuf::from)
        .ok_or_else(|| Failure::Said("run this as `grove browse`: GROVE_BIN is not set".to_owned()))?;
    init_tracing();
    let listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|source| Failure::Said(format!("can't listen on 127.0.0.1:{port}: {source}")))?;
    tracing::info!("serving the graphs on http://127.0.0.1:{port}/");
    let (end, is_ending) = watch::channel(false);
    // With the port taken, so that of two readers only one makes a secret.
    let secret = own_link::read_or_make_secret(&grove)
        .inspect_err(|error| tracing::warn!(%error, "nobody can sign in to edit"))
        .ok();
    let app = App {
        grove: Grove::new(grove),
        secret,
        codes: Codes::default(),
        sessions: Sessions::new("browse", port, SESSION),
        is_ending,
    };
    axum::serve(listener, router(Arc::new(app), port))
        .with_graceful_shutdown(async move {
            shutdown_signal().await;
            end.send_replace(true);
        })
        .await
        .map_err(|source| Failure::Said(format!("the server failed: {source}")))
}

fn router(app: Arc<App>, port: u16) -> Router {
    let api = Router::new()
        .route(ASK_PATH, post(make_code))
        .route(SPEND_PATH, get(spend_code))
        .route("/api/session", get(session))
        .route("/api/graphs", get(graphs))
        .route(
            "/api/graphs/{graph}/text/{*path}",
            put(write_text).layer(DefaultBodyLimit::max(LONGEST_REQUEST)),
        )
        .route("/api/graphs/{graph}/records", get(root_record))
        .route("/api/graphs/{graph}/records/", get(root_record))
        .route("/api/graphs/{graph}/records/{*path}", get(record))
        .route("/api/graphs/{graph}/children", get(root_children))
        .route("/api/graphs/{graph}/children/", get(root_children))
        .route("/api/graphs/{graph}/children/{*path}", get(children))
        .route("/api/graphs/{graph}/counts", get(root_counts))
        .route("/api/graphs/{graph}/counts/", get(root_counts))
        .route("/api/graphs/{graph}/counts/{*path}", get(counts))
        .route("/api/graphs/{graph}/blob/{*path}", get(blob))
        .route("/api/graphs/{graph}/pdf/{*path}", get(pdf))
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
    if own_pages.admits(request.method(), request.uri(), request.headers()) {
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
                let code = match code.as_str() {
                    "ambiguous" => "ambiguous",
                    "conflict" => "conflict",
                    _ => "refused",
                };
                ApiError::new(StatusCode::CONFLICT, code, error.to_string())
            }
            error => {
                tracing::error!(error = %error.loggable(), "grove failed");
                ApiError::new(StatusCode::BAD_GATEWAY, "grove_failed", error.to_string())
            }
        }
    }
}

impl From<session::Refusal> for ApiError {
    fn from(refusal: session::Refusal) -> ApiError {
        let (status, code) = match refusal {
            session::Refusal::SignedOut => (StatusCode::UNAUTHORIZED, "signed_out"),
            session::Refusal::NoCsrfHeader => (StatusCode::FORBIDDEN, "forbidden"),
        };
        ApiError::new(status, code, refusal.to_string())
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

/// Makes a code for `grove browse url`, which has the secret.
async fn make_code(State(app): State<Arc<App>>, headers: HeaderMap, Json(ask): Json<Ask>) -> Response {
    match &app.secret {
        Some(secret) => own_link::answer(&app.codes, secret, &headers, &ask),
        None => StatusCode::UNAUTHORIZED.into_response(),
    }
}

#[derive(Deserialize)]
struct Spent {
    #[serde(default)]
    code: String,
}

/// Spends a code: starts a session and goes to the page the code was made for.
async fn spend_code(State(app): State<Arc<App>>, Query(spent): Query<Spent>) -> Response {
    let now = Instant::now();
    match app.codes.spend(&spent.code, now) {
        Some(path) => land(app.sessions.start(now), &path),
        None => refused("Grove", "grove browse open"),
    }
}

/// Whether the page may save.
async fn session(State(app): State<Arc<App>>, headers: HeaderMap) -> Response {
    let signed_in = app.sessions.check(&Method::GET, &headers, Instant::now()).is_ok();
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({"signedIn": signed_in})),
    )
        .into_response()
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

/// A record's text as it is shown.
struct Text {
    kind: TextKind,
    text: String,
    /// Whether it can be edited: what is saved is then the file as it was, but for what was changed.
    editable: bool,
}

/// The record's text, when it is text. A Markdown file's block of fields is the record's fields, not its text, so it is
/// left out.
async fn text_of(graph: &Graph, record: &Value) -> Result<Option<Text>, ApiError> {
    let Some((media, extension)) = content_of(record) else {
        return Ok(None);
    };
    let Some(kind) = TextKind::of_file(media, extension) else {
        return Ok(None);
    };
    let file = file_of(graph, record)?;
    // One that is text by its name alone is shown only when it is one, and isn't long.
    let is_sure = TextKind::of(media).is_some();
    if !is_sure && tokio::fs::metadata(&file).await.map_err(FileError::Io)?.len() > LONGEST_TEXT as u64 {
        return Ok(None);
    }
    let bytes = tokio::fs::read(&file).await.map_err(FileError::Io)?;
    let is_text = record_file::is_text(&bytes);
    if !is_sure && !is_text {
        return Ok(None);
    }
    let text = kind.text(&bytes);
    let editable = is_text && text.len() <= LONGEST_TEXT && has_one_line_end(&text);
    Ok(Some(Text { kind, text, editable }))
}

/// Whether every line ends alike, in LF or in CRLF. A browser's text field knows only one line end, so a text with both
/// would come back changed where nobody changed it.
fn has_one_line_end(text: &str) -> bool {
    let of = |pattern: &str| text.matches(pattern).count();
    let (cr, lf, both) = (of("\r"), of("\n"), of("\r\n"));
    cr == both && (cr == 0 || cr == lf)
}

#[derive(Deserialize)]
struct Written {
    text: String,
    /// The record's revision when its text was read.
    revision: String,
}

/// Replaces the record's text, for a session, and answers with its new revision; 409 `conflict` when the record has
/// changed since `revision`. Its fields stay as they are.
async fn write_text(
    State(app): State<Arc<App>>,
    limit: GraphLimit,
    UrlPath((graph, path)): UrlPath<(String, String)>,
    method: Method,
    headers: HeaderMap,
    Json(written): Json<Written>,
) -> Answer {
    app.sessions.check(&method, &headers, Instant::now())?;
    let graph = find_graph(&app, &limit, &graph).await?;
    let record = app.grove.get(&graph.root, &path).await?;
    let is_editable = text_of(&graph, &record).await?.is_some_and(|text| text.editable);
    let Some((media, extension)) = content_of(&record).filter(|_| is_editable) else {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "refused",
            "This record's text can't be edited here.",
        ));
    };
    if written.text.len() > LONGEST_TEXT {
        return Err(ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_long",
            "A text of more than 1 MB can't be saved here.",
        ));
    }
    let own_path = record.get("path").and_then(Value::as_str).unwrap_or_default();
    let blob = json!({"mediaType": media, "extension": extension, "bytes": STANDARD.encode(&written.text)});
    let edits = json!([{"content": {"path": own_path}, "blob": blob}]);
    let applied = app
        .grove
        .apply(&graph.root, own_path, &written.revision, &edits)
        .await?;
    // Without a change there is none, and the revision stays.
    let revision = applied
        .get("changed")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|changed| changed.get("path").and_then(Value::as_str) == Some(own_path))
        .and_then(|changed| changed.get("revision"))
        .cloned()
        .unwrap_or(json!(written.revision));
    Ok(Json(json!({"revision": revision})).into_response())
}

/// The record as `grove get` prints it, with its text when it is text: `textKind` is `markdown`, or `plain` for any
/// other text, which the app shows as code; `editable`, whether `write_text` takes it; `blocks`, a Markdown text's parts (`blocks::parts`); and `folder`, whether
/// the record is a folder. With `or`, the record there when `path` finds none (`Or`).
async fn record(
    State(app): State<Arc<App>>,
    limit: GraphLimit,
    UrlPath((graph, path)): UrlPath<(String, String)>,
    Query(Or { or }): Query<Or>,
) -> Answer {
    let graph = find_graph(&app, &limit, &graph).await?;
    let record = get_either(&app, &graph, &path, or.as_deref()).await?;
    let Some(Text { kind, text, editable }) = text_of(&graph, &record).await? else {
        return Ok(Json(json!({"record": record})).into_response());
    };
    // A folder's own file is in it, so its text's relative links are read from the record itself (model-spec.md,
    // links in text, rule 1).
    let own_path = record.get("path").and_then(Value::as_str).unwrap_or_default();
    let folder = graph.root.join(own_path).is_dir();
    let answer = match kind {
        TextKind::Markdown => json!({
            "record": record, "text": text, "textKind": "markdown", "blocks": blocks::parts(&text), "folder": folder,
            "editable": editable,
        }),
        TextKind::Plain => json!({
            "record": record, "text": text, "textKind": "plain", "folder": folder, "editable": editable,
        }),
    };
    Ok(Json(answer).into_response())
}

async fn root_children(state: State<Arc<App>>, limit: GraphLimit, UrlPath(graph): UrlPath<String>) -> Answer {
    children(state, limit, UrlPath((graph, String::new()))).await
}

/// The record's children, for the tree: each one's path and title, whether it has children of its own, and its
/// content's media type and extension when it has content.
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
                "extension": content_of(record).and_then(|(_, extension)| extension),
            })
        })
        .collect();
    Ok(Json(listed).into_response())
}

async fn root_counts(state: State<Arc<App>>, limit: GraphLimit, UrlPath(graph): UrlPath<String>) -> Answer {
    counts(state, limit, UrlPath((graph, String::new()))).await
}

/// For each of the record's children: how many children it has, and how many records are below it at any depth. Apart
/// from `children`, as it reads the whole of what is below, and nothing on the page waits for it.
async fn counts(
    State(app): State<Arc<App>>,
    limit: GraphLimit,
    UrlPath((graph, path)): UrlPath<(String, String)>,
) -> Answer {
    let graph = find_graph(&app, &limit, &graph).await?;
    let tree = app.grove.tree(&graph.root, &path).await?;
    let listed: Vec<Value> = nodes_under(&tree)
        .iter()
        .map(|child| {
            json!({
                "path": child.pointer("/record/path"),
                "children": nodes_under(child).len(),
                "below": count_below(child),
            })
        })
        .collect();
    Ok(Json(listed).into_response())
}

/// The nodes directly under one of `grove tree`'s.
fn nodes_under(node: &Value) -> &[Value] {
    node.get("children")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn count_below(node: &Value) -> usize {
    nodes_under(node).iter().map(|child| 1 + count_below(child)).sum()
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

/// The record's PDF, for the browser's viewer (`record_file::pdf`); 404 for a record that holds none.
async fn pdf(
    State(app): State<Arc<App>>,
    limit: GraphLimit,
    UrlPath((graph, path)): UrlPath<(String, String)>,
) -> Answer {
    let graph = find_graph(&app, &limit, &graph).await?;
    let record = app.grove.get(&graph.root, &path).await?;
    let Some((record_file::PDF, extension)) = content_of(&record) else {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "no_pdf",
            "The record holds no PDF.",
        ));
    };
    let bytes = tokio::fs::read(file_of(&graph, &record)?)
        .await
        .map_err(FileError::Io)?;
    let name = record.get("name").and_then(Value::as_str).unwrap_or("file");
    Ok(record_file::pdf(name, extension, bytes))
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

/// The records that match `q`, best first, as `grove search` finds them: each one's path, title and type, whether it is
/// only near in meaning, at most `MAX_FOUND`, and `truncated` when more were found. Blank words find nothing. The words are never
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
                "byMeaning": record.get("foundBy").is_some(),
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
    let mut lines = child.stdout.take().map(|out| BufReader::new(out).lines());
    // The first line says that it watches. Answered only then, so that a page that has the answer misses no change.
    if let Some(lines) = lines.as_mut() {
        let _ = lines.next_line().await;
    }
    // The child goes with the stream, and the stream with the connection.
    // A comment, which starts the answer and is no event.
    let start = stream::once(std::future::ready(Ok::<_, std::convert::Infallible>(": watching\n\n")));
    let events = stream::unfold(
        (child, lines, app.is_ending.clone()),
        |(child, mut lines, mut is_ending)| async move {
            tokio::select! {
                // Each line after the first says that the graph changed.
                line = lines.as_mut()?.next_line() => line.ok()??,
                _ = is_ending.wait_for(|is_ending| *is_ending) => return None,
            };
            Some((Ok("data: changed\n\n"), (child, lines, is_ending)))
        },
    );
    let headers = [
        (header::CONTENT_TYPE, "text/event-stream"),
        (header::CACHE_CONTROL, "no-store"),
    ];
    Ok((headers, Body::from_stream(start.chain(events))).into_response())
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
    let Some(Text {
        kind: TextKind::Markdown,
        text,
        ..
    }) = text_of(&graph, &record).await?
    else {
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
