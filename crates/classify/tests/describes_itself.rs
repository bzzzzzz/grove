//! What `grove-classify --describe` prints is what `grove` reads.

use googletest::prelude::*;
use serde_json::json;

#[gtest]
fn grove_reads_what_it_says_of_itself() {
    // Its page does what the review in a terminal does, so it has no action for that.
    let expected = json!({"scope": "graph", "serves": true, "status": true, "page": true, "actions": []});

    grove_testing::expect_says("classify", &expected);
}
