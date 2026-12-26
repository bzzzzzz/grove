//! What the tests of Upheap's crates share: a clock and item keys that a test chooses, and a new graph.

mod clock;
mod graphs;
mod keys;

pub use clock::ManualClock;
pub use graphs::{ensure_no_problems, new_graph};
pub use keys::ScriptedKeys;
