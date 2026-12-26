//! Request extractors and middleware: session cookie, bearer token, CSRF header, timezone, `If-Match`, and
//! body/query/path wrappers whose rejections are problem responses.

use std::time::Duration;

use axum::extract::MatchedPath;
use axum::extract::{FromRequest, FromRequestParts, OptionalFromRequestParts, Request};
use axum::http::HeaderValue;
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use domain::device_name::DeviceName;
use domain::personal_token::PERSONAL_TOKEN_PREFIX;
use domain::run::{RunError, RunForbidden};
use domain::validation::Field;
use domain::worker::WORKER_TOKEN_PREFIX;
use domain::{RunId, ValidationError, Version};
use grove_local::session::cookies;
use jiff::tz::TimeZone;
use service::ServiceError;
use service::auth::{SessionToken, TokenSecret};
use service::{Principal, Sees};
use utoipa::IntoParams;

use crate::{ApiError, AppState};

/// The session cookie's name over plain HTTP.
pub(crate) const SESSION_COOKIE: &str = "heap_session";
pub(crate) const CSRF_HEADER: &str = "x-csrf-protection";
pub(crate) const TIME_ZONE_HEADER: &str = "time-zone";
/// The run an agent writes in, set by the CLI when `UPHEAP_RUN` is.
pub(crate) const RUN_HEADER: &str = "upheap-run";
/// The run whose review an agent writes in, set by the CLI when `UPHEAP_REVIEW` is.
pub(crate) const REVIEW_HEADER: &str = "upheap-review";

/// The agent a request names, with the rules of a device name: trimmed, and blank is none. One that no claim would
/// accept is `422 invalid_fields` on `agent`.
pub(crate) fn agent_name(raw: Option<&str>) -> Result<Option<DeviceName>, ServiceError> {
    raw.map(DeviceName::parse)
        .transpose()
        .map(Option::flatten)
        .map_err(|_| ServiceError::Invalid(ValidationError::FieldInvalid { field: Field::Agent }))
}

/// What a request made in a run (with the `Upheap-Run` header) may do besides read: the one place that says which
/// writes an agent has (architecture.md, Data model, Runs). A request is allowed when its method and route template
/// are listed here, and the service then checks the run and the item, and for the item's `PATCH`, which fields. Every
/// other write is refused with `run_forbidden`: replying to a question, sending and taking back, retrying, claiming
/// another run, heaps, teams and tags belong to the person. A run adds a task or a note, with a
/// context, to any heap the person can edit; one it makes from its own item (a split) may start blocked by another
/// it made. It closes its own item as became once something was made from it, or makes it a step of a task of the heap.
/// It makes a heap from its own item, with a context, and never edits a heap after: it suggests a change to the context or
/// the links of its item's heap and of those above, which the person accepts. It comments on its own item and on a few
/// others. It publishes documents and versions
/// of them, uploads their images, and comments on and replies in their threads, on its own item. It asks for the
/// person's new comments on its item.
///
/// Templates are those the routes are registered with, under `/api/v1`.
const RUN_ALLOWED_WRITES: &[(Method, &str)] = &[
    (Method::POST, "/teams/{team}/heaps"),
    (Method::POST, "/teams/{team}/heaps/{heap}/suggestions"),
    (Method::POST, "/teams/{team}/heaps/{heap}/items"),
    (Method::POST, "/teams/{team}/heaps/{heap}/items/{item}/became"),
    (Method::POST, "/teams/{team}/heaps/{heap}/items/{item}/to-step"),
    (Method::PATCH, "/teams/{team}/heaps/{heap}/items/{item}"),
    (Method::POST, "/teams/{team}/heaps/{heap}/items/{item}/steps"),
    (Method::PATCH, "/teams/{team}/heaps/{heap}/items/{item}/steps/{step}"),
    (Method::POST, "/teams/{team}/heaps/{heap}/items/{item}/questions"),
    (Method::POST, "/teams/{team}/heaps/{heap}/items/{item}/comments"),
    (Method::POST, "/teams/{team}/heaps/{heap}/items/{item}/documents"),
    (Method::POST, "/teams/{team}/heaps/{heap}/items/{item}/images"),
    (
        Method::POST,
        "/teams/{team}/heaps/{heap}/items/{item}/documents/{document}/comments",
    ),
    (
        Method::POST,
        "/teams/{team}/heaps/{heap}/items/{item}/documents/{document}/comments/{comment}/replies",
    ),
    (
        Method::POST,
        "/teams/{team}/heaps/{heap}/items/{item}/documents/{document}/versions",
    ),
    (Method::POST, "/work/runs/{run}/heartbeat"),
    (Method::POST, "/work/runs/{run}/new-comments"),
    (Method::POST, "/work/runs/{run}/reached"),
    (Method::POST, "/work/runs/{run}/hand-back"),
    (Method::POST, "/work/runs/{run}/watch"),
    (Method::POST, "/work/runs/{run}/finish"),
];

