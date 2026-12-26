//! `grove share serve`. Every request carries a device's token, and does only what that device was given: a computer's
//! under `/v1`, and a browser's anywhere else (`browser`). The agents of Upheap's workers have a token of their own
//! (`workers`).
//!
//! The log holds the start and failures by kind: never a name of a graph, a record or a device, nor what was asked.

use super::devices::{self, Device};
use super::pages::{self, Ports};
use super::workers::{self, Asks};
use super::{Failure, Graph, browser, capture, given, graphs, notices};
use crate::api::{self, ANSWERS, About, Notices, PAGE, PagePath, Ran, Rows, Run};
use crate::grove::Grove;
use axum::extract::{DefaultBodyLimit, Path as UrlPath, Query, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use axum::{Extension, Json, Router};
use futures_util::TryStreamExt;
use grove_elsewhere::command::Command;
use grove_local::answer::Refused;
use grove_local::record_file::{TextKind, own_file};
use grove_local::server::{listen, stopped};
use grove_pages::app_path::AppPath;
use grove_person::home;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::ffi::OsString;
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use tokio_util::io::{StreamReader, SyncIoBridge};

/// How many commands run at once. The others wait.
const AT_ONCE: usize = 8;

/// The most that a command may be, which an `apply` with long texts can be.
const LONGEST_COMMAND: usize = 64 << 20;

/// How long the text of a file may take to read.
const READS_WITHIN: Duration = Duration::from_secs(60);

/// How long a request for notices waits for one, and how often it looks. Shorter than what is in front may wait.
const WAITS_FOR: Duration = Duration::from_secs(25);
const LOOKS_EVERY: Duration = Duration::from_millis(500);

pub struct App {
    pub grove: Grove,
    pub http: reqwest::Client,
    pub ports: Ports,
    pub signed_in: browser::SignedIn,
    pub looked_for_upheap: workers::Looked,
    turns: Semaphore,
}

type Shared = State<Arc<App>>;

pub async fn serve(grove: Grove) -> Result<(), Failure> {
    let port = super::port()?;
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
        looked_for_upheap: workers::Looked::default(),
        turns: Semaphore::new(AT_ONCE),
    });
    let listener = listen(port).await.map_err(Failure::Said)?;
    println!("serving devices on http://127.0.0.1:{port}/");
    // Not gracefully: a request for notices waits long, and what grove was asked to write it finishes by itself.
    tokio::select! {
        served = axum::serve(listener, router(app)) => {
            served.map_err(|source| Failure::Said(format!("the server failed: {source}")))
        }
        () = stopped() => Ok(()),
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
        .layer(middleware::from_fn_with_state(app.clone(), admit))
        .fallback(browser::answer)
        .with_state(app)
}

/// Lets in who has the token of a device, or of a run that goes on, and says nothing to anybody else.
async fn admit(State(app): Shared, mut request: Request, next: Next) -> Response {
    let token = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok()?.strip_prefix("Bearer "))
        .map(str::to_owned);
    let asks = match (token, devices::read(&home())) {
        (Some(token), _) if workers::is_run_token(&token) => workers::admit(&app, &token).await,
        (Some(token), Ok(devices)) => devices::find(devices, &token).map(Asks::Device).ok_or_else(not_let_in),
        (None, _) => Err(not_let_in()),
        (_, Err(error)) => {
            println!("the devices can't be read: {}", error.kind());
            Err(not_let_in())
        }
    };
    let mut answer = match asks {
        // Both look at who asks.
        Ok(Asks::Run) if ![api::ABOUT, api::RUN].contains(&request.uri().path()) => Refused::new(
            StatusCode::FORBIDDEN,
            "not_allowed",
            "a run may only read graphs here".to_owned(),
        )
        .into_response(),
        Ok(asks) => {
            if let Asks::Device(device) = &asks {
                request.extensions_mut().insert(device.clone());
            }
            request.extensions_mut().insert(asks);
            next.run(request).await
        }
        Err(refused) => refused.into_response(),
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

pub fn invalid(why: &str) -> Refused {
    Refused::new(StatusCode::UNPROCESSABLE_ENTITY, "invalid_request", why)
}

pub fn not_let_in() -> Refused {
    Refused::new(StatusCode::UNAUTHORIZED, "not_allowed", "this device isn't let in")
}

pub fn failed(what: &str) -> Refused {
    println!("{what}");
    Refused::new(StatusCode::BAD_GATEWAY, "failed", what)
}

impl App {
    /// The graphs the device may use now.
    pub async fn graphs_of(&self, device: &Device) -> Result<Vec<Graph>, Refused> {
        // Why isn't said there: it may name what the device wasn't given.
        let listed = graphs(&self.grove)
            .await
            .map_err(|_| failed("the graphs can't be listed"))?;
        Ok(given(&listed, device).cloned().collect())
    }

    /// The graphs that who asks may use now: a run, those the configuration opens to workers.
    async fn graphs_for(&self, asks: &Asks) -> Result<Vec<Graph>, Refused> {
        match asks {
            Asks::Device(device) => self.graphs_of(device).await,
            Asks::Run => {
                let mut listed = graphs(&self.grove)
                    .await
                    .map_err(|_| failed("the graphs can't be listed"))?;
                listed.retain(|graph| graph.usable && graph.workers);
                Ok(listed)
            }
        }
    }

    /// The graph of that name, or what `grove` would say of one that isn't there. One that is and may not be used isn't
    /// told of.
    async fn find_graph(&self, asks: &Asks, name: &str) -> Result<Result<Graph, Ran>, Refused> {
        let graphs = self.graphs_for(asks).await?;
        Ok(graphs.into_iter().find(|one| one.name == name).ok_or_else(|| {
            let whom = match asks {
                Asks::Device(_) => "this device",
                Asks::Run => "workers",
            };
            refuse(4, "not_found", &format!("there is no graph {name} for {whom}"))
        }))
    }

    /// Runs `grove` on the graph, to its end even when nobody waits for the answer. `needed` is dropped after that.
    async fn on_graph(
        self: Arc<App>,
        graph: &Graph,
        args: Vec<OsString>,
        input: Option<String>,
        needed: impl Send + 'static,
    ) -> Result<Ran, Refused> {
        let all: Vec<OsString> = ["--graph".into(), graph.root.clone().into_os_string()]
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
            Ok(Err(error)) => Err(failed(&format!("grove can't be run: {}", error.kind()))),
            Err(_) => Err(failed("running grove failed")),
        }
    }
}

