//! The sessions of a web app that writes, in memory: a restart ends them. For a page of an extension with one person
//! and no database, such as the classifier's review; Upheap keeps its own.

use axum::http::{HeaderMap, HeaderValue, Method, header};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// The header every request that writes must carry, with any value, as Upheap's API asks for it. Only a script of the
/// server's own pages can set it: from another origin it needs a CORS preflight, which these servers never approve. A
/// `SameSite` cookie isn't enough, since a page on any other port of localhost is the same site.
pub const CSRF_HEADER: &str = "x-csrf-protection";

pub struct Sessions {
    cookie: String,
    good_for: Duration,
    /// Each session's token, and till when it is good.
    live: Mutex<HashMap<String, Instant>>,
}

/// Why a request isn't answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    /// To be answered 401.
    #[error("there is no session, or it has ended")]
    SignedOut,
    /// To be answered 403.
    #[error("a request that writes must carry the header {CSRF_HEADER}")]
    NoCsrfHeader,
}

/// The request's cookies, each as `name=value`.
pub fn all_cookies(request: &HeaderMap) -> impl Iterator<Item = &str> {
    request
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .map(str::trim)
}

/// What the request's cookies named `name` hold.
pub fn cookies<'a>(request: &'a HeaderMap, name: &str) -> impl Iterator<Item = &'a str> {
    all_cookies(request)
        .filter_map(|pair| pair.split_once('='))
        .filter(move |(found, _)| *found == name)
        .map(|(_, value)| value)
}

impl Sessions {
    /// The sessions of the extension named `extension` on `port`, each good for `good_for` after it starts. The port is
    /// in the cookie's name, since a browser sends a cookie to every port of a host: two servers with one name would
    /// sign each other out.
    pub fn new(extension: &str, port: u16, good_for: Duration) -> Sessions {
        Sessions {
            cookie: format!("grove-{extension}-{port}"),
            good_for,
            live: Mutex::default(),
        }
    }

    /// Starts a session and returns the `Set-Cookie` that holds it. Those that have ended are forgotten.
    pub fn start(&self, now: Instant) -> HeaderValue {
        let token = crate::random_secret();
        let cookie = format!(
            "{}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={}",
            self.cookie,
            self.good_for.as_secs()
        );
        let mut live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        live.retain(|_, till| *till > now);
        live.insert(token, now + self.good_for);
        // An extension's name is letters, digits and dashes.
        HeaderValue::try_from(cookie).expect("the cookie is ASCII")
    }

    /// Whether the request is one of a session's and, when it may write, one of the app's own pages'. For every route but
    /// the one that spends a code.
    pub fn check(&self, method: &Method, request: &HeaderMap, now: Instant) -> Result<(), Refusal> {
        if !matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS) && !request.contains_key(CSRF_HEADER) {
            return Err(Refusal::NoCsrfHeader);
        }
        let live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        let signed_in = cookies(request, &self.cookie).any(|token| live.get(token).is_some_and(|till| *till > now));
        if signed_in { Ok(()) } else { Err(Refusal::SignedOut) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    const HOUR: Duration = Duration::from_secs(60 * 60);

    /// What the browser sends back of a `Set-Cookie`, after a cookie of another server's.
    fn sent_back(set: &HeaderValue) -> HeaderMap {
        let set = set.to_str().expect("text");
        let pair = set.split(';').next().expect("a pair");
        let mut request = HeaderMap::new();
        let value = HeaderValue::try_from(format!("heap_session=x; {pair}")).expect("a value");
        request.insert(header::COOKIE, value);
        request
    }

    #[gtest]
    fn a_session_is_good_until_it_ends() {
        let sessions = Sessions::new("classify", 4872, HOUR);
        let now = Instant::now();
        let request = sent_back(&sessions.start(now));

        expect_that!(sessions.check(&Method::GET, &request, now), ok(eq(())));
        expect_that!(sessions.check(&Method::GET, &request, now + HOUR / 2), ok(eq(())));
        expect_that!(
            sessions.check(&Method::GET, &request, now + HOUR),
            err(eq(Refusal::SignedOut))
        );
    }

    #[gtest]
    fn the_cookie_is_for_this_server_alone_and_no_script_reads_it() {
        let set = Sessions::new("classify", 4872, HOUR).start(Instant::now());
        let set = set.to_str().expect("text");

        expect_that!(set, starts_with("grove-classify-4872="));
        expect_that!(set, ends_with("; Path=/; HttpOnly; SameSite=Strict; Max-Age=3600"));
    }

    #[gtest]
    fn a_cookie_that_was_not_given_is_no_session() {
        let sessions = Sessions::new("classify", 4872, HOUR);
        let now = Instant::now();
        let other = sent_back(&Sessions::new("classify", 4872, HOUR).start(now));
        sessions.start(now);

        for request in [HeaderMap::new(), other] {
            expect_that!(sessions.check(&Method::GET, &request, now), err(eq(Refusal::SignedOut)));
        }
    }

    #[gtest]
    fn a_write_needs_the_header_and_the_session() {
        let sessions = Sessions::new("classify", 4872, HOUR);
        let now = Instant::now();
        let mut request = sent_back(&sessions.start(now));

        for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            expect_that!(
                sessions.check(&method, &request, now),
                err(eq(Refusal::NoCsrfHeader)),
                "{method}"
            );
        }
        request.insert(CSRF_HEADER, HeaderValue::from_static("1"));
        expect_that!(sessions.check(&Method::POST, &request, now), ok(eq(())));
        request.remove(header::COOKIE);
        expect_that!(
            sessions.check(&Method::POST, &request, now),
            err(eq(Refusal::SignedOut))
        );
    }
}
