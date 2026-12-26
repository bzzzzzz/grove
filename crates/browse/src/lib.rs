//! `grove browse`: a local web reader for every graph named in the person's configuration, which edits texts too.
//!
//! An extension of `grove`, run outside any one graph. `serve` answers a small API and the web app on 127.0.0.1;
//! the service keeps it running when the configuration has a `[browse]` table. `url` prints the address of a page of
//! the web app, and `open` opens it in the browser. The graphs are read only through `$GROVE_BIN` commands, except a
//! record's text and a blob's bytes, which are read from their files, as docs/dev/work/cli-design.md allows. They are
//! written only by `grove apply`.

#![forbid(unsafe_code)]

mod assets;
mod grove;
mod serve;

use clap::{Args, Parser, Subcommand};
use grove_local::config::{self, ConfigError};
use grove_local::own_link;
use grove_pages::app_path::AppPath;
use std::io::{self, Write};
use std::path::Path;

/// A local web reader for every graph in ~/.config/typed-graph/config.toml. Run it as `grove browse`.
#[derive(Debug, Parser)]
#[command(name = "grove-browse", bin_name = "grove browse", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Serve the reader on 127.0.0.1, at the port `[browse]` names (4871 by default). Runs until stopped.
    Serve,
    /// Open the reader in the browser. It must be running: by `grove serve` with a `[browse]` table, or `grove browse serve`.
    Open(Page),
    /// Print a link that opens the reader, or one of its pages, signed in so that it can save: once, within a minute. It
    /// must be running.
    Url(Page),
}

/// Which page of the reader.
#[derive(Debug, Args)]
struct Page {
    /// The page's path, such as `/g/Life/Notes/a%20b`. Without it, the first page.
    #[arg(long, default_value = "/")]
    path: AppPath,
}

#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error("{0}")]
    Said(String),
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error("cannot run {program}: {source}")]
    Program { program: String, source: io::Error },
}

/// The port the reader listens on: `[browse]`'s, or 4871.
fn port(home: &Path) -> Result<u16, Failure> {
    Ok(config::port(home, "browse", 4871)?)
}

/// A link to `page` that signs in, once the reader answers on its port.
fn url(page: &Page) -> Result<String, Failure> {
    let home = std::env::home_dir().unwrap_or_default();
    let port = port(&home)?;
    let base = format!("http://127.0.0.1:{port}");
    if std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        return Err(Failure::Said(format!(
            "nothing answers at {base}/. Add a [browse] table to {} and turn the service on with grove serve on, or run grove browse serve.",
            config::path(&home).display()
        )));
    }
    // A reader that has no secret, or is of an older build, still shows its pages.
    let signed_in =
        std::env::var_os("GROVE_BIN").and_then(|grove| own_link::ask(grove.as_ref(), &base, &page.path).ok());
    Ok(signed_in.unwrap_or_else(|| format!("{base}{}", page.path)))
}

fn open(page: &Page) -> Result<(), Failure> {
    let url = url(page)?;
    webbrowser::open(&url).map_err(|source| Failure::Program {
        program: "the browser".to_owned(),
        source,
    })?;
    // Not the link, which is spent.
    println!("Opened {} in the browser.", page.path);
    Ok(())
}

/// What `--describe` prints: what `grove` and its apps know of this extension.
fn describe() -> serde_json::Value {
    serde_json::json!({
        "api": 1,
        "title": "Reader",
        "about": "Read every graph in the browser",
        "scope": "person",
        "serves": true,
        "page": true,
        "shareable": true,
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
            let _ = writeln!(io::stderr(), "grove browse: {failure}");
            1
        }
    }
}
