//! What `grove-telegram --describe` prints is what `grove` reads.

use googletest::prelude::*;
use serde_json::json;

#[gtest]
fn grove_reads_what_it_says_of_itself() {
    // It has no `url` yet, and so no page.
    let expected = json!({"scope": "person", "serves": true, "status": false, "page": false});

    grove_testing::expect_says("telegram", &expected);
}
