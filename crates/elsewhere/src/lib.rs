//! What `grove` and the extensions that reach a graph on another machine agree on (docs/dev/work/remote-design.md).
//!
//! - [`command`]: what may be asked of a graph elsewhere, as data. `grove` makes it, `grove-remote` sends it and
//!   `grove-share` turns it into a command line.
//! - [`name`]: an extension elsewhere, `classify@home`, and a graph elsewhere, `home:Life`.
//!
//! Apart from `crates/remote`, so that `grove` has none of its network code, and a change there doesn't rebuild `grove`.

#![forbid(unsafe_code)]

pub mod command;
pub mod name;

/// What the extension on the laptop is called, which alone may bring notices of others.
pub const REMOTE: &str = "remote";
/// What the extension where the graphs are is called.
pub const SHARE: &str = "share";

/// The address of another computer whose graphs `grove` uses in place of all that the configuration names, and the token
/// for it. Upheap's loop gives both to an agent, for as long as its run goes on.
pub const GIVEN_SERVER: &str = "GROVE_SERVER";
pub const GIVEN_TOKEN: &str = "GROVE_TOKEN";
/// What that computer is called.
pub const GIVEN_NAME: &str = "home";
