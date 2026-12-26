//! Upheap's workers and the agents they run: they have no device, but a token that Upheap gave.
//!
//! What they ask of Upheap is passed on to it, marked as from outside, so that only its API is there, and only for what
//! the token does. An agent may also read the graphs that the configuration opens to workers. Whether its run goes on is
//! asked of Upheap each time, as only it knows.

use super::browser;
use super::devices::{self, Device};
use super::pages;
use super::serve::{App, failed, not_let_in};
use crate::api;
use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header, request::Parts};
use axum::response::{IntoResponse, Response};
use grove_local::answer::Refused;
use grove_local::devices::DEVICES_HEADER;
use grove_pages::app_path::AppPath;
use grove_person::home;
use std::time::Instant;
use tokio::sync::Mutex;

/// The extension that Upheap is.
pub const UPHEAP: &str = "upheap";
/// The page of Upheap that lets a worker in, and the address here that leads to it. The code comes after its `#`, which
/// no server sees.
pub const LET_IN_WORKER: &str = "/let-in-worker";

/// What the tokens of a worker and of a run begin with.
const TOKENS: [&str; 2] = ["upw_", RUN_TOKEN];
const RUN_TOKEN: &str = "upr_";
/// What a worker asks before it has a token.
const JOINS: [&str; 2] = ["/api/v1/workers/join", "/api/v1/workers/join/wait"];
/// Its own page's requests carry this, and no form of another site can.
const CSRF: HeaderName = HeaderName::from_static("x-csrf-protection");
/// Says to Upheap's server that the request is from outside.
const FORWARDED_FOR: HeaderName = HeaderName::from_static("x-forwarded-for");

/// When Upheap was last looked for. Held while it is.
#[derive(Default)]
pub struct Looked(Mutex<Option<Instant>>);

/// The device or the agent that asks under `/v1`.
#[derive(Clone)]
pub enum Asks {
    Device(Device),
    /// An agent, with the token of a run that goes on.
    Run,
}

pub fn is_run_token(token: &str) -> bool {
    token.starts_with(RUN_TOKEN)
}

fn token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

/// Whether the request is a worker's or an agent's, to Upheap. A page's own have a cookie, and no token of these.
pub fn is_for_upheap(parts: &Parts) -> bool {
    let path = parts.uri.path();
    if !path.starts_with("/api/v1/") {
        return false;
    }
    let has_token = token(&parts.headers).is_some_and(|token| TOKENS.iter().any(|start| token.starts_with(start)));
    has_token
        || parts.method == Method::POST
            && JOINS.contains(&path)
            && parts.headers.contains_key(CSRF)
            && !parts.headers.contains_key(header::COOKIE)
}

/// Passes the request on to Upheap.
pub async fn pass(app: &App, mut parts: Parts, body: Body) -> Result<Response, Refused> {
    let mut added = outside()?;
    if let Some(authorization) = parts.headers.get(header::AUTHORIZATION) {
        added.insert(header::AUTHORIZATION, authorization.clone());
    }
    for name in [header::COOKIE, header::SET_COOKIE] {
        parts.headers.remove(name);
    }
    browser::set_path(&mut parts)?;
    find_upheap(app).await?;
    pages::send(app, UPHEAP, added, Request::from_parts(parts, body)).await
}

/// Lets in the agent whose run's token this is, while the run goes on.
pub async fn admit(app: &App, token: &str) -> Result<Asks, Refused> {
    let mut request = Request::new(Body::empty());
    let headers = request.headers_mut();
    headers.insert(api::PATH, HeaderValue::from_static("/api/v1/run"));
    let mut added = outside()?;
    let bearer = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| not_let_in())?;
    added.insert(header::AUTHORIZATION, bearer);
    find_upheap(app).await?;
    let answer = pages::send(app, UPHEAP, added, request).await?;
    match answer.status() {
        StatusCode::OK => Ok(Asks::Run),
        status if status.is_server_error() => Err(failed("Upheap can't say whether a run goes on")),
        _ => Err(not_let_in()),
    }
}

/// What marks a request as one from outside, with the devices there are, so that a worker goes with the device that let
/// it in.
fn outside() -> Result<HeaderMap, Refused> {
    let devices = devices::read(&home()).map_err(|_| failed("the devices can't be read"))?;
    let mut headers = HeaderMap::new();
    headers.insert(FORWARDED_FOR, HeaderValue::from_static("elsewhere"));
    headers.insert(DEVICES_HEADER, ids(&devices)?);
    Ok(headers)
}

/// The IDs of the devices, for `DEVICES_HEADER`. A browser that hasn't used its link has none yet.
pub fn ids(devices: &[Device]) -> Result<HeaderValue, Refused> {
    let ids: Vec<_> = devices.iter().map(Device::id).filter(|id| !id.is_empty()).collect();
    HeaderValue::from_str(&ids.join(",")).map_err(|_| failed("the devices can't be named"))
}

