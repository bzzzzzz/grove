//! Workers: how one asks to be let in and is, the tokens for the environment of one, and what a worker asks about itself.

use api_types::me::PersonalTokenExpiryDto;
use api_types::workers::{
    OwnRunDto, WaitingWorkerDto, WorkerAskedDto, WorkerDto, WorkerJoinDto, WorkerJoinWaitDto, WorkerJoinedDto,
    WorkerReportDto, WorkerTokenExpiriesDto, WorkerTokenMadeDto, WorkerTokenMakeDto,
};
use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use domain::ValidationError;
use domain::device_name::DeviceName;
use domain::due::{describe_date, describe_moments_ago};
use domain::validation::Field;
use domain::worker::{ENVIRONMENT_EXPIRIES, WorkerCode, WorkerEnd};
use grove_local::devices::DEVICE_HEADER;
use jiff::tz::TimeZone;
use service::ServiceError;
use service::auth::TokenSecret;
use service::workers::Joining;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::dto::to_item_heap_dto;
use crate::error::Problem;
use crate::extract::{ApiJson, ApiPath, ClientTimeZone, CurrentUser, SessionUser, TimeZoneHeader};
use crate::{ApiError, AppState};

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(join))
        .routes(routes!(wait_to_join))
        .routes(routes!(show_waiting))
        .routes(routes!(let_in))
        .routes(routes!(list_expiries, make_token))
        .routes(routes!(sign_worker_out))
        .routes(routes!(get_worker, report, leave))
        .routes(routes!(get_run))
}

/// Longer than any version of `upheap`.
const VERSION_MAX_CHARS: usize = 32;

fn parse_name(raw: &str) -> Result<DeviceName, ServiceError> {
    DeviceName::parse(raw)
        .map_err(|_| ServiceError::Invalid(ValidationError::FieldInvalid { field: Field::Name }))?
        .ok_or(ServiceError::Invalid(ValidationError::Empty { field: Field::Name }))
}

/// What a worker calls its version, when it reads like one: it is shown to the person.
fn known_version(raw: Option<String>) -> Option<String> {
    raw.filter(|raw| {
        !raw.is_empty()
            && raw.len() <= VERSION_MAX_CHARS
            && raw
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))
    })
}

/// A code nobody waits with is `404`, as is what is no code.
fn parse_code(raw: &str) -> Result<WorkerCode, ServiceError> {
    WorkerCode::parse(raw).ok_or(ServiceError::NotFound)
}

/// Asks to let a worker in: gives a code for the person and a secret to ask with. Needs no sign-in, and lets nobody in:
/// the person has to bring the code. At most five workers wait at a time, for ten minutes each.
#[utoipa::path(post, path = "/workers/join", tag = "workers", request_body = WorkerJoinDto,
    responses(
        (status = 201, body = WorkerAskedDto),
        (status = 403, description = "`csrf_header_missing`", body = Problem),
        (status = 422, description = "`field_empty` or `invalid_fields` (`field` `name`)", body = Problem),
        (status = 503, description = "`busy`: five workers wait already; `Retry-After` says when to try again", body = Problem),
    ))]
async fn join(
    State(state): State<AppState>,
    ApiJson(body): ApiJson<WorkerJoinDto>,
) -> Result<(StatusCode, Json<WorkerAskedDto>), ApiError> {
    let name = parse_name(&body.name)?;
    let asked = state.services.ask_to_join(name, known_version(body.version))?;
    Ok((
        StatusCode::CREATED,
        Json(WorkerAskedDto {
            code: asked.code.as_str().to_owned(),
            secret: asked.secret.expose().to_owned(),
            ends_at: asked.ends_at.as_millis(),
        }),
    ))
}

/// Whether the worker was let in: then its token, for a few minutes. Needs only the secret. A worker asks every few seconds.
#[utoipa::path(post, path = "/workers/join/wait", tag = "workers", request_body = WorkerJoinWaitDto,
    responses(
        (status = 200, body = WorkerJoinedDto),
        (status = 403, description = "`csrf_header_missing`", body = Problem),
        (status = 404, description = "The code is too old, or the token was given already: ask to join again", body = Problem),
    ))]
async fn wait_to_join(
    State(state): State<AppState>,
    ApiJson(body): ApiJson<WorkerJoinWaitDto>,
) -> Result<Json<WorkerJoinedDto>, ApiError> {
    let token = match state.services.wait_to_join(&TokenSecret::from_client(body.secret))? {
        Joining::Waiting => None,
        Joining::LetIn(token) => Some(token.expose().to_owned()),
    };
    Ok(Json(WorkerJoinedDto { token }))
}