/// What `grove` prints when it refuses.
fn refuse(exit: u8, code: &str, message: &str) -> Ran {
    Ran {
        code: exit,
        out: String::new(),
        err: json!({"code": code, "message": message}).to_string(),
    }
}

impl App {
    /// The text of the record that `grove get` printed, also of a document such as a PDF; none when it has none.
    async fn read_text(&self, graph: &Graph, record: &Map<String, Value>) -> Option<String> {
        let content = record.get("content")?.as_object()?;
        let file = own_file(
            &graph.root,
            record.get("path")?.as_str()?,
            record.get("name")?.as_str()?,
            content.get("extension").and_then(Value::as_str),
        );
        let _turn = self.turns.acquire().await;
        // Stopped with the wait: a broken file may keep a reader busy for good.
        let read = self
            .grove
            .run_while_awaited(vec!["read-text".into(), file.ok()?.into()]);
        let ran = tokio::time::timeout(READS_WITHIN, read).await.ok()?.ok()?;
        let media = content.get("mediaType").and_then(Value::as_str).unwrap_or_default();
        let text = match TextKind::of(media) {
            Some(kind) => kind.text(ran.out.as_bytes()),
            None => ran.out,
        };
        (!text.trim().is_empty()).then_some(text)
    }
}

async fn about(State(app): Shared, Extension(asks): Extension<Asks>) -> Result<Json<About>, Refused> {
    let graphs = app.graphs_for(&asks).await?;
    Ok(Json(About {
        api: api::API,
        graphs: graphs.into_iter().map(|graph| graph.name).collect(),
        pages: match asks {
            Asks::Device(device) => device.pages,
            Asks::Run => Vec::new(),
        },
    }))
}

async fn run(
    State(app): Shared,
    Extension(asks): Extension<Asks>,
    asked: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Ran>, Refused> {
    let Json(asked) = asked.map_err(|_| invalid("the request isn't JSON, or is too long"))?;
    let Run { graph, command } = serde_json::from_value(asked).map_err(|_| {
        let why = "grove share there doesn't know this command, or an option of it; it may be older";
        Refused::new(StatusCode::UNPROCESSABLE_ENTITY, "unsupported", why.to_owned())
    })?;
    if matches!(asks, Asks::Run) && !command.only_reads() {
        return Ok(Json(refuse(3, "not_allowed", "a run may only read the graphs")));
    }
    let (args, input) = command.arguments();
    let input = input.map(str::to_owned);
    let graph = match app.find_graph(&asks, &graph).await? {
        Ok(graph) => graph,
        Err(ran) => return Ok(Json(ran)),
    };
    let mut ran = app.clone().on_graph(&graph, args, input, ()).await?;
    if let (Command::Get { .. }, Ok(Value::Object(mut record))) = (&command, serde_json::from_str(&ran.out)) {
        // It names a file of this computer.
        record.shift_remove("file");
        // An agent has nothing else that shows it the text: it opens no page, and no file of this computer.
        if let (Asks::Run, Some(text)) = (&asks, app.read_text(&graph, &record).await) {
            record.insert("text".to_owned(), json!(text));
        }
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
            return Err(invalid(&format!("the capture isn't one: {error}")));
        }
        Ok(Err(error)) => {
            return Err(failed(&format!("a capture didn't come whole: {}", error.kind())));
        }
        Err(_) => return Err(failed("taking a capture in failed")),
    };
    let mut args = vec!["capture".into()];
    args.extend(taken.asked.options.arguments());
    args.extend(["--".into(), taken.item.clone().into_os_string()]);
    let graph = taken.asked.graph.clone();
    // With the folder it was unpacked in, which is deleted when `taken` is dropped.
    let graph = match app.find_graph(&Asks::Device(device), &graph).await? {
        Ok(graph) => graph,
        Err(ran) => return Ok(Json(ran)),
    };
    let ran = app.on_graph(&graph, args, None, taken).await?;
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
    let mut rows = rows.map_err(|_| failed("the extensions can't be listed"))?;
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
            device = device.look_again(&home()).ok_or_else(not_let_in)?;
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
    let path: AppPath = wanted.path.parse().map_err(|_| invalid("that is no path of a page"))?;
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
    pages::pass(&app, &device, &extension, &names, request).await
}
