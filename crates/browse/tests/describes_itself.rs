//! What `grove-browse --describe` prints is what `grove` reads.

use googletest::prelude::*;
use serde_json::json;

#[gtest]
fn grove_reads_what_it_says_of_itself() {
    // Whoever shows the page opens it in the browser too, so it has no action for that.
    let expected = json!({"scope": "person", "serves": true, "status": false, "page": true, "actions": []});

    grove_testing::expect_says("browse", &expected);
}
