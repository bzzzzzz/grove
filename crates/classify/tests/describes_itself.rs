//! What `grove-classify --describe` prints is what `grove` reads.

use googletest::prelude::*;
use serde_json::Value;
use std::path::Path;
use std::process::Command;

#[gtest]
fn grove_reads_what_it_says_of_itself() {
    let home = tempfile::tempdir().expect("a folder");
    let grove = Path::new(env!("CARGO_BIN_EXE_grove-classify")).with_file_name("grove");
    assert!(grove.exists(), "build grove first: cargo build -p grove");

    let output = Command::new(grove)
        .arg("extensions")
        .env("HOME", home.path())
        // Not the real Keychain.
        .env("GROVE_SECURITY", "/usr/bin/false")
        .output()
        .expect("grove runs");
    let listed: Vec<Value> = serde_json::from_slice(&output.stdout).expect("JSON");
    let own = listed
        .iter()
        .find(|one| one["name"] == "classify")
        .expect("it is listed");

    let says = &own["description"];
    expect_eq!(says["scope"], "graph");
    expect_eq!(says["serves"], true);
    expect_eq!(says["status"], true);
    expect_eq!(says["page"], true);
    // Its page does what the review in a terminal does.
    expect_eq!(says["actions"], serde_json::json!([]));
}
