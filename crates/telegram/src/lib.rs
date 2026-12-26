//! `grove telegram`: takes what the owner sends to a Telegram bot into a graph's inbox.
//!
//! An extension of `grove`. It knows the graph only through `grove capture`, which it calls as `GROVE_BIN`. The bot's
//! token is kept in the macOS Keychain, and the owner and the graphs it saves to in the person's configuration.

#![forbid(unsafe_code)]

mod api;
mod config;
mod decide;
mod follow;
mod name;
mod review;
mod serve;
mod setup;

use clap::{Parser, Subcommand};
use grove_person::{Fault, command};
use std::io;

/// Takes what the owner sends to a Telegram bot into a graph's inbox. Run it as `grove telegram`.
#[derive(Debug, Parser)]
#[command(name = "grove-telegram", bin_name = "grove telegram", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Keep the bot's token in the Keychain, and take the account that sends /start as the owner.
    Setup,
    /// Take what the owner sends into the bot's graph, and answer each message. Runs until stopped.
    Serve,
}

#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error("{0}")]
    Said(String),
    #[error(transparent)]
    Person(#[from] Fault),
    #[error("cannot read from the terminal: {0}")]
    Input(io::Error),
}

/// What `--describe` prints: what `grove` and its apps know of this extension.
fn describe() -> serde_json::Value {
    serde_json::json!({
        "api": 1,
        "title": "Telegram bot",
        "about": "Take what you send to a Telegram bot into a graph's inbox",
        "scope": "person",
        "serves": true,
        "needs": [
            {"config": "owner", "title": "the account it answers"},
            {"config": "graphs", "title": "the graph it saves to"},
            {"secret": "token", "title": "the bot's token"},
        ],
        "setup": ["setup"],
    })
}

/// Runs the command line and returns its exit code: 0 done, 1 anything that stopped it, 2 a wrong command line.
pub fn run() -> u8 {
    if command::is_described(describe) {
        return 0;
    }
    let done = match Cli::parse().command {
        Command::Setup => setup::setup(),
        Command::Serve => serve::serve(),
    };
    command::end("grove telegram", done)
}
