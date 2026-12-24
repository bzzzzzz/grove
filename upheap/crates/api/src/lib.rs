//! The HTTP API of Upheap, served under `/api/v1`, plus the health probes.
//!
//! The request and response types are in `api_types`, which clients share. Handlers translate HTTP to use-case
//! calls and back; they never check permissions or compute anything about items themselves. Errors become
//! `application/problem+json` in one place, [`error::ApiError`].

mod audit;
mod auth;
mod comments;
mod documents;
mod dto;
mod due_choices;
mod error;
mod extract;
mod health;
mod heaps;
mod items;
mod me;
mod paths;
mod questions;
mod request_id;
mod steps;
mod tags;
mod teams;
mod turns;
mod work;

use std::time::Duration;

use api_types::list_view::{BlockedLayoutDto, ChildrenModeDto, RemindersModeDto, SortDto, StateModeDto};
use api_types::turns::AgentStateDto;
use axum::Router;
use axum::extract::{MatchedPath, Request};
use axum::middleware;
use service::Services;
use tower::ServiceBuilder;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;
use utoipa::OpenApi;
use utoipa::openapi::security::{ApiKey, ApiKeyValue, SecurityScheme};
use utoipa_axum::router::OpenApiRouter;

pub use error::ApiError;
pub use extract::session_cookie;

/// Everything handlers need. Cheap to clone.
#[derive(Clone)]
pub struct AppState {
    pub services: Services,
    /// How signing in sets the session cookie. The caller is found from that cookie, or from a personal or run token
    /// in an `Authorization: Bearer` header.
    pub cookies: CookieSettings,
}

/// How the session cookie is issued.
#[derive(Clone, Debug)]
pub struct CookieSettings {
    /// Adds the `Secure` attribute and the `__Host-` prefix to the names. On unless the server is reached over plain
    /// HTTP.
    pub secure: bool,
    /// Lifetime of the cookie; matches the session lifetime.
    pub max_age: Duration,
}

#[derive(OpenApi)]
#[openapi(
    info(title = "Upheap API", description = "A todo list that ranks itself."),
    modifiers(&SessionCookieScheme),
    // Only used in query parameters, which don't register their schemas.
    components(schemas(
        StateModeDto,
        BlockedLayoutDto,
        RemindersModeDto,
        ChildrenModeDto,
        SortDto,
        AgentStateDto
    )),
    tags(
        (name = "auth", description = "Signing out"),
        (name = "me", description = "The signed-in user"),
        (name = "items", description = "Items and the ranked list"),
        (name = "tags", description = "A heap's tags and a team's"),
        (name = "teams", description = "Teams"),
        (name = "heaps", description = "Creating, renaming and archiving heaps"),
        (name = "audit", description = "The history of a heap or a team"),
        (name = "work", description = "The agent's queue and its runs. An agent writes inside a run by sending the run's ID in an `Upheap-Run` header: it may then set an item's context, make it a task, start it, change its steps, ask questions and add comments, on the run's own item only. Every other write is refused, with a code that starts with `run_`."),
    )
)]
struct ApiDoc;

struct SessionCookieScheme;

impl utoipa::Modify for SessionCookieScheme {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "session",
            SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::with_description(
                extract::SESSION_COOKIE,
                "Named `__Host-heap_session` when the server is reached over HTTPS.",
            ))),
        );
    }
}

/// Routes that take `SessionUser`, the cookie only: the bearer scheme is not added to them. `the_bearer_scheme_is_offered_exactly_where_a_token_is_taken` in the access control
/// tests fails when this list and the handlers disagree.
const SESSION_ONLY_PATHS: &[&str] = &["/api/v1/me/personal-tokens", "/api/v1/me/personal-tokens/{id}"];

