//! How an extension's `url` gets a one-time link from its own running server: both read one secret, which `grove secret`
//! keeps in the Keychain. The server makes it, so the person has nothing to set up.

use crate::session::Sessions;
use crate::sign_in::{self, Codes};
use axum::Json;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use grove_pages::app_path::AppPath;
use grove_person::{Fault, secret};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;

/// What the codes are asked for at, and spent at.
pub const ASK_PATH: &str = "/api/sign-in-codes";
pub const SPEND_PATH: &str = "/sign-in";

/// How long the server may take to make a code, which it does at once.
const PATIENCE: Duration = Duration::from_secs(10);

/// What a failure to keep the secret or read it is one of.
const SECRET: &str = "the page's secret";

#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    #[error(transparent)]
    Secret(#[from] Fault),
    #[error("nothing answers at {0}/")]
    NoAnswer(String),
    #[error("what answers at {base} answered {status}, and gave no link. Run grove serve stop and grove serve start.")]
    NoLink { base: String, status: u16 },
}

/// What a code is asked for with.
#[derive(Serialize, Deserialize)]
pub struct Ask {
    path: String,
}

#[derive(Serialize, Deserialize)]
struct Made {
    code: String,
}

/// The secret kept, or `None` when there is none. An empty one is none, as anyone could show it.
fn read_secret(grove: &Path) -> Result<Option<String>, Fault> {
    Ok(secret::read(grove, SECRET)?.filter(|secret| !secret.is_empty()))
}

/// The secret kept, or a new one that is kept from now on. For the server, once it has its port, so that of two only one
/// makes a secret.
pub fn read_or_make_secret(grove: &Path) -> Result<String, Fault> {
    if let Some(secret) = read_secret(grove)? {
        return Ok(secret);
    }
    let made = crate::random_secret();
    secret::store(grove, SECRET, &made)?;
    Ok(made)
}

/// Asks the server running at `base` for a code, by the secret both can read, and gives the link that spends it.
pub fn ask(grove: &Path, base: &str, path: &AppPath) -> Result<String, LinkError> {
    let no_answer = || LinkError::NoAnswer(base.to_owned());
    // The server makes it, so without one there was none yet.
    let secret = read_secret(grove)?.ok_or_else(no_answer)?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        // Either would take the secret off this computer.
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(PATIENCE))
        .http_status_as_error(false)
        .build()
        .into();
    let ask = Ask { path: path.to_string() };
    let mut response = agent
        .post(format!("{base}{ASK_PATH}"))
        .header("Authorization", format!("Bearer {secret}"))
        .send_json(&ask)
        .map_err(|_| no_answer())?;
    let status = response.status();
    let made = response
        .body_mut()
        .read_json::<Made>()
        .ok()
        .filter(|_| status.is_success());
    let Made { code } = made.ok_or_else(|| LinkError::NoLink {
        base: base.to_owned(),
        status: status.as_u16(),
    })?;
    Ok(format!("{base}{SPEND_PATH}?code={code}"))
}

/// Opens a link in the person's browser.
pub fn open(link: &str) -> Result<(), Fault> {
    webbrowser::open(link).map_err(|source| Fault::Said(format!("cannot run the browser: {source}")))
}

/// Opens `link`, which leads to `page`, and says so with the page alone: the link is spent.
pub fn open_page(link: &str, page: impl std::fmt::Display) -> Result<(), Fault> {
    open(link)?;
    println!("Opened {page} in the browser.");
    Ok(())
}

/// The server's side: makes a code for who has the secret, and the page it is to land on. The page is kept with the
/// code, not named in the link, so a link leads nowhere but to the app.
pub fn answer(codes: &Codes<AppPath>, secret: &str, headers: &HeaderMap, ask: &Ask) -> Response {
    let given = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.as_bytes().strip_prefix(b"Bearer "));
    // In constant time, so that how long it takes tells nothing of the secret.
    if !given.is_some_and(|given| bool::from(given.ct_eq(secret.as_bytes()))) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match ask.path.parse::<AppPath>() {
        Ok(path) => {
            let code = codes.make(path, Instant::now());
            Json(Made { code }).into_response()
        }
        Err(error) => (StatusCode::UNPROCESSABLE_ENTITY, error.to_string()).into_response(),
    }
}

/// What a link brings to `SPEND_PATH`.
#[derive(Deserialize)]
pub struct Spent {
    #[serde(default)]
    code: String,
}

/// Spends a code: starts a session and goes to the page the code was made for. One that isn't good gets a page that names
/// the `app` and the `command` for a new link.
pub fn spend(codes: &Codes<AppPath>, sessions: &Sessions, spent: &Spent, app: &str, command: &str) -> Response {
    let now = Instant::now();
    match codes.spend(&spent.code, now) {
        Some(path) => sign_in::land(sessions.start(now), &path),
        None => sign_in::refused(app, command),
    }
}
