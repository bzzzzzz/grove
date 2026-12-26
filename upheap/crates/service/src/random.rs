//! Where item keys get their randomness, which the caller gives, like the clock.
//!
//! Secrets (session and personal tokens) don't come from here: they always use a generator the system seeds.

use crate::ServiceError;

/// Random bytes for item keys.
pub trait RandomSource: Send + Sync {
    /// Fills `bytes` with random bytes, or fails with [`ServiceError::RandomSource`].
    fn fill(&self, bytes: &mut [u8]) -> Result<(), ServiceError>;
}

/// The operating system's random source.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemRandom;

impl RandomSource for SystemRandom {
    fn fill(&self, bytes: &mut [u8]) -> Result<(), ServiceError> {
        getrandom::fill(bytes).map_err(|e| ServiceError::RandomSource(e.to_string()))
    }
}
