//! How an extension's `url` gets a one-time link from its own running server: both read one secret, which `grove secret`
//! keeps in the Keychain. The server makes it, so the person has nothing to set up.

use crate::sign_in::Codes;
use axum::Json;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use grove_pages::app_path::AppPath;
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;

/// What the codes are asked for at, and spent at.
pub const ASK_PATH: &str = "/api/sign-in-codes";
pub const SPEND_PATH: &str = "/sign-in";

/// How long the server may take to make a code, which it does at once.
const PATIENCE: Duration = Duration::from_secs(10);

/// The secret's name.
const NAME: &str = "token";

/// What `grove secret get` ends with when there is none.
const NOT_FOUND: i32 = 4;

#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    #[error("cannot run {}: {source}", program.display())]
    Program { program: PathBuf, source: io::Error },
    /// What `grove` says never has the secret in it.
    #[error("the page's secret: {0}")]
    Secret(String),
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
fn read_secret(grove: &Path) -> Result<Option<String>, LinkError> {
    let output = run(grove, "get", "")?;
    match output.status.code() {
        Some(0) => {
            let secret = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            Ok(Some(secret).filter(|secret| !secret.is_empty()))
        }
        Some(NOT_FOUND) => Ok(None),
        _ => Err(refused(&output)),
    }
}

/// The secret kept, or a new one that is kept from now on. For the server, once it has its port, so that of two only one
/// makes a secret.
pub fn read_or_make_secret(grove: &Path) -> Result<String, LinkError> {
    if let Some(secret) = read_secret(grove)? {
        return Ok(secret);
    }
    let secret = crate::random_secret();
    let output = run(grove, "set", &secret)?;
    if output.status.success() {
        Ok(secret)
    } else {
        Err(refused(&output))
    }
}

fn refused(output: &Output) -> LinkError {
    LinkError::Secret(String::from_utf8_lossy(&output.stderr).trim().to_owned())
}

fn run(grove: &Path, step: &str, input: &str) -> Result<Output, LinkError> {
    let failed = |source| LinkError::Program {
        program: grove.to_owned(),
        source,
    };
    let mut child = Command::new(grove)
        .args(["secret", step, NAME])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(failed)?;
    if let Some(mut stdin) = child.stdin.take() {
        // `grove` may refuse without reading it, and says why. Dropped here, which ends the input.
        let _ = stdin.write_all(input.as_bytes());
    }
    child.wait_with_output().map_err(failed)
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
