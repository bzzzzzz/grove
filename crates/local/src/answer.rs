//! The answers of a server that aren't its app's: a refusal as `{code, message}`, and a plain page that says one thing.
//! Neither is kept by a browser.

use crate::session::Refusal;
use axum::Json;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use serde_json::json;

/// Why a request isn't answered.
#[derive(Debug)]
pub struct Refused {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
}

impl Refused {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Refused {
        Refused {
            status,
            code,
            message: message.into(),
        }
    }

    pub fn missing(message: impl Into<String>) -> Refused {
        Refused::new(StatusCode::NOT_FOUND, "not_found", message)
    }
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        let said = json!({"code": self.code, "message": self.message});
        (self.status, [(header::CACHE_CONTROL, "no-store")], Json(said)).into_response()
    }
}

impl From<Refusal> for Refused {
    fn from(refusal: Refusal) -> Refused {
        let (status, code) = match refusal {
            Refusal::SignedOut => (StatusCode::UNAUTHORIZED, "signed_out"),
            Refusal::NoCsrfHeader => (StatusCode::FORBIDDEN, "forbidden"),
        };
        Refused::new(status, code, refusal.to_string())
    }
}

/// A page titled `title` with one paragraph, which is HTML. `policy` is its Content-Security-Policy, if it has one.
pub fn plain_page(status: StatusCode, title: &str, paragraph: &str, policy: Option<&str>) -> Response {
    let page = Html(format!("<!doctype html><title>{title}</title><p>{paragraph}"));
    let headers = [
        (header::CACHE_CONTROL, "no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
    ];
    let mut answer = (status, headers, page).into_response();
    if let Some(policy) = policy.and_then(|policy| HeaderValue::from_str(policy).ok()) {
        answer.headers_mut().insert(header::CONTENT_SECURITY_POLICY, policy);
    }
    answer
}

/// Has no browser guess what an answer is, nor keep one that doesn't say how long it may be kept.
pub fn guard_headers(headers: &mut HeaderMap) {
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn a_plain_page_has_its_policy_and_is_kept_nowhere() {
        let answer = plain_page(StatusCode::UNAUTHORIZED, "Grove", "Hello", Some("default-src 'none'"));

        expect_eq!(answer.status(), StatusCode::UNAUTHORIZED);
        expect_eq!(answer.headers()["content-security-policy"], "default-src 'none'");
        expect_eq!(answer.headers()["cache-control"], "no-store");
        expect_eq!(answer.headers()["referrer-policy"], "no-referrer");
        expect_false!(
            plain_page(StatusCode::FORBIDDEN, "Grove", "Hello", None)
                .headers()
                .contains_key("content-security-policy")
        );
    }

    #[gtest]
    fn an_answer_that_says_how_long_it_is_kept_goes_on_saying_so() {
        let mut headers = HeaderMap::new();
        guard_headers(&mut headers);
        expect_eq!(headers["cache-control"], "no-store");

        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("max-age=60"));
        guard_headers(&mut headers);
        expect_eq!(headers["cache-control"], "max-age=60");
        expect_eq!(headers["x-content-type-options"], "nosniff");
    }
}