/// The worker that shows this code, before it is let in. Who else waits is never listed. Takes the session cookie only.
#[utoipa::path(get, path = "/workers/waiting/{code}", tag = "workers", security(("session" = [])),
    params(("code" = String, Path, description = "The code the worker shows, in any case, with or without its dash"), TimeZoneHeader),
    responses(
        (status = 200, body = WaitingWorkerDto),
        (status = 401, description = "`unauthenticated`", body = Problem),
        (status = 404, description = "No worker waits with this code", body = Problem),
    ))]
async fn show_waiting(
    State(state): State<AppState>,
    SessionUser(principal, _): SessionUser,
    ApiPath(code): ApiPath<String>,
) -> Result<Json<WaitingWorkerDto>, ApiError> {
    let waiting = state
        .services
        .show_waiting_worker(principal, &parse_code(&code)?)
        .await?;
    Ok(Json(WaitingWorkerDto {
        name: waiting.name,
        asked_label: describe_moments_ago(waiting.asked_at, state.services.now(), &TimeZone::UTC),
        heaps: waiting
            .heaps
            .heaps
            .iter()
            .map(|(heap, team)| to_item_heap_dto(heap, team))
            .collect(),
        reaches_everything: waiting.heaps.reaches_everything,
        replaces: waiting.replaces,
    }))
}

/// Lets in the worker that shows this code, under your agent of its name, which is made when there is none. A worker of
/// that name is signed out. One let in on another device is out once that device is. Takes the session cookie only.
#[utoipa::path(post, path = "/workers/waiting/{code}/let-in", tag = "workers", security(("session" = [])),
    params(("code" = String, Path, description = "The code the worker shows, in any case, with or without its dash")),
    responses(
        (status = 204, description = "Let in"),
        (status = 401, description = "`unauthenticated`", body = Problem),
        (status = 403, description = "`csrf_header_missing`", body = Problem),
        (status = 404, description = "No worker waits with this code", body = Problem),
        (status = 409, description = "`too_many_agents`: its name is new and you have 50", body = Problem),
    ))]
async fn let_in(
    State(state): State<AppState>,
    SessionUser(principal, _): SessionUser,
    ApiPath(code): ApiPath<String>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let device = headers.get(DEVICE_HEADER).and_then(|device| device.to_str().ok());
    state
        .services
        .let_worker_in(principal, &parse_code(&code)?, device.map(str::to_owned))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// How long a token for a worker's environment may last. Takes the session cookie only.
#[utoipa::path(get, path = "/me/worker-tokens", tag = "workers", security(("session" = [])),
    responses(
        (status = 200, body = WorkerTokenExpiriesDto),
        (status = 401, description = "`unauthenticated`", body = Problem),
    ))]
async fn list_expiries(SessionUser(_, _): SessionUser) -> Json<WorkerTokenExpiriesDto> {
    Json(WorkerTokenExpiriesDto {
        expiries: ENVIRONMENT_EXPIRIES
            .iter()
            .copied()
            .map(PersonalTokenExpiryDto::from)
            .collect(),
    })
}

/// Makes a token for the environment of a worker that has to start with nobody there. It does only what an agent loop
/// does, and always ends. A worker of that name is signed out. Takes the session cookie only.
#[utoipa::path(post, path = "/me/worker-tokens", tag = "workers", security(("session" = [])), params(TimeZoneHeader),
    request_body = WorkerTokenMakeDto,
    responses(
        (status = 201, body = WorkerTokenMadeDto),
        (status = 401, description = "`unauthenticated`: no session cookie, or the request carried a bearer token", body = Problem),
        (status = 403, description = "`csrf_header_missing`", body = Problem),
        (status = 409, description = "`too_many_agents`: the name is new and you have 50", body = Problem),
        (status = 422, description = "`field_empty` or `invalid_fields` (`field` `name` or `expires_in`)", body = Problem),
    ))]
async fn make_token(
    State(state): State<AppState>,
    SessionUser(principal, _): SessionUser,
    ClientTimeZone(tz): ClientTimeZone,
    ApiJson(body): ApiJson<WorkerTokenMakeDto>,
) -> Result<(StatusCode, Json<WorkerTokenMadeDto>), ApiError> {
    let name = parse_name(&body.name)?;
    let expiry = body.expires_in.into();
    if !ENVIRONMENT_EXPIRIES.contains(&expiry) {
        let field = Field::ExpiresIn;
        return Err(ServiceError::Invalid(ValidationError::FieldInvalid { field }).into());
    }
    let made = state.services.make_worker_token(principal, &name, expiry).await?;
    let ends_at = match made.worker.end {
        WorkerEnd::At(end) => end,
        WorkerEnd::WhenIdle => made.worker.made_at,
    };
    Ok((
        StatusCode::CREATED,
        Json(WorkerTokenMadeDto {
            name: made.worker.name,
            secret: made.secret.expose().to_owned(),
            expires_label: describe_date(ends_at, state.services.now(), &tz),
        }),
    ))
}

