//! `grove classify review` and `list`: the choices typed on its input, and a shell script as the editor.

mod common;

use common::{Setup, answer, expect_template, files, suggestions, with};
use googletest::prelude::*;
use serde_json::{Value, json};
use std::fs;

const FILED: &str = "Crafts/Bag Handles/Handle v4";

/// A graph where the one capture got this answer.
fn answered(answer: &Value) -> Setup {
    let setup = Setup::answering(answer);
    setup.turn_on();
    let run = setup.classify(&["run"]);
    assert_eq!(run.code, Some(0), "{}", run.err);
    setup
}

fn list(setup: &Setup) -> Vec<Value> {
    let output = setup.classify(&["list"]);
    assert_eq!(output.code, Some(0), "{}", output.err);
    serde_json::from_str(&output.out).expect("JSON")
}

/// `sed` commands as the editor.
fn edit_by(setup: &Setup, commands: &str) {
    setup.write(
        "edit.sh",
        &format!("cp \"$1\" \"$SEEN/opened\"; sed -i.bak {commands} \"$1\""),
    );
}

#[gtest]
fn accepting_files_it_as_the_persons() {
    let setup = answered(&answer());

    let output = setup.review("a\n");
    let again = setup.review("");

    expect_that!(
        output.out,
        contains_substring("1 of 1   Inbox/scan0042.txt  ->  Crafts/Bag Handles/Handle v4.txt\n")
    );
    expect_that!(
        output.out,
        contains_substring("\"template\"   material: \"3 mm leather\"\n")
    );
    expect_that!(output.out, contains_substring("why: \"It says so.\"\n"));
    let record = setup.get(FILED);
    expect_template(&record);
    expect_eq!(record["origin"].get("unconfirmed"), None);
    expect_eq!(again.out, "Nothing to go over.\n");
}

#[gtest]
fn the_list_has_what_can_be_done_with_each() {
    let setup = answered(&answer());
    let failed = answered(&with(&[("place", json!("Taxes"))]));

    let item = list(&setup).remove(0);
    expect_eq!(item["id"], json!("Handle v4"));
    expect_eq!(item["path"], json!("Inbox/scan0042.txt"));
    expect_eq!(item["choices"], json!(["accept", "correct", "comment", "reject"]));
    expect_eq!(item["form"]["place"], json!("Crafts/Bag Handles"));
    expect_eq!(item["ours"], json!(true));
    let item = list(&failed).remove(0);
    expect_eq!(item["state"], json!("failed"));
    expect_eq!(item["choices"], json!(["correct", "comment", "reject"]));
    expect_eq!(item["heading"], json!("Inbox/scan0042.txt  ->  failed"));
    expect_eq!(item["problem"], Value::Null);
}

#[gtest]
fn rejecting_asks_first_and_deletes_the_capture() {
    let setup = answered(&answer());

    let kept = setup.review("r\nn\nq\n");
    expect_that!(
        kept.out,
        contains_substring("Delete Inbox/scan0042.txt and its suggestion? This can't be undone. [y/N]")
    );
    expect_eq!(setup.path("graph/Inbox/scan0042.txt").exists(), true);

    setup.review("r\ny\n");
    expect_eq!(setup.path("graph/Inbox/scan0042.txt").exists(), false);
    expect_eq!(suggestions(&setup), Vec::<Value>::new());
}

#[gtest]
fn a_correction_writes_what_the_person_makes_of_it() {
    let setup = answered(&with(&[("fields", json!({"material": "leather", "count": 2}))]));
    edit_by(
        &setup,
        "-e 's/^place = .*/place = \"Crafts\\/Straps\"/' -e 's/^name = .*/name = \"Strap\"/' -e 's/leather/felt/' -e '/^count/d'",
    );

    setup.review("c\na\n");

    let opened = fs::read_to_string(setup.path("opened")).unwrap_or_default();
    expect_that!(opened, contains_substring("place = \"Crafts/Bag Handles\"\n"));
    expect_that!(opened, contains_substring("#   Books\n"));
    // The folder wasn't there.
    let record = setup.get("Crafts/Straps/Strap");
    expect_eq!(record["type"], json!("template"));
    expect_eq!(record["fields"], json!({"material": "felt"}));
    expect_eq!(record["origin"].get("unconfirmed"), None);
}

#[gtest]
fn a_correction_replaces_also_what_a_person_wrote_before() {
    let setup = Setup::answering(&with(&[("sure", json!(false))]));
    setup.write("graph/Inbox/scan0042.txt.toml", "material = \"felt\"\n");
    setup.turn_on();
    setup.classify(&["run"]);
    edit_by(&setup, "-e 's/felt/wool/'");

    setup.review("c\na\n");

    expect_eq!(setup.get(FILED)["fields"]["material"], json!("wool"));
}