/// What a request made in a review (with the `Upheap-Review` header) may do besides read:
/// a review exists to add what it found, as items linked to the run that ended, and finishing it is the loop's own call, made without
/// the header. It also suggests changes to the heaps' contexts, which the person accepts. Anything more would let a pass that runs after the agent's run ended act in that run's name beyond
/// what it needs (architecture.md, Data model, Runs). The service checks the run and the grant.
const REVIEW_ALLOWED_WRITES: &[(Method, &str)] = &[
    (Method::POST, "/teams/{team}/heaps/{heap}/items"),
    (Method::POST, "/teams/{team}/heaps/{heap}/suggestions"),
];

/// What a run that a worker claimed may read: its list, as far as its reach goes, and nothing of the person's account,
/// their agents and tokens, or the histories, which tell of the heaps it doesn't see. What isn't listed is refused, a new
/// route too. Its writes are those of any run ([`RUN_ALLOWED_WRITES`]).
const WORKER_RUN_ALLOWED_READS: &[&str] = &[
    "/due-choices",
    "/me",
    "/me/items",
    "/me/items/closed",
    "/me/search",
    "/me/waiting",
    "/run",
    "/teams/{team}",
    "/teams/{team}/heaps/{heap}",
    "/teams/{team}/heaps/{heap}/items",
    "/teams/{team}/heaps/{heap}/items/closed",
    "/teams/{team}/heaps/{heap}/items/{item}",
    "/teams/{team}/heaps/{heap}/items/{item}/documents",
    "/teams/{team}/heaps/{heap}/items/{item}/documents/{document}",
    "/teams/{team}/heaps/{heap}/items/{item}/documents/{document}/comments",
    "/teams/{team}/heaps/{heap}/items/{item}/documents/{document}/diff",
    "/teams/{team}/heaps/{heap}/items/{item}/documents/{document}/versions/{version}/blocks/{key}",
    "/teams/{team}/heaps/{heap}/items/{item}/images/{sha}",
    "/teams/{team}/heaps/{heap}/suggestions",
    "/teams/{team}/heaps/{heap}/tags",
    "/teams/{team}/tags",
];

/// All that a worker's own token may ask: what the agent loop asks to choose, start and end its runs. An agent writes
/// with its run's token instead.
const WORKER_ALLOWED: &[(Method, &str)] = &[
    (Method::GET, "/worker"),
    (Method::PUT, "/worker"),
    (Method::DELETE, "/worker"),
    (Method::GET, "/me"),
    (Method::GET, "/teams/{team}/heaps/{heap}"),
    (Method::GET, "/teams/{team}/heaps/{heap}/items/{item}"),
    (Method::GET, "/teams/{team}/heaps/{heap}/suggestions"),
    (Method::GET, "/work/next"),
    (Method::GET, "/work/queue"),
    (Method::GET, "/work/watches"),
    (Method::POST, "/work/runs"),
    (Method::POST, "/work/runs/{run}/heartbeat"),
    (Method::POST, "/work/runs/{run}/finish"),
    (Method::POST, "/work/runs/{run}/review"),
    (Method::POST, "/work/runs/{run}/review/finish"),
    (Method::POST, "/work/watches/{turn}/fire"),
];

