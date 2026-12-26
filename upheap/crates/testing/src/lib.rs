//! What the tests of Upheap's crates share: a clock and item keys that a test chooses, the services on a new database,
//! and a new graph.

/// The start of a PNG file, which is all that is looked at to tell one.
pub const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4];

mod clock;
mod graphs;
mod keys;
mod server;

pub use clock::ManualClock;
pub use graphs::{ensure_no_problems, new_graph};
pub use keys::ScriptedKeys;
pub use server::{START, TestServices};
