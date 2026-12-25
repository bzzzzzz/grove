//! `grove share serve`. Every request carries a device's token, and does only what that device was given: a computer's
//! under `/v1`, and a browser's anywhere else (`browser`).
//!
//! The log holds the start and failures by kind: never a name of a graph, a record or a device, nor what was asked.

use super::devices::{self, Device};
use super::pages::{self, Ports};
use super::{Failure, Graph, browser, capture, given, graphs, home, notices};
use crate::api::{self, ANSWERS, About, Notices, PAGE, PagePath, Ran, Rows, Run};
use crate::command::Command;
use crate::grove::Grove;
use axum::extract::{DefaultBodyLimit, Path as UrlPath, Query, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use axum::{Extension, Json, Router};
use futures_util::TryStreamExt;
use grove_local::app_path::AppPath;
use serde::Deserialize;
use serde_json::{Value, json};
use std::ffi::OsString;
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio_util::io::{StreamReader, SyncIoBridge};

/// How many commands run at once. The others wait.
const AT_ONCE: usize = 8;

/// The most that a command may be, which an `apply` with long texts can be.
const LONGEST_COMMAND: usize = 64 << 20;

/// How long a request for notices waits for one, and how often it looks. Shorter than what is in front may wait.
const WAITS_FOR: Duration = Duration::from_secs(25);
const LOOKS_EVERY: Duration = Duration::from_millis(500);

pub struct App {
    pub grove: Grove,
    pub http: reqwest::Client,
    pub ports: Ports,
    pub signed_in: browser::SignedIn,
    turns: Semaphore,
}

type Shared = State<Arc<App>>;

pub async fn serve(grove: Grove) -> Result<(), Failure> {
    let port =
        grove_local::config::port(&home(), crate::SHARE, super::PORT).map_err(|e| Failure::Said(e.to_string()))?;
    let http = reqwest::Client::builder()
        // It asks only this computer.
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .build()
        .map_err(|e| Failure::Said(format!("the server can't start: {e}")))?;
    let app = Arc::new(App {
        grove,
        http,
        ports: Ports::default(),
        signed_in: browser::SignedIn::default(),
        turns: Semaphore::new(AT_ONCE),
    });
    let listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|source| Failure::Said(format!("can't listen on 127.0.0.1:{port}: {source}")))?;
    println!("serving devices on http://127.0.0.1:{port}/");
    // Not gracefully: a request for notices waits long, and what grove was asked to write it finishes by itself.
    tokio::select! {
        served = axum::serve(listener, router(app)) => {
            served.map_err(|source| Failure::Said(format!("the server failed: {source}")))
        }
        () = crate::client::stopped() => Ok(()),
    }
}

fn router(app: Arc<App>) -> Router {
    Router::new()
        .route(api::ABOUT, get(about))
        .route(api::RUN, post(run).layer(DefaultBodyLimit::max(LONGEST_COMMAND)))
        .route(api::CAPTURE, post(take_capture))
        .route(api::EXTENSIONS, get(extensions))
        .route(api::NOTICES, get(wait_for_notices))
        .route("/v1/pages/{extension}/url", post(page_url))
        .route("/v1/pages/{extension}/request", any(page_request))
        .route(
            "/v1/{*unknown}",
            any(|| async {
                Refused::new(
                    StatusCode::NOT_FOUND,
                    "unsupported",
                    "grove share there doesn't know this; it may be older".to_owned(),
                )
            }),
        )
        // Of what is above alone: a browser has a cookie in place of a token.
        .layer(middleware::from_fn(admit))
        .fallback(browser::answer)
        .with_state(app)
}

/// Lets in who has the token of a device, and says nothing to anybody else.
async fn admit(mut request: Request, next: Next) -> Response {
    let token = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok()?.strip_prefix("Bearer "))
        .map(str::to_owned);
    let device = match (token, devices::read(&home())) {
        (Some(token), Ok(devices)) => devices::find(devices, &token),
        (None, _) => None,
        (_, Err(error)) => {
            println!("the devices can't be read: {}", error.kind());
            None
        }
    };
    let mut answer = match device {
        Some(device) => {
            request.extensions_mut().insert(device);
            next.run(request).await
        }
        None => Refused::not_let_in().into_response(),
    };
    let headers = answer.headers_mut();
    headers.entry(ANSWERS).or_insert(HeaderValue::from_static("1"));
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    answer
}

/// Marks what a page's server said, to be told from what `share` says of it.
pub fn answer_of_a_page(answer: &mut Response) {
    answer.headers_mut().insert(ANSWERS, HeaderValue::from_static(PAGE));
}

