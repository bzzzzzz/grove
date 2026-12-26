//! The owner's token, kept in the Keychain by `grove secret`. The `upheap` command line reads the same item.

use grove_person::{Fault, command, secret};
use std::path::{Path, PathBuf};

/// A token in place of the one kept, for a server on a throwaway graph (`upheap/README.md`, Develop).
const FROM_ENVIRONMENT: &str = "GROVE_UPHEAP_TOKEN";

/// What a failure to keep it or read it is one of.
const WHAT: &str = "the token";

/// Keeps the token, replacing the one kept.
pub fn store(grove: &Path, token: &str) -> Result<(), Fault> {
    secret::store(grove, WHAT, token)
}

/// The token to serve with and to ask the server with: `GROVE_UPHEAP_TOKEN`, else the one kept; `None` when there is
/// none.
pub fn token() -> Result<Option<String>, Fault> {
    match std::env::var(FROM_ENVIRONMENT) {
        Ok(token) => Ok(Some(token)),
        Err(_) => kept(&grove()?),
    }
}

/// The `grove` that ran this.
pub fn grove() -> Result<PathBuf, Fault> {
    command::grove("`grove upheap`")
}

/// The token kept in the Keychain, or `None` when there is none.
pub fn kept(grove: &Path) -> Result<Option<String>, Fault> {
    secret::read(grove, WHAT)
}
