//! `grove classify on` and `run`: what becomes of what is in the inbox.

mod common;

use common::{Output, Setup, answer, files, with};
use googletest::prelude::*;
use serde_json::{Value, json};
use std::fs;
use std::process::Command;

/// A graph that is set up, with `Inbox/scan0042.txt` the only capture.
fn on(agent: &str) -> Setup {
    let setup = Setup::new(agent);
    setup.turn_on();
    setup
}

fn on_answering(answer: &Value) -> Setup {
    on(&format!("cat <<'END'\n{answer}\nEND"))
}

fn last_line(output: &Output) -> &str {
    output.out.lines().last().unwrap_or_default()
}

#[gtest]
fn a_sure_answer_files_the_capture_unconfirmed() {
    let setup = on_answering(&answer());

    let output = setup.classify(&["run"]);

    expect_eq!(output.err, "");
    expect_eq!(output.code, Some(0));
    expect_eq!(
        output.out,
        "filed   Inbox/scan0042 -> Crafts/Bag Handles/Handle v4\n1 filed, 0 not sure, 0 failed, 0 left waiting\n"
    );
    expect_eq!(
        fs::read_to_string(setup.path("graph/Crafts/Bag Handles/Handle v4.txt")).unwrap_or_default(),
        "Bag handle v4, 3 mm leather"
    );
    expect_eq!(setup.path("graph/Inbox/scan0042.txt").exists(), false);
    let filed = setup.get("Crafts/Bag Handles/Handle v4");
    expect_eq!(filed["type"], json!("template"));
    expect_eq!(filed["fields"]["material"], json!("3 mm leather"));
    let said = &filed["fields"]["classify"];
    expect_eq!(said["state"], json!("filed"));
    expect_eq!(said["why"], json!("It says so."));
    expect_eq!(said["came_as"], json!("scan0042"));
    let unconfirmed = filed["origin"]["unconfirmed"].to_string();
    for part in ["type", "material", "parent"] {
        expect_that!(unconfirmed, contains_substring(part));
    }
    expect_eq!(filed["problems"], json!([]));
}

#[gtest]
fn an_unsure_answer_stays_with_the_capture_in_the_inbox() {
    let setup = on_answering(&with(&[("sure", json!(false))]));

    let output = setup.classify(&["run"]);
    let again = setup.classify(&["run"]);

    expect_eq!(last_line(&output), "0 filed, 1 not sure, 0 failed, 0 left waiting");
    let capture = setup.get("Inbox/scan0042");
    expect_eq!(capture["fields"]["classify"]["state"], json!("unsure"));
    let kept: Value =
        serde_json::from_str(capture["fields"]["classify"]["answer"].as_str().unwrap_or_default()).unwrap_or_default();
    expect_eq!(kept["place"], json!("Crafts/Bag Handles"));
    expect_eq!(capture.get("type"), None);
    // It isn't waiting any more.
    expect_eq!(last_line(&again), "0 filed, 0 not sure, 0 failed, 0 left waiting");
}

#[gtest]
fn no_place_that_fits_leaves_it_in_the_inbox() {
    let setup = on_answering(&with(&[("place", Value::Null), ("type", Value::Null)]));

    setup.classify(&["run"]);

    expect_eq!(
        setup.get("Inbox/scan0042")["fields"]["classify"]["state"],
        json!("unsure")
    );
}

#[gtest]
fn an_answer_that_cannot_be_used_fails_the_capture_until_it_is_tried_again() {
    let setup = on_answering(&with(&[("place", json!("Taxes"))]));

    let output = setup.classify(&["run"]);
    let failed = setup.get("Inbox/scan0042");
    setup.write("agent.sh", &format!("#!/bin/sh\ncat <<'END'\n{}\nEND\n", answer()));
    let again = setup.classify(&["run"]);
    let by_name = setup.classify(&["run", "Inbox/scan0042"]);

    expect_eq!(last_line(&output), "0 filed, 0 not sure, 1 failed, 0 left waiting");
    expect_eq!(failed["fields"]["classify"]["state"], json!("failed"));
    expect_eq!(
        failed["fields"]["classify"]["why"],
        json!("\"Taxes\" is not one of the places")
    );
    expect_eq!(last_line(&again), "0 filed, 0 not sure, 0 failed, 0 left waiting");
    expect_eq!(last_line(&by_name), "1 filed, 0 not sure, 0 failed, 0 left waiting");
}