/// Declares the bearer scheme, and offers it beside the session cookie wherever an operation takes the cookie,
/// since [`extract::CurrentUser`] takes either. The paths in [`SESSION_ONLY_PATHS`] are left as they say. Run on the finished
/// document, as the paths come from the routers.
fn add_bearer_scheme(openapi: &mut utoipa::openapi::OpenApi) {
    use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityRequirement};
    let components = openapi.components.get_or_insert_with(Default::default);
    components.add_security_scheme(
        "bearer",
        SecurityScheme::Http(HttpBuilder::new().scheme(HttpAuthScheme::Bearer).build()),
    );
    let session = SecurityRequirement::new("session", Vec::<String>::new());
    let bearer = SecurityRequirement::new("bearer", Vec::<String>::new());
    for (path, item) in &mut openapi.paths.paths {
        if SESSION_ONLY_PATHS.contains(&path.as_str()) {
            continue;
        }
        let operations = [
            &mut item.get,
            &mut item.put,
            &mut item.post,
            &mut item.delete,
            &mut item.patch,
        ];
        for operation in operations.into_iter().flatten() {
            if let Some(security) = &mut operation.security
                && security.contains(&session)
            {
                security.push(bearer.clone());
            }
        }
    }
}

fn api_router() -> OpenApiRouter<AppState> {
    let v1 = OpenApiRouter::new();
    let v1 = v1
        .merge(auth::routes())
        .merge(me::personal_tokens::routes())
        .merge(me::history::routes());
    let v1 = v1.merge(turns::routes()).merge(work::routes());
    let v1 = v1
        .merge(me::routes())
        .merge(due_choices::routes())
        .merge(items::routes())
        .merge(questions::routes())
        .merge(comments::routes())
        .merge(documents::routes())
        .merge(steps::routes())
        .merge(tags::routes())
        .merge(teams::routes())
        .merge(heaps::routes())
        .merge(audit::routes())
        .fallback(error::not_found)
        .layer(middleware::from_fn(extract::require_csrf_header));
    OpenApiRouter::with_openapi(ApiDoc::openapi()).nest("/api/v1", v1)
}

/// The OpenAPI document for the API. The checked-in `openapi.json` is generated from this.
pub fn openapi() -> utoipa::openapi::OpenApi {
    split_api_router().1
}

fn split_api_router() -> (Router<AppState>, utoipa::openapi::OpenApi) {
    let (api, mut spec) = api_router().split_for_parts();
    add_bearer_scheme(&mut spec);
    (api, spec)
}

/// The API and health routes with request IDs, tracing and the request timeout applied. Every response gets `nosniff`,
/// and `no-store` unless the handler set a `Cache-Control`.
pub fn router(state: AppState) -> Router {
    let (api, spec) = split_api_router();
    let spec_json = serde_json::to_string(&spec).unwrap_or_default();
    let observed = ServiceBuilder::new()
        .layer(SetResponseHeaderLayer::overriding(
            axum::http::header::X_CONTENT_TYPE_OPTIONS,
            axum::http::HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            axum::http::header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("no-store"),
        ))
        .layer(middleware::map_request(request_id::drop_foreign_request_id))
        .layer(SetRequestIdLayer::x_request_id(MakeRequestUuid))
        .layer(TraceLayer::new_for_http().make_span_with(|request: &Request| {
            let route = request.extensions().get::<MatchedPath>().map_or(request.uri().path(), MatchedPath::as_str);
            let request_id = request.headers().get("x-request-id").and_then(|v| v.to_str().ok()).unwrap_or_default();
            tracing::info_span!("request", method = %request.method(), route, request_id, user_id = tracing::field::Empty)
        }))
        .layer(PropagateRequestIdLayer::x_request_id())
        .layer(middleware::from_fn(request_id::scope_request_id))
        .layer(TimeoutLayer::with_status_code(axum::http::StatusCode::REQUEST_TIMEOUT, std::time::Duration::from_secs(30)));

    Router::new()
        .merge(api)
        .route(
            "/api/v1/openapi.json",
            axum::routing::get(
                move || async move { ([(axum::http::header::CONTENT_TYPE, "application/json")], spec_json) },
            ),
        )
        .merge(health::routes())
        .with_state(state)
        .layer(observed)
}
