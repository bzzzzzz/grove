//! `grove home serve`. The log holds the start and failures by kind: never a page's path, which may name a record.

use crate::browsers::Browsers;
use crate::web::{self, Address, Listed};
use crate::{Failure, grove, port};
use axum::extract::{Path as UrlPath, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{any, get, post};
use axum::{Json, Router};
use grove_local::guard::Guard;
use grove_local::own_link::{self, ASK_PATH, Ask, SPEND_PATH};
use grove_local::shell::TABLE;
use grove_local::sign_in::{Codes, land, refused};
use grove_local::web_app::WebApp;
use grove_pages::app_path::AppPath;
use grove_person::home;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use tokio::net::TcpListener;
use tokio::process::Command;
use tokio::signal::unix::{SignalKind, signal};

/// How long `grove` has for an answer.
const PATIENCE: Duration = Duration::from_secs(20);

struct Shared {
    grove: PathBuf,
    /// What `url` shows who it is by.
    secret: String,
    guard: Guard,
    web_app: WebApp,
    /// Each for the page to land on.
    codes: Codes<AppPath>,
    browsers: Browsers,
}

type App = State<Arc<Shared>>;

pub async fn serve() -> Result<(), Failure> {
    let (grove, port) = (grove()?, port()?);
    let listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|source| Failure::Said(format!("can't listen on 127.0.0.1:{port}: {source}")))?;
    // With the port taken, so that of two servers only one makes a secret.
    let secret = own_link::read_or_make_secret(&grove).map_err(|error| Failure::Said(error.to_string()))?;
    let mut terminated =
        signal(SignalKind::terminate()).map_err(|source| Failure::Said(format!("the signals: {source}")))?;
    let shared = Arc::new(Shared {
        grove,
        secret,
        guard: Guard::new(port),
        // Each page is on a port of its own, which it names when it is opened.
        web_app: web::app("http://127.0.0.1:*"),
        codes: Codes::default(),
        browsers: Browsers::read(&home(), port),
    });
    println!("serving the pages on http://127.0.0.1:{port}/");
    // Nothing it answers is worth waiting for.
    tokio::select! {
        served = axum::serve(listener, router(shared)) => {
            served.map_err(|source| Failure::Said(format!("the server failed: {source}")))
        }
        _ = terminated.recv() => Ok(()),
        _ = tokio::signal::ctrl_c() => Ok(()),
    }
}

fn router(shared: Arc<Shared>) -> Router {
    Router::new()
        .route(ASK_PATH, post(make_code))
        .route(SPEND_PATH, get(spend_code))
        .route(web::PAGES, get(pages))
        .route(web::ADDRESS, get(address))
        .route("/api/{*rest}", any(no_such_api))
        .fallback(web_app)
        .layer(middleware::from_fn_with_state(Arc::clone(&shared), admit))
        .with_state(shared)
}

fn refuse(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({"code": code, "message": message}))).into_response()
}

/// Lets in only the server's own pages, and those only in a browser that was let in: from here every page opens signed
/// in.
async fn admit(State(shared): App, request: Request, next: Next) -> Response {
    let (method, path) = (request.method(), request.uri().path());
    let needs_no_cookie = match *method {
        // Each has its own proof.
        Method::POST => path == ASK_PATH,
        // The rest is the same for everyone.
        _ => [SPEND_PATH, "/apple-touch-icon.png", web::MANIFEST].contains(&path) || path.starts_with("/assets/"),
    };
    let headers = request.headers();
    let is_admitted = shared.guard.admits(method, request.uri(), headers);
    let mut answer = if !is_admitted {
        refuse(StatusCode::FORBIDDEN, "forbidden", "Only Grove's own page may ask it.")
    } else if needs_no_cookie || shared.browsers.is_let_in(headers, SystemTime::now()) {
        next.run(request).await
    } else if web::is_api(path) {
        refuse(StatusCode::UNAUTHORIZED, "signed_out", "This browser isn't let in.")
    } else {
        signed_out()
    };
    let headers = answer.headers_mut();
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    answer
}

fn signed_out() -> Response {
    let headers = [
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; frame-ancestors 'none'",
        ),
        (header::REFERRER_POLICY, "no-referrer"),
    ];
    let page = "<!doctype html><title>Grove</title><p>This browser isn't let in, or was let in too long ago. Open the \
                page from Grove's menu, or run <code>grove home open</code>.";
    (StatusCode::UNAUTHORIZED, headers, Html(page)).into_response()
}

async fn no_such_api() -> Response {
    refuse(StatusCode::NOT_FOUND, "not_found", "There is no such address here.")
}