/// Why a request isn't answered, as `{code, message}`.
#[derive(Debug)]
pub struct Refused {
    status: StatusCode,
    code: &'static str,
    message: String,
}

impl Refused {
    pub fn new(status: StatusCode, code: &'static str, message: String) -> Refused {
        Refused { status, code, message }
    }

    pub fn invalid(why: &str) -> Refused {
        Refused::new(StatusCode::UNPROCESSABLE_ENTITY, "invalid_request", why.to_owned())
    }

    pub fn not_let_in() -> Refused {
        let message = "this device isn't let in".to_owned();
        Refused::new(StatusCode::UNAUTHORIZED, "not_allowed", message)
    }

    fn failed(what: &str) -> Refused {
        println!("{what}");
        Refused::new(StatusCode::BAD_GATEWAY, "failed", what.to_owned())
    }
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        (self.status, Json(json!({"code": self.code, "message": self.message}))).into_response()
    }
}

impl Refused {
    pub fn status(&self) -> StatusCode {
        self.status
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl App {
    /// The graphs the device may use now.
    pub async fn graphs_of(&self, device: &Device) -> Result<Vec<Graph>, Refused> {
        // Why isn't said there: it may name what the device wasn't given.
        let listed = graphs(&self.grove)
            .await
            .map_err(|_| Refused::failed("the graphs can't be listed"))?;
        Ok(given(&listed, device).cloned().collect())
    }

    /// Runs `grove` on a graph of the device, to its end even when nobody waits for the answer. `needed` is dropped after
    /// that.
    async fn on_graph(
        self: Arc<App>,
        device: &Device,
        graph: &str,
        args: Vec<OsString>,
        input: Option<String>,
        needed: impl Send + 'static,
    ) -> Result<Ran, Refused> {
        let graphs = self.graphs_of(device).await?;
        let Some(graph) = graphs.into_iter().find(|one| one.name == graph) else {
            // One that is there and wasn't given isn't told of.
            let message = format!("there is no graph {graph} for this device");
            return Ok(Ran {
                code: 4,
                out: String::new(),
                err: json!({"code": "not_found", "message": message}).to_string(),
            });
        };
        let all: Vec<OsString> = ["--graph".into(), graph.root.into_os_string()]
            .into_iter()
            .chain(args)
            .collect();
        let running = tokio::spawn(async move {
            let _turn = self.turns.acquire().await;
            let ran = self.grove.run(all, input.as_deref()).await;
            drop(needed);
            ran
        });
        match running.await {
            Ok(Ok(ran)) => Ok(ran),
            Ok(Err(error)) => Err(Refused::failed(&format!("grove can't be run: {}", error.kind()))),
            Err(_) => Err(Refused::failed("running grove failed")),
        }
    }
}

async fn about(State(app): Shared, Extension(device): Extension<Device>) -> Result<Json<About>, Refused> {
    let graphs = app.graphs_of(&device).await?;
    Ok(Json(About {
        api: api::API,
        graphs: graphs.into_iter().map(|graph| graph.name).collect(),
        pages: device.pages,
    }))
}

async fn run(
    State(app): Shared,
    Extension(device): Extension<Device>,
    asked: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Ran>, Refused> {
    let Json(asked) = asked.map_err(|_| Refused::invalid("the request isn't JSON, or is too long"))?;
    let Run { graph, command } = serde_json::from_value(asked).map_err(|_| {
        let why = "grove share there doesn't know this command, or an option of it; it may be older";
        Refused::new(StatusCode::UNPROCESSABLE_ENTITY, "unsupported", why.to_owned())
    })?;
    let (args, input) = command.arguments();
    let input = input.map(str::to_owned);
    let mut ran = app.on_graph(&device, &graph, args, input, ()).await?;
    if let (Command::Get { .. }, Ok(Value::Object(mut record))) = (&command, serde_json::from_str(&ran.out)) {
        // It names a file of this computer.
        record.shift_remove("file");
        ran.out = format!("{:#}\n", Value::Object(record));
    }
    Ok(Json(ran))
}

async fn take_capture(
    State(app): Shared,
    Extension(device): Extension<Device>,
    request: Request,
) -> Result<Json<Ran>, Refused> {
    let stream = request.into_body().into_data_stream().map_err(io::Error::other);
    let reader = SyncIoBridge::new(StreamReader::new(stream));
    let taken = tokio::task::spawn_blocking(move || capture::take(reader)).await;
    let taken = match taken {
        Ok(Ok(taken)) => taken,
        Ok(Err(error)) if error.kind() == io::ErrorKind::InvalidData => {
            return Err(Refused::invalid(&format!("the capture isn't one: {error}")));
        }
        Ok(Err(error)) => {
            return Err(Refused::failed(&format!(
                "a capture didn't come whole: {}",
                error.kind()
            )));
        }
        Err(_) => return Err(Refused::failed("taking a capture in failed")),
    };
    let mut args = vec!["capture".into()];
    args.extend(taken.asked.options.arguments());
    args.extend(["--".into(), taken.item.clone().into_os_string()]);
    let graph = taken.asked.graph.clone();
    // With the folder it was unpacked in, which is deleted when `taken` is dropped.
    let ran = app.on_graph(&device, &graph, args, None, taken).await?;
    Ok(Json(ran))
}

#[derive(Deserialize)]
struct AskStatus {
    #[serde(default)]
    status: bool,
}

/// The device's pages, as `grove extensions` tells of each. What runs on graphs isn't told by graph: how a graph stands
/// is asked of the graph.
async fn extensions(
    State(app): Shared,
    Extension(device): Extension<Device>,
    Query(ask): Query<AskStatus>,
) -> Result<Json<Rows>, Refused> {
    let rows = super::extensions(&app.grove, ask.status).await;
    let mut rows = rows.map_err(|_| Refused::failed("the extensions can't be listed"))?;
    rows.retain(|row| super::is_shareable(row) && device.pages.iter().any(|page| row["name"] == page.as_str()));
    let graphs = app.graphs_of(&device).await?;
    for row in rows.iter_mut().filter_map(Value::as_object_mut) {
        row.shift_remove("graphs");
        // Both may name a graph the device wasn't given.
        if row.contains_key("why") {
            row.insert("why".to_owned(), json!("it fails there"));
        }
        let Some(status) = row.get_mut("status").and_then(Value::as_object_mut) else {
            continue;
        };
        if status.contains_key("problem") {
            status.insert("problem".to_owned(), json!("it can't say how it stands there"));
        }
        if let Some(about) = status.shift_remove("graph")
            && !about
                .as_str()
                .is_some_and(|root| graphs.iter().any(|graph| graph.is_at(root.as_ref())))
        {
            row.shift_remove("status");
        }
    }
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct After {
    after: Option<String>,
}

async fn wait_for_notices(
    Extension(mut device): Extension<Device>,
    State(app): Shared,
    Query(After { after }): Query<After>,
) -> Result<Json<Notices>, Refused> {
    let until = Instant::now() + WAITS_FOR;
    let mut graphs = Vec::new();
    let mut seen = None;
    loop {
        // Looked at first without the graphs, which take a run of grove to list.
        let found = notices::read(&home(), after.as_deref(), &device, &graphs);
        if after.is_none() || (after.as_deref() == Some(found.last.as_str()) && Instant::now() >= until) {
            return Ok(Json(found));
        }
        if after.as_deref() != Some(found.last.as_str()) {
            if seen.is_some() {
                return Ok(Json(found));
            }
            seen = Some(());
            // It may have been taken out, or given something else, since it asked.
            device = device.look_again(&home()).ok_or_else(Refused::not_let_in)?;
            graphs = app.graphs_of(&device).await?;
            continue;
        }
        tokio::time::sleep(LOOKS_EVERY).await;
    }
}

fn check_page(device: &Device, extension: &str) -> Result<(), Refused> {
    if device.pages.iter().any(|page| page == extension) {
        return Ok(());
    }
    let message = format!("this device wasn't given the page of {extension}");
    Err(Refused::new(StatusCode::FORBIDDEN, "not_allowed", message))
}

async fn page_url(
    State(app): Shared,
    Extension(device): Extension<Device>,
    UrlPath(extension): UrlPath<String>,
    Json(wanted): Json<PagePath>,
) -> Result<Json<PagePath>, Refused> {
    check_page(&device, &extension)?;
    let path: AppPath = wanted
        .path
        .parse()
        .map_err(|_| Refused::invalid("that is no path of a page"))?;
    Ok(Json(pages::link(&app, &extension, &path).await?))
}

async fn page_request(
    State(app): Shared,
    Extension(device): Extension<Device>,
    UrlPath(extension): UrlPath<String>,
    request: Request,
) -> Result<Response, Refused> {
    check_page(&device, &extension)?;
    let graphs = app.graphs_of(&device).await?;
    let names: Vec<_> = graphs.into_iter().map(|graph| graph.name).collect();
    pages::pass(&app, &extension, &names, request).await
}
