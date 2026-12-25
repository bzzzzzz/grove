//! A page of the other computer, at hand on 127.0.0.1: every request is passed on with the token, which no browser gets.

use super::server::{Server, answer_in_time};
use crate::api::{self, ANSWERS, PAGE, PATH};
use crate::proxy::{self, Cookies};
use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use grove_local::guard::Guard;
use grove_local::shell;
use sha2::{Digest, Sha256};
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::{Notify, oneshot};

/// The ports of the pages. Below those the system gives to outgoing connections.
const FIRST_PORT: u16 = 21_000;
const PORTS: u16 = 9_000;

struct Page {
    server: Arc<Server>,
    extension: String,
    guard: Guard,
    cookies: Cookies,
    /// Has `serve` look at the server now.
    look: Arc<Notify>,
}

/// Listens for the page: on the port it had, else on one made from its name, so that an open page finds it again after a
/// restart; on the next when that is taken.
pub async fn listen(name: &str, before: Option<u16>) -> std::io::Result<(TcpListener, u16)> {
    let digest = Sha256::digest(name.as_bytes());
    let start = u16::from_be_bytes([digest[0], digest[1]]) % PORTS;
    let made = (0..100).map(|next| FIRST_PORT + (start + next) % PORTS);
    let mut last = None;
    for port in before.into_iter().chain(made) {
        match TcpListener::bind(("127.0.0.1", port)).await {
            Ok(listener) => return Ok((listener, port)),
            Err(error) => last = Some(error),
        }
    }
    Err(last.unwrap_or_else(|| std::io::ErrorKind::AddrInUse.into()))
}

/// Serves the page for as long as this program runs.
pub async fn serve(
    listener: TcpListener,
    port: u16,
    server: Arc<Server>,
    extension: String,
    look: Arc<Notify>,
) -> std::io::Result<()> {
    let page = Arc::new(Page {
        server,
        extension,
        guard: Guard::new(port).with_open_assets(),
        cookies: Cookies::new(port),
        look,
    });
    axum::serve(listener, Router::new().fallback(pass).with_state(page)).await
}

fn say(status: StatusCode, why: String) -> Response {
    let headers = [
        (header::CACHE_CONTROL, "no-store"),
        (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    (status, headers, why).into_response()
}

async fn pass(State(page): State<Arc<Page>>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    if !page.guard.admits(&parts.method, &parts.uri, &parts.headers) {
        return say(StatusCode::FORBIDDEN, "Only the page itself may ask here.".to_owned());
    }
    let mut headers = proxy::request_headers(&parts.headers);
    page.cookies.send(&mut headers);
    let path = parts.uri.path_and_query().map_or("/", |path| path.as_str());
    let Ok(path) = HeaderValue::from_str(path) else {
        return say(StatusCode::BAD_REQUEST, "That is no address of the page.".to_owned());
    };
    headers.insert(PATH, path);
    // `headers` adds to the token, and replaces nothing of it: `authorization` isn't passed on.
    let mut request = page
        .server
        .request(parts.method, &api::page_request(&page.extension))
        .headers(headers);
    let (sent, sending) = oneshot::channel::<()>();
    if proxy::has_body(&parts.headers) {
        let body = body.into_data_stream().inspect(move |_| {
            let _goes_with_the_body = &sent;
        });
        request = request.body(reqwest::Body::wrap_stream(body));
    } else {
        drop(sent);
    }
    let server = &page.server;
    let answered = match answer_in_time(request.send(), sending).await {
        Some(Ok(answered)) => answered,
        _ => return say(StatusCode::BAD_GATEWAY, format!("{} can't be reached.", server.name)),
    };
    match proxy::text(answered.headers(), ANSWERS) {
        Some(PAGE) => {}
        // Not with its status: a 401 would have the app ask the page for a new link.
        Some(_) => {
            // The token may have been replaced since.
            if answered.status() == StatusCode::UNAUTHORIZED {
                page.look.notify_one();
            }
            return say(StatusCode::BAD_GATEWAY, server.refusal(answered).await.to_string());
        }
        None => return say(StatusCode::BAD_GATEWAY, server.is_not_share().to_string()),
    }
    let mut answer = Response::new(Body::empty());
    *answer.status_mut() = answered.status();
    *answer.headers_mut() = proxy::answer_headers(answered.headers());
    page.cookies.receive(answer.headers_mut());
    shell::reframe(answer.headers_mut(), shell::address());
    *answer.body_mut() = Body::from_stream(answered.bytes_stream());
    answer
}