/// Looks up where Upheap is, unless that is known. It takes a few programs, and anybody may ask, so not again right after
/// it wasn't there.
async fn find_upheap(app: &App) -> Result<(), Refused> {
    if app.ports.get(UPHEAP).is_some() {
        return Ok(());
    }
    let mut looked = app.looked_for_upheap.0.lock().await;
    if app.ports.get(UPHEAP).is_some() {
        return Ok(());
    }
    if looked.is_some_and(|at| at.elapsed() < browser::ASKS_AFTER) {
        return Err(Refused::new(
            StatusCode::BAD_GATEWAY,
            "page_down",
            "Upheap isn't running there".to_owned(),
        ));
    }
    let found = pages::link(app, UPHEAP, &AppPath::default()).await;
    *looked = Some(Instant::now());
    found.map(drop)
}

/// Answers the link that a worker shows. A browser that has Upheap's page here goes on to it, and keeps what is after the
/// `#`. Any other is told where to go with the code. Nobody is let in by it.
pub async fn lead(app: &App, device: Option<&Device>, retry: bool) -> Response {
    let address = device
        .filter(|device| device.pages.iter().any(|page| page == UPHEAP))
        .and_then(|device| device.browser.as_ref());
    let found = find_upheap(app).await.ok().and_then(|()| app.ports.get(UPHEAP));
    if let (Some(browser), Some(port)) = (address, found) {
        let to = format!("{}:{port}{LET_IN_WORKER}", browser::without_port(&browser.address));
        let headers = [
            (header::LOCATION, to),
            (header::CACHE_CONTROL, "no-store".to_owned()),
            (header::REFERRER_POLICY, "no-referrer".to_owned()),
        ];
        return (StatusCode::SEE_OTHER, headers).into_response();
    }
    let retry = if retry {
        format!("<p>Another website led here.<p><a class=\"on\" href=\"{LET_IN_WORKER}\">Go on in this browser</a>")
    } else {
        String::new()
    };
    let here = found.map_or_else(String::new, |port| {
        format!(
            "<p>On the computer that runs Upheap:\
             <p><a class=\"on\" href=\"http://127.0.0.1:{port}{LET_IN_WORKER}\">Open Upheap on this computer</a>"
        )
    });
    let body = format!(
        "<h1>Let a worker in</h1><p id=\"code\">{retry}{here}\
         <p>On another device: open Upheap there, press Let a worker in on its Agents page, and type the code."
    );
    browser::html_with_script(StatusCode::OK, &body, CARRY_CODE)
}

/// Shows the code and takes it along in the links. Anything that isn't one is left out.
const CARRY_CODE: &str = "const code=location.hash.slice(1).toUpperCase();\
    if(/^[A-Z0-9]{4}-?[A-Z0-9]{4}$/.test(code)){\
    document.getElementById('code').textContent='The worker shows '+code+'.';\
    for(const a of document.querySelectorAll('a.on'))a.hash=code}";

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    fn is_passed(method: Method, uri: &str, headers: &[(&'static str, &'static str)]) -> bool {
        let mut request = Request::new(());
        *request.method_mut() = method;
        *request.uri_mut() = uri.parse().expect("an address");
        for (name, value) in headers {
            request.headers_mut().insert(*name, HeaderValue::from_static(value));
        }
        is_for_upheap(&request.into_parts().0)
    }

    #[gtest]
    fn only_a_workers_and_a_runs_token_reach_upheap_and_without_one_only_to_join() {
        let bearer = |token| [("authorization", token)];
        expect_true!(is_passed(Method::GET, "/api/v1/me", &bearer("Bearer upw_x")));
        expect_true!(is_passed(Method::POST, "/api/v1/work/runs", &bearer("Bearer upr_x")));
        for join in JOINS {
            expect_true!(is_passed(Method::POST, join, &[("x-csrf-protection", "1")]), "{join}");
            expect_false!(is_passed(Method::POST, join, &[]), "{join}");
            expect_false!(is_passed(Method::GET, join, &[("x-csrf-protection", "1")]), "{join}");
            let of_a_page = [("x-csrf-protection", "1"), ("cookie", "a=b")];
            expect_false!(is_passed(Method::POST, join, &of_a_page), "{join}");
        }
        expect_false!(is_passed(Method::GET, "/api/v1/me", &bearer("Bearer uph_x")));
        expect_false!(is_passed(Method::GET, "/api/v1/me", &bearer("Basic upw_x")));
        expect_false!(is_passed(Method::GET, "/api/v1/me", &[]));
        expect_false!(is_passed(Method::GET, "/api/pages", &bearer("Bearer upw_x")));
        expect_false!(is_passed(
            Method::GET,
            "/api/v1/workers/waiting/KTRW4821",
            &[("x-csrf-protection", "1")]
        ));
    }

    #[gtest]
    fn a_browser_that_has_not_used_its_link_is_not_named() -> googletest::Result<()> {
        let (laptop, _) = devices::make("laptop".to_owned(), Vec::new(), Vec::new());
        let phone = devices::make_browser(
            "phone".to_owned(),
            Vec::new(),
            Vec::new(),
            "https://home.example".to_owned(),
        );
        let id = laptop.id().to_owned();
        expect_that!(ids(&[laptop, phone]).ok(), some(eq(&HeaderValue::from_str(&id)?)));
        Ok(())
    }
}
