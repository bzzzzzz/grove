//! The review as a web page: `grove classify serve` keeps it, and `url` and `open` lead to it. All of them run outside
//! any graph.

mod asked;
mod content;
mod serve;
mod thumbnail;

pub use serve::serve;

use crate::Failure;
use clap::Args;
use grove_local::config;
use grove_local::own_link::{self, LinkError};
use grove_pages::app_path::AppPath;
use std::path::PathBuf;

/// Which page of the review.
#[derive(Debug, Args)]
pub struct Page {
    /// The page's path, such as `/g/Life` or `/g/Life/Inbox/a%20scan`. Without it, the first page.
    #[arg(long, default_value = "/")]
    path: AppPath,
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

fn link(base: &str, page: &Page) -> Result<String, Failure> {
    own_link::ask(&grove()?, base, &page.path).map_err(|error| match error {
        LinkError::NoAnswer(base) => Failure::Page(format!(
            "nothing answers at {base}/. Turn the classifier on for a graph with grove extensions enable classify \
             --graph <folder>, and the service with grove serve on; or run grove classify serve."
        )),
        other => Failure::Page(other.to_string()),
    })
}
