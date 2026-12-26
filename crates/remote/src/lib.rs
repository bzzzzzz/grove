//! Graphs on another machine (docs/dev/work/remote-design.md). What is asked of one is in `crates/elsewhere`.
//!
//! - `share`: the server where the graphs are. `client`: the only thing that talks to it.

#![forbid(unsafe_code)]

pub mod api;
pub mod client;
mod grove;
mod proxy;
pub mod share;
