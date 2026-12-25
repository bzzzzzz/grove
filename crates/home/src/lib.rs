//! `grove home`: Grove's own page, which holds the pages of the extensions under one address, with a switcher above.
//!
//! An extension of `grove`, run outside any one graph. Every extension that is on and has a page is in it, by what
//! `grove extensions` says, and is asked for the address of its page by its own `url`, so it signs in to it as its own window
//! does. Each stays a server and an origin of its own: this one passes on none of what they say, and reads no graph.
//! `web` is its web app, which `grove share` gives a phone too.

#![forbid(unsafe_code)]

mod browsers;
mod serve;
pub mod web;

use clap::{Args, Parser, Subcommand};
use grove_local::app_path::AppPath;
use grove_local::config::{self, ConfigError};
use grove_local::own_link::{self, LinkError};
use grove_local::shell::{PORT, TABLE};
use std::io::{self, Write};
use std::path::PathBuf;

/// Grove's page: the pages of all extensions in one place. Run it as `grove home`.
#[derive(Debug, Parser)]
#[command(name = "grove-home", bin_name = "grove home", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Serve the page on 127.0.0.1, at the port `[home]` names (4874 by default). Runs until stopped.
    Serve,
    /// Open the page in the browser, which is let in for 90 days. It must be running: turn it on with grove extensions
    /// enable home.
    Open(Page),
    /// Print a link that opens the page and lets the browser in: once, within a minute. It must be running.
    Url(Page),
}

/// Which page.
#[derive(Debug, Args)]
struct Page {
    /// An extension's name, and a path of its page: `/browse/g/Life`. Without it, the page that was open last.
    #[arg(long, default_value = "/")]
    path: AppPath,
}

#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error("{0}")]
    Said(String),
    #[error(transparent)]
    Config(#[from] ConfigError),
}

fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

fn port() -> Result<u16, Failure> {
    Ok(config::port(&home(), TABLE, PORT)?)
}

/// The `grove` that ran this.
fn grove() -> Result<PathBuf, Failure> {
    let given = std::env::var_os("GROVE_BIN").map(PathBuf::from);
    given.ok_or_else(|| Failure::Said("run this as grove home: GROVE_BIN is not set".to_owned()))
}

fn url(page: &Page) -> Result<String, Failure> {
    let base = format!("http://127.0.0.1:{}", port()?);
    own_link::ask(&grove()?, &base, &page.path).map_err(|error| match error {
        LinkError::NoAnswer(base) => Failure::Said(format!(
            "nothing answers at {base}/. Turn it on with grove extensions enable home, and the service with grove serve \
             on; or run grove home serve."
        )),
        other => Failure::Said(other.to_string()),
    })
}

fn open(page: &Page) -> Result<(), Failure> {
    webbrowser::open(&url(page)?).map_err(|source| Failure::Said(format!("cannot run the browser: {source}")))?;
    // Not the link, which is spent.
    println!("Opened {} in the browser.", page.path);
    Ok(())
}

/// What `--describe` prints: what `grove` and its apps know of this extension.
fn describe() -> serde_json::Value {
    serde_json::json!({
        "api": 1,
        "title": "Grove",
        "about": "The pages of all extensions in one place",
        "scope": "person",
        "serves": true,
        "page": true,
    })
}

/// Runs the command line and returns its exit code: 0 done, 1 anything that stopped it, 2 a wrong command line.
pub async fn run() -> u8 {
    // No command for a person.
    if std::env::args().nth(1).is_some_and(|first| first == "--describe") {
        println!("{:#}", describe());
        return 0;
    }
    let done = match Cli::parse().command {
        Command::Serve => serve::serve().await,
        Command::Open(page) => open(&page),
        Command::Url(page) => url(&page).map(|url| println!("{url}")),
    };
    match done {
        Ok(()) => 0,
        Err(failure) => {
            // Nowhere to report a failure to print the error.
            let _ = writeln!(io::stderr(), "grove home: {failure}");
            1
        }
    }
}
