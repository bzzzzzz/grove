//! `grove classify review`: the choices typed on its input, and a shell script as the editor.

mod common;

use common::{Output, Setup, answer, files, grove, with};
use googletest::prelude::*;
use serde_json::{Value, json};
use std::fs;
use std::process::Command;

const FILED: &str = "Crafts/Bag Handles/Handle v4";

/// A graph where the one capture got this answer.
fn answered(answer: &Value) -> Setup {
    let setup = Setup::answering(answer);
    setup.turn_on();
    setup.classify(&["run"]);
    setup
}

fn unsure() -> Setup {
    answered(&with(&[("sure", json!(false))]))
}

fn review(setup: &Setup, typed: &str) -> Output {
    let output = setup.classify_with(&["review"], typed);
    assert_eq!((output.code, output.err.as_str()), (Some(0), ""), "{}", output.out);
    output
}

/// `sed` commands as the editor.
fn edit_by(setup: &Setup, commands: &str) {
    setup.write(
        "edit.sh",
        &format!("cp \"$1\" \"$SEEN/opened\"; sed -i.bak {commands} \"$1\""),
    );
}

#[gtest]
fn accepting_a_filing_confirms_it() {
    let setup = answered(&answer());

    let output = review(&setup, "a\n");
    let again = review(&setup, "");

    expect_that!(
        output.out,
        contains_substring("1 of 1   Inbox/scan0042  ->  Crafts/Bag Handles/Handle v4\n")
    );
    expect_that!(
        output.out,
        contains_substring("\"template\"   material: \"3 mm leather\"\n")
    );
    expect_that!(output.out, contains_substring("why: \"It says so.\"\n"));
    let record = setup.get(FILED);
    expect_eq!(record["fields"], json!({"material": "3 mm leather"}));
    expect_eq!(record["origin"].get("unconfirmed"), None);
    expect_eq!(again.out, "Nothing to review.\n");
}

#[gtest]
fn accepting_an_unsure_answer_files_it() {
    let setup = unsure();

    review(&setup, "a\n");

    let record = setup.get(FILED);
    expect_eq!(record["type"], json!("template"));
    expect_eq!(record["fields"], json!({"material": "3 mm leather"}));
    expect_eq!(record["origin"].get("unconfirmed"), None);
}

#[gtest]
fn sending_back_undoes_the_filing_and_keeps_the_answer() {
    let setup = answered(&answer());

    review(&setup, "b\n");

    expect_eq!(setup.get(FILED)["path"], json!("Inbox/scan0042"));
    let text = fs::read_to_string(setup.path("graph/Inbox/scan0042.txt")).unwrap_or_default();
    expect_eq!(text, "Bag handle v4, 3 mm leather");
    let record = setup.get("Inbox/scan0042");
    expect_eq!(record.get("type"), None);
    expect_eq!(record["fields"].get("material"), None);
    expect_eq!(record["fields"]["classify"]["state"], json!("unsure"));
    expect_eq!(record["fields"]["classify"]["why"], json!("It says so."));

    // It isn't filed again by itself, and can still be accepted.
    let run = setup.classify(&["run"]);
    expect_that!(run.out, starts_with("0 filed"));
    review(&setup, "a\n");
    expect_eq!(setup.get(FILED)["type"], json!("template"));
}

#[gtest]
fn what_the_person_changed_by_hand_stays_theirs_when_sent_back_and_filed_again() {
    let setup = answered(&with(&[("fields", json!({"material": "leather", "count": 2}))]));
    let metadata = setup.path("graph").join(format!("{FILED}.txt.toml"));
    let text = fs::read_to_string(&metadata).expect("the metadata is there");
    fs::write(&metadata, text.replace("material = \"leather\"", "material = \"felt\"")).expect("it is written");

    let sent = review(&setup, "b\n");
    let back = setup.get("Inbox/scan0042");
    review(&setup, "a\n");

    expect_that!(
        sent.out,
        contains_substring("material stays, as it was changed since: \"felt\"")
    );
    expect_that!(back["fields"]["material"].to_string(), contains_substring("felt"));
    expect_eq!(back["fields"].get("count"), None);
    expect_eq!(setup.get(FILED)["fields"], json!({"material": "felt", "count": 2}));
}

#[gtest]
fn a_list_the_agent_wrote_is_taken_out_though_it_is_stored_in_another_order() {
    let setup = answered(&with(&[("fields", json!({"tags": ["leather", "felt"], "count": 2.0}))]));
    let filed = setup.get(FILED);

    review(&setup, "b\n");

    expect_eq!(filed["fields"]["tags"], json!(["felt", "leather"]));
    let back = setup.get("Inbox/scan0042");
    expect_eq!(back["fields"].get("tags"), None);
    expect_eq!(back["fields"].get("count"), None);
}

#[gtest]
fn a_correction_writes_what_the_person_makes_of_it() {
    let setup = answered(&with(&[("fields", json!({"material": "leather", "count": 2}))]));
    edit_by(
        &setup,
        "-e 's/^place = .*/place = \"Crafts\"/' -e 's/^name = .*/name = \"Strap\"/' -e 's/leather/felt/' -e '/^count/d'",
    );

    review(&setup, "c\n");

    let opened = fs::read_to_string(setup.path("opened")).unwrap_or_default();
    expect_that!(opened, contains_substring("place = \"Crafts/Bag Handles\"\n"));
    expect_that!(opened, contains_substring("#   Books\n"));
    let record = setup.get("Crafts/Strap");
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

    review(&setup, "c\n");

    // A value whose field isn't declared in the inbox is shown as `grove` keeps it.
    expect_that!(
        setup.get(FILED)["fields"]["material"].to_string(),
        contains_substring("wool")
    );
}

