use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};

use service::{RandomSource, ServiceError};

/// The characters of an item key, Crockford's base32: a random byte picks the one at its low five bits.
const ALPHABET: &[u8] = b"0123456789abcdefghjkmnpqrstvwxyz";

/// Has new items draw the keys it was given, in order, and fails once they run out.
#[derive(Debug, Default)]
pub struct ScriptedKeys(Mutex<VecDeque<u8>>);

impl ScriptedKeys {
    /// Adds keys after the ones not yet drawn.
    pub fn push(&self, keys: &[&str]) {
        let bytes = keys
            .iter()
            .flat_map(|key| key.bytes())
            .filter_map(|character| ALPHABET.iter().position(|one| *one == character))
            .filter_map(|place| u8::try_from(place).ok());
        self.0.lock().unwrap_or_else(PoisonError::into_inner).extend(bytes);
    }
}

impl RandomSource for ScriptedKeys {
    fn fill(&self, bytes: &mut [u8]) -> Result<(), ServiceError> {
        let mut left = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        for byte in bytes {
            *byte = left
                .pop_front()
                .ok_or_else(|| ServiceError::RandomSource("the keys ran out".to_owned()))?;
        }
        Ok(())
    }
}
