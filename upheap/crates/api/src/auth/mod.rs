//! Sign-out. Sessions are carried in an `HttpOnly` cookie; one starts with a one-time code (`grove upheap open`).

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::extract::{clear_session_cookie, session_token};
use crate::{ApiError, AppState};

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(sign_out))
}

/// Ends the current session. Succeeds when there is none.
///
/// Only the session cookie is ended. A bearer token is left alone, and the answer is still `204`.
#[utoipa::path(post, path = "/auth/logout", tag = "auth",
    responses((status = 204, description = "Signed out")))]
async fn sign_out(State(state): State<AppState>, headers: HeaderMap) -> Result<Response, ApiError> {
    let cookies = &state.cookies;
    if let Some(token) = session_token(&headers, cookies) {
        state.services.sign_out(&token).await?;
    }
    let mut response = StatusCode::NO_CONTENT.into_response();
    response
        .headers_mut()
        .append(header::SET_COOKIE, clear_session_cookie(cookies));
    Ok(response)
}
