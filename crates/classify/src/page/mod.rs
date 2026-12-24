//! The review as a web page: `grove classify serve` keeps it, and `url` and `open` lead to it. All of them run outside
//! any graph.

mod asked;
mod content;
mod secret;
mod serve;
mod thumbnail;

pub use serve::serve;

use crate::Failure;
use clap::Args;
use grove_local::app_path::AppPath;
use grove_local::config;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::Duration;

/// What the codes are asked for at, and spent at.
const ASK_PATH: &str = "/api/sign-in-codes";
const SPEND_PATH: &str = "/sign-in";

/// How long the server may take to make a code, which it does at once.
const PATIENCE: Duration = Duration::from_secs(10);

/// Which page of the review.
#[derive(Debug, Args)]
pub struct Page {
    /// The page's path, such as `/g/Life` or `/g/Life/Inbox/a%20scan`. Without it, the first page.
    #[arg(long, default_value = "/")]
    path: AppPath,
}

/// What a code is asked for with.
#[derive(Serialize, Deserialize)]
struct Ask {
    path: String,
}

#[derive(Serialize, Deserialize)]
struct Made {
    code: String,
}

/// The port the page is served on: `[classify]`'s, or 4872.
fn port() -> Result<u16, Failure> {
    let home = std::env::home_dir().unwrap_or_default();
    config::port(&home, "classify", 4872).map_err(|error| Failure::Page(error.to_string()))
}

/// The `grove` that ran this.
fn grove() -> Result<PathBuf, Failure> {
    crate::from_tg("GROVE_BIN")
}

/// Prints a link that opens the page signed in, once, within a minute.
pub fn url(page: &Page) -> Result<(), Failure> {
    crate::print(&link(&base()?, page)?)
}

/// Opens the page in the browser, signed in.
pub fn open(page: &Page) -> Result<(), Failure> {
    let base = base()?;
    webbrowser::open(&link(&base, page)?)
        .map_err(|source| Failure::Page(format!("cannot run the browser: {source}")))?;
    // Not the link, which is spent.
    crate::print(&format!("Opened {base}{} in the browser.", page.path))
}

fn base() -> Result<String, Failure> {
    Ok(format!("http://127.0.0.1:{}", port()?))
}

/// Asks the running server for a code, by the secret both can read.
fn link(base: &str, page: &Page) -> Result<String, Failure> {
    let no_answer = || {
        Failure::Page(format!(
            "nothing answers at {base}/. Turn the classifier on for a graph with grove extensions enable classify \
             --graph <folder>, and the service with grove serve on; or run grove classify serve."
        ))
    };
    // The server makes it, so without one there was none yet.
    let secret = secret::read(&grove()?)?.ok_or_else(no_answer)?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        // Either would take the secret off this computer.
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(PATIENCE))
        .http_status_as_error(false)
        .build()
        .into();
    let ask = Ask {
        path: page.path.to_string(),
    };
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
    let Made { code } = made.ok_or_else(|| {
        Failure::Page(format!(
            "what answers at {base} answered {status}, and gave no link. Run grove serve stop and grove serve start."
        ))
    })?;
    Ok(format!("{base}{SPEND_PATH}?code={code}"))
}
