//! `grove browse serve`: the API and the web app on 127.0.0.1.
//!
//! Every request asks `grove` again, with no cache here: `grove serve` keeps the graphs read, and answers from what is
//! on disk. An open page is told when its graph changes, and asks again.
//!
//! Anyone who reaches the port may read, and only a session may write: a program of another person on this computer
//! reaches it too. What is written, a record's text, its fields and that a person confirmed a part, is by `grove apply`.
//!
//! The log holds the start, and errors by kind only: never a record's text, name or path, nor a graph's folder, as
//! some graphs are private (their content must not reach a log).

use crate::grove::{self, Graph, Grove, GroveError};
use crate::{Failure, assets};
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, FromRequestParts, Path as UrlPath, Query, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures_util::{StreamExt, stream};
use grove_local::answer::Refused;
use grove_local::graph_limit::GraphLimit;
use grove_local::guard::Guard;
use grove_local::own_link::{self, ASK_PATH, Ask, SPEND_PATH, Spent};
use grove_local::record_file::{self, FileError, TextKind};
use grove_local::server::{listen, start_log, stopped};
use grove_local::session::Sessions;
use grove_local::sign_in::Codes;
use grove_local::{asked_by_frame, blocks, html_block};
use grove_pages::app_path::AppPath;
use grove_pages::fences::MAX_HTML_BYTES;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::watch;

/// How long a session is good, if the server isn't started again.
const SESSION: Duration = Duration::from_secs(7 * 24 * 3600);

/// The longest text that is edited, and the longest file shown as text by its name alone.
const LONGEST_TEXT: usize = 1024 * 1024;

/// The most a request to write holds: such a text as JSON, in which a character may take six bytes.
const LONGEST_REQUEST: usize = 8 * LONGEST_TEXT;

/// Why a text or a field was written, for a graph that commits its changes.
const EDITED: &str = "Edited in the reader";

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
    let home = grove_person::home();
    let port = crate::port(&home)?;
    let grove = grove_person::command::grove("`grove browse`")?;
    start_log("grove_browse");
    let listener = listen(port).await.map_err(Failure::Said)?;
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
            stopped().await;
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
        .route("/api/graphs/{graph}/fields/", put(write_field))
        .route("/api/graphs/{graph}/fields/{*path}", put(write_field))
        .route("/api/graphs/{graph}/confirmed/", put(confirm))
        .route("/api/graphs/{graph}/confirmed/{*path}", put(confirm))
        .route("/api/graphs/{graph}/unconfirmed", get(unconfirmed))
        .route("/api/graphs/{graph}/records", get(record))
        .route("/api/graphs/{graph}/records/", get(record))
        .route("/api/graphs/{graph}/records/{*path}", get(record))
        .route("/api/graphs/{graph}/children", get(children))
        .route("/api/graphs/{graph}/children/", get(children))
        .route("/api/graphs/{graph}/children/{*path}", get(children))
        .route("/api/graphs/{graph}/counts", get(counts))
        .route("/api/graphs/{graph}/counts/", get(counts))
        .route("/api/graphs/{graph}/counts/{*path}", get(counts))
        .route("/api/graphs/{graph}/blob/{*path}", get(blob))
        .route("/api/graphs/{graph}/pdf/{*path}", get(pdf))
        .route("/api/graphs/{graph}/named-blob", get(named_blob))
        .route("/api/graphs/{graph}/resolve", get(resolve))
        .route("/api/graphs/{graph}/search", get(search))
        .route("/api/graphs/{graph}/changes", get(changes))
        .route("/api/graphs/{graph}/frames", get(frame))
        .route("/api/graphs/{graph}/frames/", get(frame))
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
        Refused::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only the reader's own pages may ask it.",
        )
        .into_response()
    }
}

impl From<GroveError> for Refused {
    fn from(error: GroveError) -> Refused {
        match error {
            GroveError::NotFound(message) => Refused::missing(message),
            GroveError::Refused { ref code, .. } => {
                let code = match code.as_str() {
                    "ambiguous" => "ambiguous",
                    "conflict" => "conflict",
                    _ => "refused",
                };
                Refused::new(StatusCode::CONFLICT, code, error.to_string())
            }
            error => {
                tracing::error!(error = %error.loggable(), "grove failed");
                Refused::new(StatusCode::BAD_GATEWAY, "grove_failed", error.to_string())
            }
        }
    }
}

fn unreadable(error: impl Into<FileError>) -> Refused {
    let error = error.into();
    match &error {
        FileError::Escapes => Refused::missing(error.to_string()),
        FileError::Io(source) => {
            tracing::error!(error = %source.kind(), "a record's file can't be read");
            Refused::new(StatusCode::BAD_GATEWAY, "unreadable", error.to_string())
        }
    }
}