/// Refuses what the caller's token doesn't reach, when it is a worker's or that of a run a worker claimed.
fn check_worker(parts: &Parts, principal: Principal) -> Result<(), ApiError> {
    let reads = matches!(parts.method, Method::GET | Method::HEAD);
    let allowed = match principal.sees {
        Sees::Everything => true,
        Sees::Run(_) => !reads || route(parts).is_some_and(|route| WORKER_RUN_ALLOWED_READS.contains(&route)),
        Sees::Agent(_) => is_listed(parts, WORKER_ALLOWED),
    };
    if allowed {
        Ok(())
    } else {
        Err(ApiError::WorkerForbidden)
    }
}

/// The run ID the header `name` holds, when the request has it. One that isn't a run ID is `400`.
fn run_id_header(parts: &Parts, header: &str, name: &str) -> Result<Option<RunId>, ApiError> {
    let Some(value) = parts.headers.get(header) else {
        return Ok(None);
    };
    value
        .to_str()
        .ok()
        .and_then(|raw| uuid::Uuid::parse_str(raw.trim()).ok())
        .map(|id| Some(RunId::from_uuid(id)))
        .ok_or_else(|| ApiError::BadRequest {
            code: "invalid_header",
            detail: format!("{name} must be a run ID"),
        })
}

/// The template of the request's route, as it is registered under `/api/v1`.
fn route(parts: &Parts) -> Option<&str> {
    let path = parts.extensions.get::<MatchedPath>()?.as_str();
    Some(path.strip_prefix("/api/v1").unwrap_or(path))
}

/// Whether the request's method and route template are in `allowed`.
fn is_listed(parts: &Parts, allowed: &[(Method, &str)]) -> bool {
    route(parts).is_some_and(|route| {
        allowed
            .iter()
            .any(|(method, template)| *method == parts.method && *template == route)
    })
}

/// `principal` made in the run `Upheap-Run` names or the review `Upheap-Review` names, when the request has the
/// header. A header that isn't a run ID is `400`, on a read as on a write. A read in a run or a review is just a
/// read; a write must be one the header allows ([`RUN_ALLOWED_WRITES`], [`REVIEW_ALLOWED_WRITES`]), and with both
/// headers one both allow.
///
/// With `token_run`, the run of the run token the request carries, the request is in that run whatever its headers
/// say: a header naming another run is refused, and with `Upheap-Review` for its run the request is in the review and
/// not the run.
fn in_run(parts: &Parts, principal: Principal, token_run: Option<RunId>) -> Result<Principal, ApiError> {
    let mut run = run_id_header(parts, RUN_HEADER, "Upheap-Run")?;
    let review = run_id_header(parts, REVIEW_HEADER, "Upheap-Review")?;
    if let Some(token_run) = token_run {
        let other = |header: Option<RunId>| header.is_some_and(|id| id != token_run);
        if other(run) || other(review) {
            return Err(ApiError::Service(RunError::Forbidden(RunForbidden::Person).into()));
        }
        if review.is_none() {
            run = Some(token_run);
        }
    }
    if matches!(parts.method, Method::GET | Method::HEAD | Method::OPTIONS) {
        return Ok(principal);
    }
    let refused = (run.is_some() && !is_listed(parts, RUN_ALLOWED_WRITES))
        || (review.is_some() && !is_listed(parts, REVIEW_ALLOWED_WRITES));
    if refused {
        return Err(ApiError::Service(RunError::Forbidden(RunForbidden::Person).into()));
    }
    Ok(Principal {
        run,
        review,
        ..principal
    })
}

/// JSON body; a malformed body is a `400` problem.
#[derive(FromRequest)]
#[from_request(via(axum::Json), rejection(ApiError))]
pub(crate) struct ApiJson<T>(pub T);

/// Query string; a malformed query is a `400` problem.
#[derive(FromRequestParts)]
#[from_request(via(axum::extract::Query), rejection(ApiError))]
pub(crate) struct ApiQuery<T>(pub T);

