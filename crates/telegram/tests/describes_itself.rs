//! What `grove-telegram --describe` prints is what `grove` reads.

use googletest::prelude::*;

#[gtest]
fn grove_reads_what_it_says_of_itself() {
    let says = grove_testing::describe("telegram");

    expect_eq!(says["scope"], "person");
    expect_eq!(says["serves"], true);
    expect_eq!(says["status"], false);
    // It has no `url` yet.
    expect_eq!(says["page"], false);
}