async fn web_app(State(shared): App, method: Method, uri: Uri, headers: HeaderMap) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    shared.web_app.answer(&uri, &headers)
}

/// Makes a code for `grove home url`, which has the secret.
async fn make_code(State(shared): App, headers: HeaderMap, Json(ask): Json<Ask>) -> Response {
    own_link::answer(&shared.codes, &shared.secret, &headers, &ask)
}

#[derive(Deserialize)]
struct Spent {
    code: String,
}

async fn spend_code(State(shared): App, headers: HeaderMap, Query(spent): Query<Spent>) -> Response {
    let Some(path) = shared.codes.spend(&spent.code, Instant::now()) else {
        return refused("Grove", "grove home open");
    };
    match shared.browsers.let_in(&headers, SystemTime::now()) {
        Ok(cookie) => land(cookie, &path),
        Err(error) => {
            println!("who was let in can't be kept: {}", error.kind());
            refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "failed",
                "This browser can't be let in now.",
            )
        }
    }
}

/// What `grove` prints, or why it doesn't: `None` when it can't be asked.
async fn ask(shared: &Shared, args: &[&str]) -> Result<String, Option<String>> {
    let running = Command::new(&shared.grove)
        .args(args)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    let Ok(Ok(output)) = tokio::time::timeout(PATIENCE, running).await else {
        println!("grove doesn't answer");
        return Err(None);
    };
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(Some(String::from_utf8_lossy(&output.stderr).trim().to_owned()))
    }
}

/// The pages of the extensions that are on, this one aside, as `grove extensions` has them: those of this computer by
/// name, and those of others after them.
fn read_pages(printed: &str) -> Option<Vec<Listed>> {
    let rows: Vec<Value> = serde_json::from_str(printed).ok()?;
    let on = rows.iter().filter(|row| {
        row["on"] == true && row["state"] != "off" && row["description"]["page"] == true && row["name"] != TABLE
    });
    let listed = on.filter_map(|row| {
        let name = row["name"].as_str()?;
        let title = row["description"]["title"].as_str().unwrap_or(name);
        Some(Listed {
            name: name.to_owned(),
            title: title.to_owned(),
        })
    });
    Some(listed.collect())
}

async fn list(shared: &Shared) -> Option<Vec<Listed>> {
    read_pages(&ask(shared, &["extensions"]).await.ok()?)
}

async fn pages(State(shared): App) -> Response {
    match list(&shared).await {
        Some(pages) => Json(pages).into_response(),
        None => refuse(StatusCode::BAD_GATEWAY, "failed", "The extensions can't be listed."),
    }
}

/// Has the extension's `url` give a link that opens its page signed in.
async fn address(State(shared): App, UrlPath(name): UrlPath<String>, Query(asked): Query<web::Ask>) -> Response {
    let Ok(path) = asked.path.parse::<AppPath>() else {
        return refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
            "That is no path of a page.",
        );
    };
    // Only what is listed is run.
    if !list(&shared)
        .await
        .is_some_and(|pages| pages.iter().any(|page| page.name == name))
    {
        return refuse(
            StatusCode::NOT_FOUND,
            "not_found",
            "There is no such page, or it is off.",
        );
    }
    match ask(&shared, &[&name, "url", "--path", path.as_str()]).await {
        Ok(printed) if printed.starts_with("http://127.0.0.1:") => Json(Address {
            address: printed.trim().to_owned(),
        })
        .into_response(),
        Ok(_) => refuse(
            StatusCode::BAD_GATEWAY,
            "page_down",
            "It gave an address that isn't on this computer.",
        ),
        Err(why) => refuse(
            StatusCode::BAD_GATEWAY,
            "page_down",
            &why.unwrap_or_else(|| "It doesn't answer.".to_owned()),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn the_pages_are_those_that_are_on_but_its_own() {
        let row = |name: &str, on: bool, page: bool| json!({"name": name, "on": on, "state": "running", "description": {"title": name.to_uppercase(), "page": page}});
        let mut gone = row("gone", true, true);
        gone["description"].take();
        let printed = json!([
            row("browse", true, true),
            row("home", true, true),
            row("off", false, true),
            row("telegram", true, false),
            gone,
            row("classify@studio", true, true),
        ]);
        let pages = read_pages(&printed.to_string()).expect("read");
        let names: Vec<_> = pages
            .iter()
            .map(|page| (page.name.as_str(), page.title.as_str()))
            .collect();
        expect_eq!(names, [("browse", "BROWSE"), ("classify@studio", "CLASSIFY@STUDIO")]);
        expect_true!(read_pages("no JSON").is_none());
    }
}