#[gtest]
fn an_agent_that_cannot_run_ends_the_run_and_marks_nothing() {
    let setup = on("echo 'Not logged in'; exit 1");
    let before = files(&setup.path("graph"));

    let output = setup.classify(&["run"]);

    expect_eq!(output.code, Some(5));
    expect_that!(output.err, contains_substring("Not logged in"));
    // Why it ended is kept beside the graph, for the review.
    fs::remove_file(setup.path("graph/.typed-graph/classify-last-run")).expect("the file is there");
    expect_that!(files(&setup.path("graph")), eq(&before));
}

#[gtest]
fn a_capture_the_person_moves_or_changes_meanwhile_is_left_alone() {
    let answering = format!("cat <<'END'\n{}\nEND", answer());
    let moved = on(&format!(
        "mv \"$SEEN/graph/Inbox/scan0042.txt\" \"$SEEN/graph/Books/mine.txt\"; {answering}"
    ));
    let changed = on(&format!("echo more >> \"$SEEN/graph/Inbox/scan0042.txt\"; {answering}"));

    let after_move = moved.classify(&["run"]);
    let after_change = changed.classify(&["run"]);

    expect_eq!(last_line(&after_move), "0 filed, 0 not sure, 0 failed, 1 left waiting");
    expect_eq!(after_move.code, Some(0));
    expect_eq!(moved.get("Books/mine")["fields"], json!({}));
    expect_eq!(
        last_line(&after_change),
        "0 filed, 0 not sure, 0 failed, 1 left waiting"
    );
    expect_eq!(changed.get("Inbox/scan0042")["fields"], json!({}));
}

#[gtest]
fn a_name_already_taken_gets_a_number_and_another_extension_does_not() {
    let setup = on_answering(&with(&[("name", json!("handle V3"))]));
    setup.write("graph/Crafts/Bag Handles/Handle v3 2.txt", "taken too");
    fs::remove_file(setup.path("graph/Inbox/scan0042.txt")).expect("the file is there");
    setup.write("graph/Inbox/a.txt", "first");
    setup.write("graph/Inbox/b.txt", "second");

    let output = setup.classify(&["run"]);

    // `Handle v3.pdf` is there already.
    expect_that!(
        output.out,
        contains_substring("filed   Inbox/a -> Crafts/Bag Handles/handle V3.txt\n")
    );
    expect_that!(
        output.out,
        contains_substring("filed   Inbox/b -> Crafts/Bag Handles/handle V3 3\n")
    );
    let content =
        |name: &str| fs::read_to_string(setup.path("graph/Crafts/Bag Handles").join(name)).unwrap_or_default();
    expect_eq!(content("Handle v3.pdf"), "v3");
    expect_eq!(content("Handle v3 2.txt"), "taken too");
    expect_eq!(content("handle V3.txt"), "first");
    expect_eq!(content("handle V3 3.txt"), "second");
}

#[gtest]
fn a_second_capture_of_a_name_is_filed_beside_the_first() {
    let setup = on_answering(&with(&[("name", Value::Null)]));

    setup.classify(&["run"]);
    setup.write("graph/Inbox/scan0042.txt", "another");
    let second = setup.classify(&["run"]);

    expect_that!(
        second.out,
        contains_substring("filed   Inbox/scan0042 -> Crafts/Bag Handles/scan0042 2\n")
    );
    expect_eq!(setup.get("Crafts/Bag Handles/scan0042 2")["type"], json!("template"));
    let first = fs::read_to_string(setup.path("graph/Crafts/Bag Handles/scan0042.txt")).unwrap_or_default();
    expect_eq!(first, "Bag handle v4, 3 mm leather");
}

#[gtest]
fn what_the_person_wrote_on_a_capture_holds() {
    let setup = on(&format!(
        "cat > \"$SEEN/question\"; cat <<'END'\n{}\nEND",
        with(&[
            ("type", json!("part")),
            ("fields", json!({"material": "leather", "count": 2})),
        ])
    ));
    setup.write(
        "graph/Inbox/scan0042.txt.toml",
        "type = \"template\"\nmaterial = \"felt, I measured it\"\n",
    );

    setup.classify(&["run"]);

    let filed = setup.get("Crafts/Bag Handles/Handle v4");
    expect_eq!(filed["type"], json!("template"));
    expect_eq!(filed["fields"]["material"], json!("felt, I measured it"));
    expect_eq!(filed["fields"]["count"], json!(2));
    let question = fs::read_to_string(setup.path("question")).unwrap_or_default();
    expect_that!(
        question,
        contains_substring("\"material\":\"felt, I measured it\",\"type\":\"template\"}")
    );
}

