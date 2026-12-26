//! What the local web servers of Grove's extensions share: `grove browse`, `grove classify` and
//! `grove upheap`, whose crates are in `upheap/`. Each server keeps its own routes and what it logs.
//!
//! - [`server`]: its port, its log and when it stops.
//! - [`answer`]: a refusal, a plain page, and the headers of both.
//! - [`record_file`], [`blocks`]: a record's own file, and the parts of its text.
//! - [`config`]: the port an extension's table names.
//! - [`html_block`]: the page of an `html` block, for a sandboxed frame.
//! - [`guard`]: which requests are the server's own pages'.
//! - [`graph_limit`]: which graphs a page may show to a request that comes through `grove share`.
//! - [`devices`]: which device asks through `grove share`, and which there are.
//! - [`shell`]: Grove's own page, which frames the others.
//! - [`web_app`]: the embedded web app with its headers, and the page Mermaid draws in.
//! - [`sign_in`], [`session`]: the link that opens a page of the app signed in, and the session it starts.
//! - [`own_link`]: how an extension's `url` gets that link from its running server.

#![forbid(unsafe_code)]

pub mod answer;
pub mod blocks;
pub mod config;
pub mod devices;
pub mod graph_limit;
pub mod guard;
pub mod html_block;
mod html_tail;
pub mod own_link;
pub mod record_file;
pub mod server;
pub mod session;
pub mod shell;
pub mod sign_in;
pub mod web_app;

use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};

/// A new secret for a link, a cookie or the Keychain: 32 random bytes in hexadecimal.
pub fn random_secret() -> String {
    let mut bytes = [0u8; 32];
    // Nothing safe can be done without random numbers, and every system this runs on has them.
    getrandom::fill(&mut bytes).expect("the system gives random numbers");
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What is kept of such a secret in a file: its SHA-256, in hexadecimal. The secret can't be guessed from it.
pub fn hash(secret: &str) -> String {
    Sha256::digest(secret)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The time in seconds since 1970, as such a file has it.
pub fn seconds(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// Whether a frame asks (`Sec-Fetch-Dest: iframe`), which a browser says and no page can change.
pub fn asked_by_frame(request: &axum::http::HeaderMap) -> bool {
    request.get("sec-fetch-dest").is_some_and(|dest| dest == "iframe")
}