#[gtest]
fn closing_the_editor_with_nothing_changed_writes_nothing() {
    let setup = unsure();
    edit_by(&setup, "-e ''");
    let before = files(&setup.path("graph"));

    let output = review(&setup, "c\nq\n");

    expect_that!(output.out, contains_substring("Nothing was changed."));
    expect_that!(files(&setup.path("graph")), eq(&before));
}

#[gtest]
fn a_correction_that_is_refused_can_be_gone_on_with() {
    let setup = unsure();
    setup.write(
        "edit.sh",
        "if [ -e \"$SEEN/second\" ]; then sed -i.bak 's/Nowhere/Books/; s/template//; /^material/d' \"$1\"\n\
         else touch \"$SEEN/second\"; sed -i.bak 's/^place = .*/place = \"Nowhere\"/' \"$1\"; fi\n",
    );

    let output = review(&setup, "c\nc\n");

    expect_that!(output.out, contains_substring("nothing is named \"Nowhere\""));
    let record = setup.get("Books/Handle v4");
    expect_eq!(record["path"], json!("Books/Handle v4"));
    expect_eq!(record.get("type"), None);
}

#[gtest]
fn a_correction_outlives_an_editor_that_fails() {
    let setup = unsure();
    setup.write(
        "edit.sh",
        "echo x >> \"$SEEN/times\"; case $(wc -l < \"$SEEN/times\") in\n\
         *1) sed -i.bak 's/^place = .*/place = \"Nowhere\"/' \"$1\";;\n\
         *2) exit 1;;\n\
         *) cp \"$1\" \"$SEEN/opened\";; esac\n",
    );

    let output = review(&setup, "c\nc\nc\nq\n");

    expect_that!(output.out, contains_substring("cannot run the editor"));
    let opened = fs::read_to_string(setup.path("opened")).unwrap_or_default();
    expect_that!(opened, contains_substring("place = \"Nowhere\""));
}

#[gtest]
fn a_failed_capture_can_be_corrected_or_tried_again() {
    let fail = || answered(&with(&[("place", json!("Taxes"))]));
    let (corrected, retried) = (fail(), fail());
    edit_by(&corrected, "-e 's/^place = .*/place = \"Books\"/'");
    retried.write("agent.sh", &format!("#!/bin/sh\ncat <<'END'\n{}\nEND\n", answer()));

    // Accepting isn't offered, so it is asked again.
    review(&corrected, "a\nc\n");
    let output = review(&retried, "r\n");

    expect_eq!(corrected.get("Books/scan0042")["path"], json!("Books/scan0042"));
    expect_that!(
        output.out,
        contains_substring("filed   Inbox/scan0042 -> Crafts/Bag Handles/Handle v4\n")
    );
    expect_eq!(retried.get(FILED)["fields"]["classify"]["state"], json!("filed"));
}

#[gtest]
fn filings_come_first_and_skipping_or_ending_changes_nothing() {
    let setup = unsure();
    setup.write(
        "agent.sh",
        &format!(
            "#!/bin/sh\ncat <<'END'\n{}\nEND\n",
            with(&[("place", json!("Books")), ("type", Value::Null), ("fields", json!({}))])
        ),
    );
    setup.write("graph/Inbox/z.txt", "z");
    setup.classify(&["run"]);
    setup.write("graph/Inbox/new.txt", "not looked at");
    let before = files(&setup.path("graph"));

    let skipped = review(&setup, "s\ns\n");
    let ended = review(&setup, "");

    let place = |text: &str| skipped.out.find(text).unwrap_or(usize::MAX);
    expect_that!(
        place("1 of 2   Inbox/z  ->  Books/Handle v4"),
        lt(place("2 of 2   Inbox/scan0042"))
    );
    expect_that!(
        skipped.out,
        ends_with("1 in the inbox not looked at yet. To file them: grove classify run\n")
    );
    expect_that!(ended.out, not(contains_substring("2 of 2")));
    expect_that!(files(&setup.path("graph")), eq(&before));
}

#[gtest]
fn a_filing_that_changed_while_the_editor_was_open_is_not_written_over() {
    let setup = answered(&answer());
    let metadata = setup.path("graph").join(format!("{FILED}.txt.toml"));
    setup.write(
        "edit.sh",
        &format!("sed -i.bak 's/3 mm leather/wool/' \"$1\"; sed -i.bak 's/^material.*/material = \"felt\"/' {metadata:?}; rm -f {metadata:?}.bak"),
    );

    let output = review(&setup, "c\nq\n");

    expect_that!(output.out, contains_substring("has changed since"));
    expect_that!(output.out, contains_substring("This is what you had written:"));
    expect_that!(output.out, contains_substring("material = \"wool\""));
    expect_eq!(setup.get(FILED)["fields"]["material"], json!("felt"));
}

#[gtest]
fn a_filing_beside_a_file_of_its_name_is_still_found() {
    let setup = answered(&with(&[("name", json!("clip"))]));
    fs::write(setup.path("graph/Crafts/Bag Handles/clip.pdf"), "beside").expect("it is written");

    review(&setup, "b\n");

    expect_eq!(setup.path("graph/Inbox/scan0042.txt").exists(), true);
    expect_eq!(setup.path("graph/Crafts/Bag Handles/clip.pdf").exists(), true);
    let check = Command::new(grove())
        .arg("--graph")
        .arg(setup.path("graph"))
        .arg("check")
        .output()
        .expect("grove runs");
    let check: Value = serde_json::from_slice(&check.stdout).unwrap_or_default();
    expect_eq!(check["problems"], json!([]));
}
