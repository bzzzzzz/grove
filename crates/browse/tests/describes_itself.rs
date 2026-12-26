//! What `grove-browse --describe` prints is what `grove` reads.

use googletest::prelude::*;

#[gtest]
fn grove_reads_what_it_says_of_itself() {
    let says = grove_testing::describe("browse");

    expect_eq!(says["scope"], "person");
    expect_eq!(says["serves"], true);
    expect_eq!(says["status"], false);
    expect_eq!(says["page"], true);
    // Whoever shows the page opens it in the browser too.
    expect_eq!(says["actions"], serde_json::json!([]));
}
