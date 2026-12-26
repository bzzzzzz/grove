//! What `grove-classify --describe` prints is what `grove` reads.

use googletest::prelude::*;

#[gtest]
fn grove_reads_what_it_says_of_itself() {
    let says = grove_testing::describe("classify");

    expect_eq!(says["scope"], "graph");
    expect_eq!(says["serves"], true);
    expect_eq!(says["status"], true);
    expect_eq!(says["page"], true);
    // Its page does what the review in a terminal does.
    expect_eq!(says["actions"], serde_json::json!([]));
}