#[gtest]
fn closing_the_editor_with_nothing_changed_writes_nothing() {
    let setup = answered(&answer());
    edit_by(&setup, "-e ''");
    let before = files(&setup.path("graph"));

    let output = setup.review("c\nq\n");

    expect_that!(output.out, contains_substring("Nothing was changed."));
    expect_that!(files(&setup.path("graph")), eq(&before));
}

#[gtest]
fn a_correction_that_is_refused_can_be_gone_on_with() {
    let setup = answered(&answer());
    setup.write(
        "edit.sh",
        "echo x >> \"$SEEN/times\"; case $(wc -l < \"$SEEN/times\") in\n\
         *1) sed -i.bak 's/^count.*//; s/^material = .*/material = 5/' \"$1\";;\n\
         *2) exit 1;;\n\
         *) cp \"$1\" \"$SEEN/opened\"; sed -i.bak 's/^material = .*/material = \"wool\"/' \"$1\";; esac\n",
    );

    let output = setup.review("c\nc\nc\na\n");

    expect_that!(output.out, contains_substring("material takes a string"));
    expect_that!(output.out, contains_substring("cannot run the editor"));
    let opened = fs::read_to_string(setup.path("opened")).unwrap_or_default();
    expect_that!(opened, contains_substring("material = 5"));
    expect_eq!(setup.get(FILED)["fields"]["material"], json!("wool"));
}

#[gtest]
fn a_failed_capture_can_be_corrected_or_asked_about_again() {
    let fail = || answered(&with(&[("place", json!("Taxes"))]));
    let (corrected, retried) = (fail(), fail());
    edit_by(&corrected, "-e 's/^place = .*/place = \"Books\"/'");
    retried.write(
        "agent.sh",
        &format!("#!/bin/sh\ncat > \"$SEEN/question\"; cat <<'END'\n{}\nEND\n", answer()),
    );

    // Accepting isn't offered, so it is asked again.
    corrected.review("a\nc\na\n");
    let output = retried.review("t\na handle\na\n");

    expect_eq!(corrected.get("Books/scan0042")["path"], json!("Books/scan0042"));
    expect_that!(
        output.out,
        contains_substring("suggested  Inbox/scan0042.txt -> Crafts/Bag Handles/Handle v4.txt\n")
    );
    expect_that!(output.out, contains_substring("you said: \"a handle\"\n"));
    expect_that!(
        retried.read("question"),
        contains_substring("\"comments\":[\"a handle\"]")
    );
    expect_template(&retried.get(FILED));
}

#[gtest]
fn skipping_or_ending_changes_nothing() {
    let setup = answered(&with(&[("sure", json!(false))]));
    setup.write("graph/Inbox/z.txt", "z");
    setup.classify(&["run"]);
    setup.write("graph/Inbox/new.txt", "not looked at");
    let before = files(&setup.path("graph"));

    let skipped = setup.review("s\ns\n");
    let ended = setup.review("");

    expect_that!(skipped.out, contains_substring("1 of 2   Inbox/scan0042.txt  ->"));
    expect_that!(skipped.out, contains_substring("(not sure)"));
    expect_that!(skipped.out, contains_substring("2 of 2   Inbox/z.txt  ->"));
    expect_that!(
        skipped.out,
        ends_with("1 in the inbox not looked at yet. To have places suggested for them: grove classify run\n")
    );
    expect_that!(ended.out, not(contains_substring("2 of 2")));
    expect_that!(files(&setup.path("graph")), eq(&before));
}

#[gtest]
fn a_suggestion_of_another_kind_is_shown_change_by_change() {
    let setup = answered(&answer());
    let edits = json!({"title": "A thicker handle", "edits": [
        {"patch": {"path": "Books/Meyer"}, "diff": "@@ -1 +1 @@\n-Meyer\n+Meyer, 1570\n"},
    ]});
    setup.write("suggested.json", &edits.to_string());
    let made = std::process::Command::new(common::grove())
        .arg("--graph")
        .arg(setup.path("graph"))
        .args(["suggest", "--by", "Claude"])
        .stdin(fs::File::open(setup.path("suggested.json")).expect("the file is there"))
        .output()
        .expect("grove runs");
    expect_eq!(String::from_utf8_lossy(&made.stderr), "");

    let output = setup.review("s\na\n");

    expect_that!(output.out, contains_substring("2 of 2   A thicker handle: 1 change\n"));
    expect_that!(
        output.out,
        contains_substring("patch \"Books/Meyer.txt\": \"Meyer, 1570\"\n")
    );
    // Nobody is there to answer for it.
    let shown = output.out.split("2 of 2").nth(1).unwrap_or_default().to_owned();
    expect_that!(shown, not(contains_substring("[t]ell")));
    expect_eq!(setup.read("graph/Books/Meyer.txt"), "Meyer, 1570");
}