/// Signs out the worker that is let in under this agent's name: its token, and those of its runs, stop working at once.
/// The agent and its heaps stay. Succeeds when no worker is.
#[utoipa::path(delete, path = "/me/agents/{agent}/worker", tag = "workers", security(("session" = [])),
    params(("agent" = String, Path, description = "The agent's name, percent-encoded")),
    responses(
        (status = 204, description = "Signed out, or none was let in"),
        (status = 401, description = "`unauthenticated`", body = Problem),
        (status = 403, description = "`csrf_header_missing`", body = Problem),
    ))]
async fn sign_worker_out(
    State(state): State<AppState>,
    CurrentUser(principal): CurrentUser,
    ApiPath(name): ApiPath<String>,
) -> StatusCode {
    state.services.sign_worker_out(principal, &name);
    StatusCode::NO_CONTENT
}

/// The worker whose token the request carries. `404` for any other caller.
#[utoipa::path(get, path = "/worker", tag = "workers", security(("session" = [])),
    responses(
        (status = 200, body = WorkerDto),
        (status = 401, description = "`unauthenticated`", body = Problem),
        (status = 404, description = "The caller isn't a worker", body = Problem),
    ))]
async fn get_worker(
    State(state): State<AppState>,
    CurrentUser(principal): CurrentUser,
) -> Result<Json<WorkerDto>, ApiError> {
    let worker = state.services.own_worker(principal)?;
    let heaps = state.services.own_worker_heaps(principal).await?;
    Ok(Json(WorkerDto {
        name: worker.name,
        heaps: heaps
            .heaps
            .iter()
            .map(|(heap, team)| to_item_heap_dto(heap, team))
            .collect(),
        expires_at: match worker.end {
            WorkerEnd::At(end) => Some(end.as_millis()),
            WorkerEnd::WhenIdle => None,
        },
    }))
}

/// Says which version of `upheap` the worker runs, and which sign-ins its machine lost. `404` for any other caller.
#[utoipa::path(put, path = "/worker", tag = "workers", security(("session" = [])), request_body = WorkerReportDto,
    responses(
        (status = 204, description = "Kept"),
        (status = 401, description = "`unauthenticated`", body = Problem),
        (status = 404, description = "The caller isn't a worker", body = Problem),
    ))]
async fn report(
    State(state): State<AppState>,
    CurrentUser(principal): CurrentUser,
    ApiJson(body): ApiJson<WorkerReportDto>,
) -> Result<StatusCode, ApiError> {
    let signed_out_of = body.signed_out_of.into_iter().map(Into::into).collect();
    state
        .services
        .report_worker(principal, known_version(body.version), signed_out_of)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Signs the worker itself out, as it stops: its token stops working. `404` for any other caller.
#[utoipa::path(delete, path = "/worker", tag = "workers", security(("session" = [])),
    responses(
        (status = 204, description = "Signed out"),
        (status = 401, description = "`unauthenticated`", body = Problem),
        (status = 404, description = "The caller isn't a worker", body = Problem),
    ))]
async fn leave(State(state): State<AppState>, CurrentUser(principal): CurrentUser) -> Result<StatusCode, ApiError> {
    let worker = state.services.own_worker(principal)?;
    state.services.sign_worker_out(principal, &worker.name);
    Ok(StatusCode::NO_CONTENT)
}

/// The run whose token the request carries: whether it still lets the agent in, for a server that opens something else to
/// runs. `404` for a caller with another credential.
#[utoipa::path(get, path = "/run", tag = "workers", security(("session" = [])),
    responses(
        (status = 200, body = OwnRunDto),
        (status = 401, description = "`unauthenticated`: the run is over", body = Problem),
        (status = 404, description = "The caller isn't a run", body = Problem),
    ))]
async fn get_run(CurrentUser(principal): CurrentUser) -> Result<Json<OwnRunDto>, ApiError> {
    // A read has the run only by its token: the header that names one says nothing here.
    let run = principal.run.ok_or(ServiceError::NotFound)?;
    Ok(Json(OwnRunDto { id: *run.as_uuid() }))
}