#[gtest]
fn what_is_left_of_a_file_dragged_out_is_neither_filed_nor_taken_for_a_new_one() {
    let setup = on_answering(&with(&[("sure", json!(false))]));
    setup.classify(&["run"]);
    fs::rename(
        setup.path("graph/Inbox/scan0042.txt"),
        setup.path("graph/Books/mine.txt"),
    )
    .expect("it moves");

    let leftover = setup.classify(&["run"]);
    setup.write("graph/Inbox/scan0042.txt", "a new one");
    let new = setup.classify(&["run"]);
    let after = setup.classify(&["run"]);

    expect_that!(leftover.out, contains_substring("moved out; delete it"));
    expect_eq!(last_line(&leftover), "0 filed, 0 not sure, 0 failed, 1 left waiting");
    expect_eq!(last_line(&new), "0 filed, 1 not sure, 0 failed, 0 left waiting");
    expect_eq!(last_line(&after), "0 filed, 0 not sure, 0 failed, 0 left waiting");
}

#[gtest]
fn a_note_is_answered_once_though_the_answer_is_written_in_it() {
    let setup = on_answering(&with(&[("sure", json!(false))]));
    setup.write("graph/Inbox/note.md", "# A note");

    let first = setup.classify(&["run"]);
    let second = setup.classify(&["run"]);

    expect_eq!(last_line(&first), "0 filed, 2 not sure, 0 failed, 0 left waiting");
    expect_eq!(last_line(&second), "0 filed, 0 not sure, 0 failed, 0 left waiting");
}

#[gtest]
fn a_capture_the_agent_cannot_take_does_not_stop_the_others() {
    let setup = on(&format!(
        "[ -e a.txt ] && echo 'Prompt is too long' && exit 1; cat <<'END'\n{}\nEND",
        answer()
    ));
    setup.write("graph/Inbox/a.txt", "too long");

    let output = setup.classify(&["run"]);

    expect_eq!(last_line(&output), "1 filed, 0 not sure, 1 failed, 0 left waiting");
    let why = setup.get("Inbox/a")["fields"]["classify"]["why"].to_string();
    expect_that!(why, contains_substring("Prompt is too long"));
}

#[gtest]
fn a_folder_is_filed_whole_unless_something_in_it_changes_meanwhile() {
    let answering = format!("cat <<'END'\n{}\nEND", answer());
    let still = on(&answering);
    let changed = on(&format!("echo new > \"$SEEN/graph/Inbox/Set/new.txt\"; {answering}"));
    for setup in [&still, &changed] {
        fs::remove_file(setup.path("graph/Inbox/scan0042.txt")).expect("the file is there");
        setup.write("graph/Inbox/Set/a.txt", "a");
    }

    let filed = still.classify(&["run"]);
    let left = changed.classify(&["run"]);

    expect_eq!(last_line(&filed), "1 filed, 0 not sure, 0 failed, 0 left waiting");
    expect_eq!(still.path("graph/Crafts/Bag Handles/Handle v4/a.txt").exists(), true);
    expect_eq!(last_line(&left), "0 filed, 0 not sure, 0 failed, 1 left waiting");
}

#[gtest]
fn a_file_still_being_written_is_left_for_the_next_run() {
    let setup = on_answering(&answer());
    let growing = setup.path("graph/Inbox/scan0042.txt");
    let mut writer = Command::new("sh")
        .args([
            "-c",
            "for i in 1 2 3 4 5 6 7 8 9 10; do echo more >> \"$0\"; sleep 0.5; done",
        ])
        .arg(&growing)
        .spawn()
        .expect("sh runs");

    let output = setup.classify(&["run"]);

    writer.wait().expect("it ends");
    expect_eq!(last_line(&output), "0 filed, 0 not sure, 0 failed, 1 left waiting");
    expect_eq!(setup.get("Inbox/scan0042")["fields"], json!({}));
}

#[gtest]
fn a_capture_that_tg_cannot_name_does_not_stop_the_others() {
    let setup = on_answering(&answer());
    setup.write("graph/Inbox/poster.psd", "a");
    setup.write("graph/Inbox/poster/notes.txt", "b");

    let output = setup.classify(&["run"]);

    expect_eq!(output.code, Some(0));
    expect_eq!(last_line(&output), "1 filed, 0 not sure, 0 failed, 2 left waiting");
}

#[gtest]
fn on_makes_what_is_missing_and_nothing_twice() {
    let setup = Setup::answering(&answer());
    fs::remove_dir_all(setup.path("graph/Inbox")).expect("the inbox is there");

    let before_on = setup.classify(&["run"]);
    let first = setup.classify(&["on"]);
    let made = files(&setup.path("graph"));
    let second = setup.classify(&["on"]);

    expect_eq!(before_on.code, Some(6));
    expect_that!(before_on.err, contains_substring("grove classify on"));
    expect_eq!(first.err, "");
    expect_eq!(first.code, Some(0));
    expect_eq!(setup.path("graph/Inbox").is_dir(), true);
    expect_eq!(second.code, Some(0));
    expect_that!(files(&setup.path("graph")), eq(&made));
}