/// Path parameters; a malformed ID is a `404` problem.
#[derive(FromRequestParts)]
#[from_request(via(axum::extract::Path), rejection(ApiError))]
pub(crate) struct ApiPath<T>(pub T);

/// The caller, from a bearer token or the session cookie. Records `user_id` on the request span.
///
/// A request whose `Authorization` header uses the `Bearer` scheme is authenticated by it alone, and any cookie is
/// ignored, even when the token is malformed or empty. That is what lets such requests skip the CSRF check
/// ([`require_csrf_header`]): a forged cross-site request can carry the victim's cookie but can't set this header, so
/// it either has no bearer header and needs the CSRF one, or has one and gets nothing from the cookie. Other schemes,
/// such as the `Basic` credentials a browser sends to a proxy with `auth_basic`, are ignored: the browser adds those
/// to cross-site requests too, so they prove nothing, and the cookie and the CSRF check apply as usual.
pub(crate) struct CurrentUser(pub Principal);

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let mut token_run = None;
        let principal = if has_bearer_scheme(&parts.headers) {
            let token = bearer_token(&parts.headers).ok_or(ApiError::BearerRejected)?;
            let authenticated = if state.services.is_run_token(&token) {
                // A run's own token: whatever the headers say, the request is in that run.
                let principal = state.services.authenticate_run_token(&token).await;
                token_run = principal.as_ref().ok().and_then(|principal| principal.run);
                principal
            } else if token.expose().starts_with(WORKER_TOKEN_PREFIX) {
                state.services.authenticate_worker_token(&token).await
            } else if token.expose().starts_with(PERSONAL_TOKEN_PREFIX) {
                state.services.authenticate_personal_token(&token).await
            } else {
                Err(ServiceError::Unauthenticated)
            };
            authenticated.map_err(|err| match err {
                ServiceError::Unauthenticated => ApiError::BearerRejected,
                other => ApiError::Service(other),
            })?
        } else {
            session_principal(parts, state).await?
        };
        tracing::Span::current().record("user_id", tracing::field::display(principal.user_id));
        check_worker(parts, principal)?;
        let principal = in_run(parts, principal, token_run)?;
        Ok(Self(principal))
    }
}

/// The caller from the session cookie alone, for what only the user in their browser may do: making and revoking
/// personal tokens, and joining a team. A request with a bearer token is refused, so a client holding a token can't
/// make itself more access, and so the request can't have skipped the CSRF check.
pub(crate) struct SessionUser(pub Principal, pub SessionToken);

impl FromRequestParts<AppState> for SessionUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        if has_bearer_scheme(&parts.headers) {
            return Err(ServiceError::Unauthenticated.into());
        }
        let session = session_token(&parts.headers).ok_or(ServiceError::Unauthenticated)?;
        let principal = state.services.authenticate_session(&session).await?;
        tracing::Span::current().record("user_id", tracing::field::display(principal.user_id));
        Ok(Self(principal, session))
    }
}

async fn session_principal(parts: &Parts, state: &AppState) -> Result<Principal, ApiError> {
    let token = session_token(&parts.headers).ok_or(ServiceError::Unauthenticated)?;
    Ok(state.services.authenticate_session(&token).await?)
}

/// Whether the `Authorization` header uses the `Bearer` scheme (RFC 6750 §2.1), compared ignoring case, whatever
/// follows it. The one test of "is this a bearer request", for authentication and the CSRF check alike.
fn has_bearer_scheme(headers: &HeaderMap) -> bool {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(' ').next())
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("bearer"))
}

/// The token from an `Authorization: Bearer <token>` header, or nothing when the header doesn't hold one: another
/// scheme, or `Bearer` with no token or a malformed one.
fn bearer_token(headers: &HeaderMap) -> Option<TokenSecret> {
    if !has_bearer_scheme(headers) {
        return None;
    }
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (_, token) = value.split_once(' ')?;
    let token = token.trim();
    let valid = !token.is_empty() && !token.contains(' ');
    valid.then(|| TokenSecret::from_client(token.to_owned()))
}

