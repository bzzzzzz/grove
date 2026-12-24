//! Graphs on another machine (docs/dev/work/remote-design.md).
//!
//! - [`command`]: what may be asked of a graph elsewhere, as data. `grove` makes it, `grove-remote` sends it and
//!   `grove-share` turns it into a command line.
//! - [`name`]: an extension elsewhere, `classify@home`, and a graph elsewhere, `home:Life`.
//! - `share`: the server where the graphs are. `client`: the only thing that talks to it.
//!
//! Without the feature `net` there are only the first two, which is all that `grove` needs.

#![forbid(unsafe_code)]

pub mod command;
pub mod name;

#[cfg(feature = "net")]
pub mod api;
#[cfg(feature = "net")]
pub mod client;
#[cfg(feature = "net")]
mod grove;
#[cfg(feature = "net")]
mod proxy;
#[cfg(feature = "net")]
pub mod share;

/// What the extension on the laptop is called, which alone may bring notices of others.
pub const REMOTE: &str = "remote";
/// What the extension where the graphs are is called.
pub const SHARE: &str = "share";