#[gtest]
fn on_writes_nothing_when_the_agent_does_not_answer() {
    let setup = Setup::new("exit 1");
    let before = files(&setup.path("graph"));

    let output = setup.classify(&["on"]);

    expect_eq!(output.code, Some(5));
    expect_that!(files(&setup.path("graph")), eq(&before));
}

#[gtest]
fn a_place_is_given_with_its_description() {
    let setup = on("cat > \"$SEEN/question\"");
    setup.write(
        "graph/Crafts/Bag Handles/.node.toml",
        "description = \"Plain ones, 3 mm leather\"\n",
    );

    setup.ask("Inbox/scan0042");

    let question = fs::read_to_string(setup.path("question")).unwrap_or_default();
    expect_that!(
        question,
        contains_substring("\"description\":\"Plain ones, 3 mm leather\"")
    );
}

#[gtest]
fn what_is_inside_a_capture_is_not_taken_by_name() {
    let setup = on_answering(&answer());
    setup.write("graph/Inbox/Set/one.txt", "1");

    let output = setup.classify(&["run", "Inbox/Set/one"]);

    expect_eq!(output.code, Some(3));
    expect_that!(output.err, contains_substring("not directly in the inbox"));
}

#[gtest]
fn a_run_at_a_change_says_only_what_it_took() {
    let setup = on_answering(&answer());
    // Left behind by a file moved out of the inbox.
    setup.write("graph/Inbox/old.pdf.toml", "[classify]\nstate = \"unsure\"\n");

    let first = setup.classify(&["changed"]);
    let second = setup.classify(&["changed"]);

    expect_eq!((first.out.as_str(), first.err.as_str()), ("1 filed\n", ""));
    expect_eq!(
        (second.out.as_str(), second.err.as_str(), second.code),
        ("", "", Some(0))
    );
}

#[gtest]
fn the_review_says_why_the_last_run_ended_until_one_ends_well() {
    let setup = on("printf 'Not logged in\\033[2J'; exit 1");

    let failed = setup.classify(&["changed"]);
    let review = setup.classify(&["review"]);
    setup.write("agent.sh", &format!("#!/bin/sh\ncat <<'END'\n{}\nEND\n", answer()));
    setup.classify(&["changed"]);
    setup.write("graph/Inbox/next.txt", "x");
    let after = setup.classify(&["review"]);

    expect_eq!(failed.code, Some(5));
    expect_that!(review.out, contains_substring("1 in the inbox not looked at yet"));
    expect_that!(review.out, contains_substring("The last run ended early: the agent"));
    expect_that!(review.out, contains_substring("Not logged in\u{fffd}[2J"));
    expect_that!(after.out, contains_substring("1 in the inbox not looked at yet"));
    expect_that!(after.out, not(contains_substring("ended early")));
}

#[gtest]
fn a_run_at_a_change_prints_no_name_and_no_word_of_the_agent() {
    let setup = on(&format!(
        "echo 'secret aside' >&2\ncase $(ls) in\n\
         a.txt) cat <<'END'\n{}\nEND\n;;\nb.txt) cat <<'END'\n{}\nEND\n;;\nc.txt) echo 'secret answer';;\n\
         *) echo 'secret output'; echo 'secret: not signed in' >&2; exit 1;;\nesac",
        answer(),
        with(&[("sure", json!(false)), ("why", json!("a secret reason"))])
    ));
    fs::rename(setup.path("graph/Inbox/scan0042.txt"), setup.path("graph/Inbox/a.txt")).expect("it moves");
    setup.write("graph/Inbox/b.txt", "b");
    setup.write("graph/Inbox/c.txt", "c");
    setup.write("graph/Inbox/secret deed.txt", "d");

    let output = setup.classify(&["changed"]);

    expect_eq!(output.code, Some(5));
    expect_eq!(output.out, "1 filed, 1 not sure, 1 failed\n");
    expect_eq!(
        output.err,
        "grove classify: the agent failed. grove classify status says more\n"
    );
    // The detail is kept where the person looks, also what the agent said on its error output.
    let status = setup.classify(&["status"]);
    expect_that!(status.out, contains_substring("secret output"));
    expect_that!(status.out, contains_substring("secret: not signed in"));
}