/// The session token from the `Cookie` header, if there is one.
pub(crate) fn session_token(headers: &HeaderMap) -> Option<SessionToken> {
    cookies(headers, SESSION_COOKIE)
        .next()
        .map(|value| SessionToken::from_client(value.to_owned()))
}

/// A `Set-Cookie` value that stores `token` as the session cookie, for `max_age`. It isn't `Secure`, as the server is
/// reached over plain HTTP, on this computer alone.
pub fn session_cookie(token: &SessionToken, max_age: Duration) -> Option<HeaderValue> {
    HeaderValue::from_str(&format!(
        "{SESSION_COOKIE}={}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}",
        token.expose(),
        max_age.as_secs()
    ))
    .ok()
}

/// The `Set-Cookie` value that removes the session cookie.
pub(crate) const CLEAR_SESSION_COOKIE: HeaderValue =
    HeaderValue::from_static("heap_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0");

/// The `Time-Zone` request header, documented once.
#[derive(IntoParams)]
#[into_params(parameter_in = Header)]
#[allow(dead_code)] // Only read by utoipa to document the header; `ClientTimeZone` reads the value.
pub(crate) struct TimeZoneHeader {
    /// The device's IANA timezone, for example `Europe/Berlin`. Labels and dates use it. Defaults to UTC.
    #[param(rename = "Time-Zone")]
    time_zone: Option<String>,
}

/// The client's IANA timezone from the `Time-Zone` header. UTC when the header is missing.
pub(crate) struct ClientTimeZone(pub TimeZone);

impl<S: Send + Sync> FromRequestParts<S> for ClientTimeZone {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let Some(value) = parts.headers.get(TIME_ZONE_HEADER) else {
            return Ok(Self(TimeZone::UTC));
        };
        let invalid = || ApiError::BadRequest {
            code: "invalid_time_zone",
            detail: "Time-Zone must be an IANA timezone name such as Europe/Berlin".to_owned(),
        };
        let name = value.to_str().map_err(|_| invalid())?;
        TimeZone::get(name).map(Self).map_err(|_| invalid())
    }
}

/// The expected version from `If-Match`, as `"3"` or `3`. Missing is a `428` problem.
pub(crate) struct IfMatch(pub Version);

impl<S: Send + Sync> FromRequestParts<S> for IfMatch {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let value = parts.headers.get(header::IF_MATCH).ok_or(ApiError::VersionRequired)?;
        let raw = value
            .to_str()
            .unwrap_or_default()
            .trim()
            .trim_start_matches("W/")
            .trim_matches('"');
        raw.parse::<u32>()
            .ok()
            .filter(|v| *v >= 1)
            .map(|v| Self(Version::new(v)))
            .ok_or(ApiError::BadRequest {
                code: "invalid_if_match",
                detail: "If-Match must hold the version being edited, for example \"3\"".to_owned(),
            })
    }
}

/// An `If-Match` that only some uses of a request need.
impl<S: Send + Sync> OptionalFromRequestParts<S> for IfMatch {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Option<Self>, Self::Rejection> {
        if !parts.headers.contains_key(header::IF_MATCH) {
            return Ok(None);
        }
        <Self as FromRequestParts<S>>::from_request_parts(parts, state)
            .await
            .map(Some)
    }
}

/// Refuses state-changing requests that lack the CSRF header.
///
/// Browsers only let same-origin scripts set custom headers (cross-origin ones need a CORS preflight, which
/// this server never approves), so the header proves the request came from the app. Together with
/// `SameSite=Lax` cookies this blocks cross-site request forgery.
///
/// Requests with a bearer token don't need it: they are authenticated by the token and never by a cookie
/// ([`CurrentUser`]), and a cross-site page can't set that header either. CSRF is a cookie problem. Other
/// `Authorization` schemes don't exempt a request, as a browser may add them to cross-site requests itself.
pub(crate) async fn require_csrf_header(request: Request, next: Next) -> Response {
    let safe = matches!(*request.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    let exempt = safe || has_bearer_scheme(request.headers());
    if !exempt && !request.headers().contains_key(CSRF_HEADER) {
        return ApiError::CsrfHeaderMissing.into_response();
    }
    next.run(request).await
}
