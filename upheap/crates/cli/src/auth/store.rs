//! Where the credential for the local server is kept: the OS keychain.

use super::TokenStoreError;
#[cfg(target_os = "macos")]
use super::security_tool::SecurityTool;

/// Reads the owner's token for the local server that Grove runs.
pub trait TokenStore: Send + Sync {
    /// The owner's token for the local server that Grove runs, which `grove upheap setup` keeps, or `None` when there
    /// is none, or this store doesn't look.
    fn local_token(&self) -> Result<Option<String>, TokenStoreError>;
}

/// The OS keychain. On macOS it's reached through the system's `security` tool, not from this process, so the entry
/// doesn't belong to one build of `upheap` ([`super::security_tool`]); elsewhere there is nothing to read.
pub struct KeychainStore;

/// Where `grove upheap setup` keeps the owner's token for the local server: the generic password `grove-upheap` holds
/// for `token`, in the macOS keychain.
#[cfg(target_os = "macos")]
const LOCAL_TOKEN_SERVICE: &str = "grove-upheap";
#[cfg(target_os = "macos")]
const LOCAL_TOKEN_ACCOUNT: &str = "token";

impl TokenStore for KeychainStore {
    #[cfg(target_os = "macos")]
    fn local_token(&self) -> Result<Option<String>, TokenStoreError> {
        SecurityTool::system()
            .find(LOCAL_TOKEN_SERVICE, LOCAL_TOKEN_ACCOUNT)
            .map(|token| {
                token
                    .map(|token| token.trim().to_owned())
                    .filter(|token| !token.is_empty())
            })
            .map_err(|err| TokenStoreError::Unavailable(err.into()))
    }

    #[cfg(not(target_os = "macos"))]
    fn local_token(&self) -> Result<Option<String>, TokenStoreError> {
        Ok(None)
    }
}

/// The local token in memory, for tests and for programs that embed the CLI.
#[derive(Default)]
pub struct MemoryTokenStore {
    local: Option<String>,
}

impl MemoryTokenStore {
    /// A store that holds `token` as the owner's token for the local server.
    pub fn with_local_token(token: impl Into<String>) -> Self {
        Self {
            local: Some(token.into()),
        }
    }
}

impl TokenStore for MemoryTokenStore {
    fn local_token(&self) -> Result<Option<String>, TokenStoreError> {
        Ok(self.local.clone())
    }
}
