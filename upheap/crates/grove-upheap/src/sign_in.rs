//! The one-time link that opens the web app signed in. `grove upheap url` asks for a code with the owner's token, and
//! the browser spends it (`grove_local::sign_in`).

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use domain::UserId;
use grove_local::sign_in::{Codes, land, refused};
use grove_pages::app_path::AppPath;
use serde::{Deserialize, Serialize};
use service::auth::TokenSecret;
use service::{ServiceError, Services};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What the codes are asked for at, and spent at.
pub const ASK_PATH: &str = "/api/v1/local/sign-in-codes";
pub const SPEND_PATH: &str = "/local/sign-in";

#[derive(Clone)]
struct Shared {
    services: Services,
    /// How long a session is good for.
    good_for: Duration,
    /// Each for the owner, and the page to land on.
    codes: Arc<Codes<(UserId, AppPath)>>,
}

/// The two routes, to be merged with the API's.
pub fn routes(services: Services, good_for: Duration) -> Router {
    let state = Shared {
        services,
        good_for,
        codes: Arc::default(),
    };
    Router::new()
        .route(ASK_PATH, post(ask))
        .route(SPEND_PATH, get(spend))
        .with_state(state)
}

/// What a code may be asked for with. No body, or `null`, asks for the first page.
#[derive(Default, Serialize, Deserialize)]
pub struct Ask {
    pub path: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Made {
    pub code: String,
}

/// Makes a code for the owner whose token is the request's bearer token, and the page it is to land on. The page is kept
/// with the code, not named in the link, and is checked here whatever the command that asks has checked, so a link leads
/// nowhere but to the app.
async fn ask(State(state): State<Shared>, headers: HeaderMap, body: Option<Json<Option<Ask>>>) -> Response {
    let Some(secret) = bearer(&headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    match state.services.authenticate_personal_token(&secret).await {
        Ok(principal) => {
            let path = body.and_then(|Json(ask)| ask).unwrap_or_default().path;
            let path = match path.as_deref().map(str::parse::<AppPath>).transpose() {
                Ok(path) => path.unwrap_or_default(),
                Err(error) => return (StatusCode::UNPROCESSABLE_ENTITY, error.to_string()).into_response(),
            };
            let code = state.codes.make((principal.user_id, path), Instant::now());
            ([(header::CACHE_CONTROL, "no-store")], Json(Made { code })).into_response()
        }
        Err(ServiceError::Unauthenticated | ServiceError::TokenRevoked | ServiceError::TokenExpired) => {
            StatusCode::UNAUTHORIZED.into_response()
        }
        Err(error) => {
            tracing::error!(%error, "can't check the token that asked for a sign-in code");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

pub fn bearer(headers: &HeaderMap) -> Option<TokenSecret> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then(|| TokenSecret::from_client(token.trim().to_owned()))
}

#[derive(Deserialize)]
struct Spent {
    #[serde(default)]
    code: String,
}

/// Spends a code: starts a session for its user, sets the cookie and goes to the page it was asked for.
async fn spend(State(state): State<Shared>, Query(spent): Query<Spent>) -> Response {
    let Some((user, path)) = state.codes.spend(&spent.code, Instant::now()) else {
        return refused("Upheap", "grove upheap open");
    };
    let grant = match state.services.start_session(user).await {
        Ok(grant) => grant,
        Err(error) => {
            tracing::error!(%error, "can't start a session for a sign-in code");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    let Some(cookie) = api::session_cookie(&grant.token, state.good_for) else {
        tracing::error!("the session token is not a cookie value");
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    land(cookie, &path)
}
