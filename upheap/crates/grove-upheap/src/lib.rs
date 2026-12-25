//! `grove upheap`: Upheap's server on a graph, for one person.
//!
//! An extension of `grove`. `serve` keeps the graph's tasks in an in-memory database that is an index of the graph, and
//! answers Upheap's API and web app on localhost; the service keeps it running. `setup` makes the graph, the owner's
//! token and the configuration; `url` prints a link that opens the web app signed in, `open` opens it, and `status`
//! says how much waits for the owner. The graph is read and written through `$GROVE_BIN`, by the `graph` crate.
//! docs/dev/work/upheap-design.md says why it is built so.

#![forbid(unsafe_code)]

mod ask;
mod assets;
mod config;
mod kept_tokens;
mod lock;
mod notices;
mod outside;
mod secret;
mod serve;
mod setup;
mod sign_in;
mod watch;

use clap::{Parser, Subcommand};
use std::io::{self, Write};
use std::path::PathBuf;

/// Upheap's server on a graph, for one person. Run it as `grove upheap`.
#[derive(Debug, Parser)]
#[command(name = "grove-upheap", bin_name = "grove upheap", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Make the graph, the owner's token and the configuration, and point the `upheap` command line at the server.
    Setup {
        /// The graph the tasks are kept in.
        #[arg(long, default_value = config::DEFAULT_GRAPH)]
        graph: String,
        /// The folder of the graph that the tasks are in, beside whatever else it holds. It is made, and named after
        /// this when it has another name; "Tasks" for a new one.
        #[arg(long)]
        folder: Option<String>,
        /// The port the server listens on, on localhost.
        #[arg(long)]
        port: Option<u16>,
    },
    /// Serve Upheap from the graph in the configuration, on localhost. Runs until stopped.
    Serve,
    /// Open the web app in the browser, signed in, through a link that works once.
    Open(ask::Page),
    /// Print a link that opens the web app signed in, on one line. It works once, within a minute.
    Url(ask::Page),
    /// Print how many things wait for you, as `{"attention": 2, "line": "2 wait for you"}`.
    Status,
    /// Print the OpenAPI document of the API, which `upheap/openapi.json` is made from, and exit.
    Openapi,
}

#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error("{0}")]
    Said(String),
    #[error("{path}: {source}")]
    Config { path: PathBuf, source: toml::de::Error },
    #[error("{path}: {fault}")]
    ConfigFault { path: PathBuf, fault: String },
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("cannot run {program}: {source}")]
    Program { program: String, source: io::Error },
    #[error("{}", serve::loggable(.0))]
    Graph(#[from] graph::GraphError),
    #[error(transparent)]
    Store(#[from] store::StoreError),
    #[error(transparent)]
    Service(#[from] service::ServiceError),
    #[error("the command line's configuration: {0}")]
    CommandLine(#[from] cli::ConfigError),
    #[error("the server can't be reached: {0}")]
    Http(#[from] reqwest::Error),
}

fn openapi() -> Result<(), Failure> {
    let document = serde_json::to_string_pretty(&api::openapi())
        .map_err(|source| Failure::Said(format!("can't write the OpenAPI document: {source}")))?;
    println!("{document}");
    Ok(())
}

/// What `--describe` prints: what `grove` and its apps know of this extension.
fn describe() -> serde_json::Value {
    serde_json::json!({
        "api": 1,
        "title": "Upheap",
        "about": "A ranked todo list whose agents do the work in it",
        "scope": "person",
        "serves": true,
        "page": true,
        "shareable": true,
        "status": true,
        "needs": [
            {"config": "graph", "title": "a graph for the tasks"},
            {"secret": "token", "title": "the owner's token"},
        ],
        "setup": ["setup"],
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
        Command::Setup { graph, folder, port } => setup::setup(&graph, folder, port).await,
        Command::Serve => serve::serve().await,
        Command::Open(page) => ask::open(&page).await,
        Command::Url(page) => ask::url(&page).await,
        Command::Status => ask::status().await,
        Command::Openapi => openapi(),
    };
    match done {
        Ok(()) => 0,
        Err(failure) => {
            // Nowhere to report a failure to print the error.
            let _ = writeln!(io::stderr(), "grove upheap: {failure}");
            1
        }
    }
}
