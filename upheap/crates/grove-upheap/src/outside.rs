//! What is answered to another computer. The server listens on 127.0.0.1 only, and the owner may put something in front
//! of it that gives it an address, for a worker elsewhere (docs/user/upheap/tokens.md). Through that, only the API is
//! there, and only for who holds a token: never for a cookie, and never for a link that signs in to the web app.
//!
//! It keeps a page on another site that rebinds its name to 127.0.0.1 out too: it names its own host and has no token.

use crate::kept_tokens::PATHS as TOKENS_PATH;
use crate::sign_in::ASK_PATH;
use api::ApiError;
use axum::Json;
use axum::extract::{Request, State};
use axum::http::uri::Authority;
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use grove_local::graph_limit::GraphLimit;
use serde::Deserialize;
use service::{ServiceError, Services};
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// What a proxy on this computer adds, also one that names the server's own address as the host.
const OF_A_PROXY: [&str; 5] = ["forwarded", "via", "x-forwarded-for", "x-forwarded-host", "x-real-ip"];

#[derive(Clone)]
pub struct Inside {
    pub port: u16,
    pub services: Services,
    pub grove: PathBuf,
    /// The graph the tasks are in, by its folder.
    pub graph: PathBuf,
}

/// Lets a request of this computer pass, and one from outside when its token is good. That is asked before anything
/// else is done for it, as a change waits its turn and reads the graph.
pub async fn keep_out(State(inside): State<Inside>, mut request: Request, next: Next) -> Response {
    let limit = GraphLimit::of(request.headers());
    if limit.is_set() && !is_given(&limit, &inside.grove, &inside.graph).await {
        let why = "The graph with Upheap's tasks isn't given to this computer. Where the graph is, name it in \
                   ~/.config/typed-graph/config.toml and give it with grove share add --graph.";
        return (StatusCode::FORBIDDEN, why).into_response();
    }
    if limit.is_set() && request.method() == Method::POST && request.uri().path().starts_with(TOKENS_PATH) {
        // It would let in whoever has it after grove share remove.
        let title = "A token is made on the computer that runs Upheap: open its Account page there.";
        let problem = serde_json::json!({"code": "forbidden", "title": title, "status": 403});
        let kind = [(header::CONTENT_TYPE, "application/problem+json")];
        return (StatusCode::FORBIDDEN, kind, Json(problem)).into_response();
    }
    let authority = request.uri().authority();
    if is_inside(authority, request.headers(), inside.port) {
        return next.run(request).await;
    }
    let path = request.uri().path();
    if !path.starts_with("/api/v1/") || path == ASK_PATH {
        return ApiError::NoSuchRoute.into_response();
    }
    let Some(token) = crate::sign_in::bearer(request.headers()) else {
        return ApiError::BearerRejected.into_response();
    };
    let services = &inside.services;
    let known = if services.is_run_token(&token) {
        services.authenticate_run_token(&token).await
    } else {
        services.authenticate_personal_token(&token).await
    };
    if let Err(error) = known {
        return match error {
            ServiceError::Unauthenticated => ApiError::BearerRejected,
            other => ApiError::Service(other),
        }
        .into_response();
    }
    request.headers_mut().remove(header::COOKIE);
    next.run(request).await
}

/// Whether the graph is among those that `grove share` says the other computer was given. They come by their names, and a
/// name changes with the graphs beside it, so it is asked each time. A graph without a name was given to nobody.
async fn is_given(limit: &GraphLimit, grove: &Path, graph: &Path) -> bool {
    #[derive(Deserialize)]
    struct Listed {
        name: String,
        root: PathBuf,
    }
    let mut command = tokio::process::Command::new(grove);
    let Ok(printed) = command.arg("graphs").stdin(Stdio::null()).output().await else {
        return false;
    };
    let listed: Vec<Listed> = serde_json::from_slice(&printed.stdout).unwrap_or_default();
    let Ok(real) = graph.canonicalize() else {
        return false;
    };
    let is_it = |one: &Listed| one.root.canonicalize().is_ok_and(|root| root == real);
    listed.iter().any(|one| limit.admits(&one.name) && is_it(one))
}

fn is_inside(authority: Option<&Authority>, headers: &HeaderMap, port: u16) -> bool {
    let host = headers.get(header::HOST).and_then(|host| host.to_str().ok());
    let is_own = |host: &str| host == format!("127.0.0.1:{port}") || host == format!("localhost:{port}");
    host.is_some_and(is_own)
        && authority.is_none_or(|authority| is_own(authority.as_str()))
        && !OF_A_PROXY.iter().any(|name| headers.contains_key(*name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn only_the_servers_own_address_asked_directly_is_inside() -> googletest::Result<()> {
        for (host, more, inside) in [
            (Some("127.0.0.1:4870"), None, true),
            (Some("localhost:4870"), None, true),
            (Some("127.0.0.1:4871"), None, false),
            (Some("tasks.example"), None, false),
            (Some("127.0.0.1:4870"), Some("x-forwarded-for"), false),
            (None, None, false),
        ] {
            let mut headers = HeaderMap::new();
            if let Some(host) = host {
                headers.insert(header::HOST, host.parse()?);
            }
            if let Some(more) = more {
                headers.insert(more, "10.0.0.1".parse()?);
            }
            expect_that!(is_inside(None, &headers, 4870), eq(inside), "{host:?} {more:?}");
        }
        Ok(())
    }
}