type Answer = Result<Response, Refused>;

async fn no_such_api() -> Refused {
    Refused::missing("There is no such address in the API.")
}

/// Makes a code for `grove browse url`, which has the secret.
async fn make_code(State(app): State<Arc<App>>, headers: HeaderMap, Json(ask): Json<Ask>) -> Response {
    match &app.secret {
        Some(secret) => own_link::answer(&app.codes, secret, &headers, &ask),
        None => StatusCode::UNAUTHORIZED.into_response(),
    }
}

async fn spend_code(State(app): State<Arc<App>>, Query(spent): Query<Spent>) -> Response {
    own_link::spend(&app.codes, &app.sessions, &spent, "Grove", "grove browse open")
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
async fn find_graph(app: &App, limit: &GraphLimit, name: &str) -> Result<Graph, Refused> {
    let graph = app
        .grove
        .graphs()
        .await?
        .into_iter()
        .find(|graph| graph.name == name && limit.admits(name))
        .ok_or_else(|| {
            Refused::new(
                StatusCode::NOT_FOUND,
                "unknown_graph",
                format!("There is no graph {name}."),
            )
        })?;
    if !graph.usable {
        let problem = graph.problem.clone().unwrap_or_else(|| "it can't be read".to_owned());
        return Err(Refused::new(StatusCode::CONFLICT, "unusable", problem));
    }
    Ok(graph)
}

/// What the address names: a graph that may be shown, and the path in it, empty for the root.
struct Place {
    app: Arc<App>,
    graph: Graph,
    path: String,
}

#[derive(Deserialize)]
struct InUrl {
    graph: String,
    #[serde(default)]
    path: String,
}

impl FromRequestParts<Arc<App>> for Place {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Place, Response> {
        let Ok(limit) = GraphLimit::from_request_parts(parts, app).await;
        let UrlPath(InUrl { graph, path }) = UrlPath::from_request_parts(parts, app)
            .await
            .map_err(IntoResponse::into_response)?;
        let graph = find_graph(app, &limit, &graph)
            .await
            .map_err(IntoResponse::into_response)?;
        let app = Arc::clone(app);
        Ok(Place { app, graph, path })
    }
}

/// The content's media type and extension, when the record has content.
fn content_of(record: &Value) -> Option<(&str, Option<&str>)> {
    let content = record.get("content")?;
    let media = content.get("mediaType")?.as_str()?;
    Some((media, content.get("extension").and_then(Value::as_str)))
}

/// The file that holds the record's content, found from the record as `grove` printed it.
fn file_of(graph: &Graph, record: &Value) -> Result<std::path::PathBuf, Refused> {
    let path = record.get("path").and_then(Value::as_str).unwrap_or_default();
    let name = record.get("name").and_then(Value::as_str).unwrap_or_default();
    let extension = content_of(record).and_then(|(_, extension)| extension);
    record_file::own_file(&graph.root, path, name, extension).map_err(unreadable)
}

/// Another path to try when the one in the URL finds nothing: a link in text names its record from where the text is,
/// and if nothing is there, from the root (model-spec.md, links in text, rule 1). The app sends the first as the path
/// and the second as `or`, so the link costs a second `grove get` only when the first finds nothing.
#[derive(Deserialize)]
struct Or {
    or: Option<String>,
}

/// The record at `path`, or when there is none, at `or`.
async fn get_either(app: &App, graph: &Graph, path: &str, or: Option<&str>) -> Result<Value, Refused> {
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
async fn text_of(graph: &Graph, record: &Value) -> Result<Option<Text>, Refused> {
    let Some((media, extension)) = content_of(record) else {
        return Ok(None);
    };
    let Some(kind) = TextKind::of_file(media, extension) else {
        return Ok(None);
    };
    let file = file_of(graph, record)?;
    // One that is text by its name alone is shown only when it is one, and isn't long.
    let is_sure = TextKind::of(media).is_some();
    if !is_sure && tokio::fs::metadata(&file).await.map_err(unreadable)?.len() > LONGEST_TEXT as u64 {
        return Ok(None);
    }
    let bytes = tokio::fs::read(&file).await.map_err(unreadable)?;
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
        return Err(Refused::new(
            StatusCode::CONFLICT,
            "refused",
            "This record's text can't be edited here.",
        ));
    };
    if written.text.len() > LONGEST_TEXT {
        return Err(Refused::new(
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
        .apply(&graph.root, own_path, &written.revision, &edits, EDITED)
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

/// What the page saves of a field.
#[derive(Deserialize)]
struct WrittenField {
    field: String,
    /// Absent or `null` takes the field out.
    #[serde(default)]
    value: Value,
    /// The record's revision when the field was read.
    revision: String,
}

/// Sets one of the record's fields, or takes it out, for a session, and answers with what `apply` printed; 409
/// `conflict` when the record has changed since `revision`.
async fn write_field(
    State(app): State<Arc<App>>,
    limit: GraphLimit,
    UrlPath(InUrl { graph, path }): UrlPath<InUrl>,
    method: Method,
    headers: HeaderMap,
    Json(written): Json<WrittenField>,
) -> Answer {
    app.sessions.check(&method, &headers, Instant::now())?;
    let graph = find_graph(&app, &limit, &graph).await?;
    let WrittenField { field, value, revision } = written;
    let edit = if value.is_null() {
        json!({"unset": {"path": path}, "field": field})
    } else {
        json!({"set": {"path": path}, "field": field, "value": value})
    };
    let applied = app
        .grove
        .apply(&graph.root, &path, &revision, &json!([edit]), EDITED)
        .await?;
    Ok(Json(applied).into_response())
}

/// What the person confirms of what an agent wrote.
#[derive(Deserialize)]
struct Confirmed {
    /// As the record's `origin.unconfirmed` names it. Absent, every part.
    part: Option<String>,
    /// The record's revision when the person saw it.
    revision: String,
}

/// Takes a part of the record, or every part, out of those an agent wrote and nobody has confirmed, for a session, and
/// answers with what `apply` printed; 409 `conflict` when the record has changed since `revision`, as the person then
/// confirms what they haven't seen.
async fn confirm(
    State(app): State<Arc<App>>,
    limit: GraphLimit,
    UrlPath(InUrl { graph, path }): UrlPath<InUrl>,
    method: Method,
    headers: HeaderMap,
    Json(Confirmed { part, revision }): Json<Confirmed>,
) -> Answer {
    app.sessions.check(&method, &headers, Instant::now())?;
    let graph = find_graph(&app, &limit, &graph).await?;
    let mut edit = json!({"confirm": {"path": path}});
    if let Some(part) = part {
        edit["field"] = json!(part);
    }
    let applied = app
        .grove
        .apply(&graph.root, &path, &revision, &json!([edit]), "Confirmed in the reader")
        .await?;
    Ok(Json(applied).into_response())
}

/// The records with a part that an agent wrote and nobody has confirmed, in the graph's order: each one's path, title
/// and those parts.
async fn unconfirmed(Place { app, graph, .. }: Place) -> Answer {
    let found = app.grove.query(&graph.root, "where origin.unconfirmed is set").await?;
    let listed: Vec<Value> = found
        .as_array()
        .into_iter()
        .flatten()
        .map(|record| {
            json!({
                "path": record.get("path"),
                "title": record.get("title"),
                "parts": record.pointer("/origin/unconfirmed"),
            })
        })
        .collect();
    Ok(Json(listed).into_response())
}

/// The record as `grove get` prints it, with its text when it is text: `textKind` is `markdown`, or `plain` for any
/// other text, which the app shows as code; `editable`, whether `write_text` takes it; `blocks`, a Markdown text's parts (`blocks::parts`); and `folder`, whether
/// the record is a folder. Also `declared`, the declarations of its fields (`declared_of`), and `typeFields`, the names
/// of those its type declares. With `or`, the record there when `path` finds none (`Or`).
async fn record(Query(Or { or }): Query<Or>, Place { app, graph, path }: Place) -> Answer {
    let record = get_either(&app, &graph, &path, or.as_deref()).await?;
    let own_path = record.get("path").and_then(Value::as_str).unwrap_or_default();
    let (type_fields, declared) = declared_of(&app.grove.describe(&graph.root, own_path).await?, &record);
    let text = text_of(&graph, &record).await?;
    // A folder's own file is in it, so its text's relative links are read from the record itself (model-spec.md,
    // links in text, rule 1).
    let folder = graph.root.join(own_path).is_dir();
    let mut answer = json!({"record": record, "declared": declared, "typeFields": type_fields});
    if let Some(Text { kind, text, editable }) = text {
        match kind {
            TextKind::Markdown => {
                answer["textKind"] = json!("markdown");
                answer["blocks"] = json!(blocks::parts(&text));
            }
            TextKind::Plain => answer["textKind"] = json!("plain"),
        }
        answer["text"] = json!(text);
        answer["folder"] = json!(folder);
        answer["editable"] = json!(editable);
    }
    Ok(Json(answer).into_response())
}

/// The declarations that hold for the record's fields, by name, from what `grove describe` says of it: its type's
/// fields, then the fields declared for every record there. Before them, the names of its type's fields, in order.
fn declared_of(place: &Value, record: &Value) -> (Vec<String>, Map<String, Value>) {
    let type_name = record.pointer("/resolved/name").and_then(Value::as_str);
    let of_type = type_name.and_then(|name| place.get("types")?.get(name)?.pointer("/type/fields")?.as_object());
    let mut declared = of_type.cloned().unwrap_or_default();
    let type_fields = declared.keys().cloned().collect();
    for (name, common) in place.get("fields").and_then(Value::as_object).into_iter().flatten() {
        if let Some(field) = common.get("field") {
            declared.entry(name.clone()).or_insert_with(|| field.clone());
        }
    }
    (type_fields, declared)
}

/// The record's children, for the tree: each one's path and title, whether it has children of its own, and its
/// content's media type and extension when it has content.
async fn children(Place { app, graph, path }: Place) -> Answer {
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

/// For each of the record's children: how many children it has, and how many records are below it at any depth. Apart
/// from `children`, as it reads the whole of what is below, and nothing on the page waits for it.
async fn counts(Place { app, graph, path }: Place) -> Answer {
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
async fn blob(Query(Or { or }): Query<Or>, Place { app, graph, path }: Place) -> Answer {
    let record = get_either(&app, &graph, &path, or.as_deref()).await?;
    send_blob(&graph, &record).await
}

/// The bytes of the one record named `name`, as an embed by name (`![[photo.png]]`) finds it (`find_named`).
async fn named_blob(Query(Named { name }): Query<Named>, Place { app, graph, .. }: Place) -> Answer {
    let path = find_named(&app, &graph, &name).await?;
    let record = app.grove.get(&graph.root, &path).await?;
    send_blob(&graph, &record).await
}

/// The record's PDF, for the browser's viewer (`record_file::pdf`); 404 for a record that holds none.
async fn pdf(Place { app, graph, path }: Place) -> Answer {
    let record = app.grove.get(&graph.root, &path).await?;
    let Some((record_file::PDF, extension)) = content_of(&record) else {
        return Err(Refused::new(
            StatusCode::NOT_FOUND,
            "no_pdf",
            "The record holds no PDF.",
        ));
    };
    let bytes = tokio::fs::read(file_of(&graph, &record)?).await.map_err(unreadable)?;
    let name = record.get("name").and_then(Value::as_str).unwrap_or("file");
    Ok(record_file::pdf(name, extension, bytes))
}

async fn send_blob(graph: &Graph, record: &Value) -> Answer {
    let Some((media, extension)) = content_of(record) else {
        return Err(Refused::new(
            StatusCode::NOT_FOUND,
            "no_content",
            "The record holds no file.",
        ));
    };
    let file = file_of(graph, record)?;
    let bytes = tokio::fs::read(&file).await.map_err(unreadable)?;
    let name = record.get("name").and_then(Value::as_str).unwrap_or("file");
    Ok(record_file::response(media, name, extension, bytes))
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

/// The path of the one record named `name`, compared by key, as a wikilink finds it: 404 when none is, 409 when
/// several are.
async fn resolve(Query(Named { name }): Query<Named>, Place { app, graph, .. }: Place) -> Answer {
    let path = find_named(&app, &graph, &name).await?;
    Ok(Json(json!({"path": path})).into_response())
}

/// The path of the one record named `name`, as core's name index finds it (crates/core/src/links.rs, `name_index`): by
/// its name, or when none has it, by its name and its file's extension, so `report.pdf` finds the blob `report`.
async fn find_named(app: &App, graph: &Graph, name: &str) -> Result<String, Refused> {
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
        Some([]) => Err(Refused::new(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("Nothing is named {name}."),
        )),
        _ => Err(Refused::new(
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
async fn search(Query(Searched { q }): Query<Searched>, Place { app, graph, .. }: Place) -> Answer {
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
async fn changes(Place { app, graph, .. }: Place) -> Answer {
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

/// The `block`th top-level `html` block of the record's Markdown text, from 0, as a page (`html_block::response`): in a
/// sandbox with no origin, running only the height script, framed only by the app, and sent only to a frame. Anything
/// else gets a 404, and so do a record that isn't Markdown and a number with no block. A block of more than 256 KB is
/// refused, as Upheap refuses to publish one.
async fn frame(
    State(app): State<Arc<App>>,
    limit: GraphLimit,
    UrlPath(InUrl { graph, path }): UrlPath<InUrl>,
    Query(Framed { block }): Query<Framed>,
    request: HeaderMap,
) -> Answer {
    let no_block = || Refused::missing("There is no such HTML block.");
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
        return Err(Refused::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "too_large",
            "The HTML block holds more than 256 KB, and is shown as code.",
        ));
    }
    Ok(html_block::response(html))
}
