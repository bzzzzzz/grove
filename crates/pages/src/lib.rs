//! What a page's text and path are, as plain text work with no IO, for the servers and for who has none: Upheap's
//! `domain` and `grove`.
//!
//! - [`fences`]: the `mermaid` and `html` blocks of a Markdown text.
//! - [`app_path`]: a page of a server's web app to open.
//!
//! Nearly everything is built on it, so what only the servers need goes in `crates/local`.

#![forbid(unsafe_code)]

pub mod app_path;
pub mod fences;
