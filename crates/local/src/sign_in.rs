//! The one-time link that opens a web app signed in. The extension's command asks its server for a code, and the
//! browser spends it: the web app has no password to sign in with.

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use grove_pages::app_path::AppPath;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long a code can be spent after it is made.
const GOOD_FOR: Duration = Duration::from_secs(60);

/// The codes made and not yet spent, each with what it stands for, in memory: a restart ends them.
pub struct Codes<T> {
    made: Mutex<HashMap<String, (T, Instant)>>,
}

impl<T> Default for Codes<T> {
    fn default() -> Codes<T> {
        Codes { made: Mutex::default() }
    }
}

impl<T> Codes<T> {
    /// A new code for `what`, good for a minute from `now`. The codes that are no longer good are forgotten.
    pub fn make(&self, what: T, now: Instant) -> String {
        let code = crate::random_secret();
        let mut made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        made.retain(|_, (_, till)| *till > now);
        made.insert(code.clone(), (what, now + GOOD_FOR));
        code
    }

    /// What `code` was made for, if it is still good. A code is spent by being tried, whether it was good or not.
    pub fn spend(&self, code: &str, now: Instant) -> Option<T> {
        let mut made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        let (what, till) = made.remove(code)?;
        (till > now).then_some(what)
    }
}

/// The answer to a code that was good: sets the session's `cookie` and goes to `path`. The code is in this page's
/// address: nothing is kept of it.
pub fn land(cookie: HeaderValue, path: &AppPath) -> Response {
    // An `AppPath` is always a header's value.
    let location = HeaderValue::from_str(path.as_str()).unwrap_or(HeaderValue::from_static("/"));
    (
        StatusCode::SEE_OTHER,
        [
            (header::LOCATION, location),
            (header::SET_COOKIE, cookie),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
            (header::REFERRER_POLICY, HeaderValue::from_static("no-referrer")),
        ],
    )
        .into_response()
}

/// The page for a code that isn't good, naming the `app` and the `command` that makes a new link.
pub fn refused(app: &'static str, command: &'static str) -> Response {
    (
        StatusCode::FORBIDDEN,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
        ],
        Html(format!(
            "<!doctype html><title>{app}</title><p>This link was used already, or is too old. \
             Run <code>{command}</code> again."
        )),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn a_code_works_once() {
        let codes = Codes::default();
        let now = Instant::now();
        let code = codes.make("ada", now);

        expect_that!(codes.spend(&code, now), some(eq("ada")));
        expect_that!(codes.spend(&code, now), none());
    }

    #[gtest]
    fn a_code_is_good_for_a_minute() {
        let codes = Codes::default();
        let now = Instant::now();
        let early = codes.make((), now);
        let late = codes.make((), now);

        expect_that!(codes.spend(&early, now + Duration::from_secs(59)), some(anything()));
        expect_that!(codes.spend(&late, now + Duration::from_secs(61)), none());
    }

    #[gtest]
    fn a_code_that_was_not_made_is_not_good() {
        let codes = Codes::<()>::default();

        expect_that!(codes.spend("", Instant::now()), none());
        expect_that!(codes.spend("guess", Instant::now()), none());
    }

    #[gtest]
    fn codes_differ_and_are_64_hexadecimal_digits() {
        let codes = Codes::default();
        let now = Instant::now();
        let code = codes.make((), now);

        expect_that!(code, not(eq(&codes.make((), now))));
        expect_that!(code.len(), eq(64));
        expect_true!(code.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[gtest]
    fn a_good_code_lands_on_its_page_with_the_cookie() {
        let path = "/waiting?x=é".parse().expect("a path");

        let landed = land(HeaderValue::from_static("a=b"), &path);

        expect_that!(landed.status(), eq(StatusCode::SEE_OTHER));
        expect_that!(landed.headers()["location"], eq("/waiting?x=%C3%A9"));
        expect_that!(landed.headers()["set-cookie"], eq("a=b"));
        expect_that!(landed.headers()["cache-control"], eq("no-store"));
        expect_that!(landed.headers()["referrer-policy"], eq("no-referrer"));
    }
}
