//! The credential for the local server: the owner's token that `grove upheap setup` keeps in the keychain. Every other
//! server is reached with the personal token in `UPHEAP_TOKEN`, made on the web app's Account page.

#[cfg(any(target_os = "macos", test))]
mod security_tool;
pub mod store;

use std::sync::Arc;

pub use store::{KeychainStore, MemoryTokenStore, TokenStore};

#[derive(Debug, thiserror::Error)]
pub enum TokenStoreError {
    /// There's no keychain to use, or it refused access. The CLI never falls back to a plain file.
    #[error("can't use the system keychain to read the local server's token")]
    Unavailable(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// There is no credential for `server`: `UPHEAP_TOKEN` is unset, and the server isn't the local one with a token kept.
#[derive(Debug, thiserror::Error)]
#[error("no token for {server}")]
pub struct NoCredential {
    pub server: String,
}

/// The owner's token for the local server, if the keychain holds one.
pub async fn load_local_token(store: &Arc<dyn TokenStore>) -> Result<Option<String>, TokenStoreError> {
    let store = Arc::clone(store);
    tokio::task::spawn_blocking(move || store.local_token())
        .await
        .map_err(|err| TokenStoreError::Unavailable(Box::new(err)))?
}

/// The name to give a machine called `hostname`, which is what the server accepts: control characters removed,
/// trimmed, and cut to 64 characters. `None` when nothing is left. The server refuses a name that isn't clean, so the
/// CLI makes sure it is rather than fail over a label.
pub fn device_name(hostname: &str) -> Option<String> {
    let printable: String = hostname.chars().filter(|c| !c.is_control()).collect();
    let cut: String = printable.trim().chars().take(DEVICE_NAME_MAX_CHARS).collect();
    let name = cut.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// The longest device name the server accepts (`domain::device_name::DeviceName`), in characters.
const DEVICE_NAME_MAX_CHARS: usize = 64;

#[cfg(test)]
mod tests {
    use googletest::prelude::*;

    use super::*;

    #[gtest]
    fn a_hostname_is_trimmed() {
        expect_that!(device_name("  ada-laptop.local \t"), some(eq("ada-laptop.local")));
    }

    #[gtest]
    fn control_characters_are_removed() {
        expect_that!(device_name("ada\nlaptop"), some(eq("adalaptop")));
        expect_that!(device_name("\u{7}ada\u{1b}[31m"), some(eq("ada[31m")));
    }

    #[gtest]
    fn a_long_hostname_is_cut_to_64_characters() {
        let name = device_name(&"é".repeat(100));

        expect_that!(name, some(eq(&"é".repeat(64))));
    }

    #[gtest]
    fn the_cut_is_trimmed_again() {
        let hostname = format!("{} tail", "a".repeat(63));

        expect_that!(device_name(&hostname), some(eq(&"a".repeat(63))));
    }

    #[gtest]
    fn a_blank_hostname_is_no_name() {
        expect_that!(device_name(""), none());
        expect_that!(device_name(" \n\t "), none());
    }
}
