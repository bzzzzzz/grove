//! What the local web servers of Grove's extensions share: `grove browse`, `grove classify` and
//! `grove upheap`, which is a workspace of its own and uses this crate by path. Each server keeps its own routes, errors and log.
//!
//! - [`fences`]: the `mermaid` and `html` blocks of a Markdown text.
//! - [`record_file`], [`blocks`]: a record's own file, and the parts of its text.
//! - [`config`]: the port an extension's table names.
//! - [`html_block`]: the page of an `html` block, for a sandboxed frame.
//! - [`guard`]: which requests are the server's own pages'.
//! - [`graph_limit`]: which graphs a page may show to a request that comes through `grove share`.
//! - [`shell`]: Grove's own page, which frames the others.
//! - [`web_app`]: the embedded web app with its headers, and the page Mermaid draws in.
//! - [`app_path`], [`sign_in`], [`session`]: a page of the app to open, the link that opens it signed in, and the
//!   session it starts.
//! - [`own_link`], with the feature `own-link`: how an extension's `url` gets that link from its running server.
//!
//! Without the feature `http` there are only [`fences`] and [`app_path`].

#![forbid(unsafe_code)]

pub mod app_path;
#[cfg(feature = "http")]
pub mod blocks;
#[cfg(feature = "http")]
pub mod config;
pub mod fences;
#[cfg(feature = "http")]
pub mod graph_limit;
#[cfg(feature = "http")]
pub mod guard;
#[cfg(feature = "http")]
pub mod html_block;
#[cfg(feature = "http")]
mod html_tail;
#[cfg(feature = "own-link")]
pub mod own_link;
#[cfg(feature = "http")]
pub mod record_file;
#[cfg(feature = "http")]
pub mod session;
#[cfg(feature = "http")]
pub mod shell;
#[cfg(feature = "http")]
pub mod sign_in;
#[cfg(feature = "http")]
pub mod web_app;

/// A new secret for a link, a cookie or the Keychain: 32 random bytes in hexadecimal.
#[cfg(feature = "http")]
pub fn random_secret() -> String {
    let mut bytes = [0u8; 32];
    // Nothing safe can be done without random numbers, and every system this runs on has them.
    getrandom::fill(&mut bytes).expect("the system gives random numbers");
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Whether a frame asks (`Sec-Fetch-Dest: iframe`), which a browser says and no page can change.
#[cfg(feature = "http")]
pub fn asked_by_frame(request: &axum::http::HeaderMap) -> bool {
    request.get("sec-fetch-dest").is_some_and(|dest| dest == "iframe")
}
