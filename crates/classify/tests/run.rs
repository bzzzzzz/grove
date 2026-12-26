//! `grove classify on` and `run`: what becomes of what is in the inbox.

mod common;

use common::{Output, Setup, answer, comment, files, suggestions, with};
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
fn a_sure_answer_is_suggested_and_the_capture_is_not_touched() {
    let setup = on_answering(&answer());

    let output = setup.classify(&["run"]);
    let again = setup.classify(&["run"]);

    expect_eq!(output.err, "");
    expect_eq!(output.code, Some(0));
    expect_eq!(
        output.out,
        "suggested  Inbox/scan0042.txt -> Crafts/Bag Handles/Handle v4.txt\n\
         1 suggested, 0 not sure, 0 failed, 0 left waiting\n"
    );
    expect_eq!(last_line(&again), "0 suggested, 0 not sure, 0 failed, 0 left waiting");
    expect_eq!(setup.read("graph/Inbox/scan0042.txt"), "Bag handle v4, 3 mm leather");
    expect_eq!(setup.path("graph/Inbox/scan0042.txt.toml").exists(), false);
    expect_eq!(setup.path("graph/Crafts/Bag Handles/Handle v4.txt").exists(), false);
    let suggested = &suggestions(&setup)[0];
    expect_eq!(suggested["by"], json!("classify"));
    expect_eq!(suggested["why"], json!("It says so."));
    expect_eq!(suggested["sure"], json!(true));
    expect_eq!(suggested["problem"], Value::Null);
    let target = json!({"path": "Crafts/Bag Handles/Handle v4.txt"});
    expect_eq!(
        suggested["edits"],
        json!([
            {"move": {"path": "Inbox/scan0042.txt"}, "to": {"path": "Crafts/Bag Handles"}, "name": "Handle v4"},
            {"set": target, "field": "type", "value": "template"},
            {"set": target, "field": "material", "value": "3 mm leather"},
        ])
    );
}

#[gtest]
fn a_new_folder_a_description_and_links_are_suggested_and_made_when_accepted() {
    let setup = on_answering(&with(&[
        ("place", json!("Crafts")),
        ("folders", json!([{"name": "Straps", "description": "For bags"}])),
        ("description", json!("A strap for the tote")),
        (
            "links",
            json!([
                {"from": "Crafts/Bag Handles/Handle v3", "why": "goes with it"},
                {"from": "Crafts", "why": "it is in it"},
                {"from": "Crafts/Nothing", "why": "not there"},
                {"from": "Inbox", "why": "came from it"},
            ]),
        ),
    ]));
    setup.write(
        "graph/Inbox/scan0042.txt.toml",
        "description = \"put it with the straps\"\n",
    );

    setup.classify(&["run"]);
    expect_eq!(setup.path("graph/Crafts/Straps").exists(), false);
    let output = setup.review("a\n");

    expect_that!(
        output.out,
        contains_substring("Inbox/scan0042.txt  ->  Crafts/Straps/Handle v4.txt (new folder)\n")
    );
    let filed = setup.get("Crafts/Straps/Handle v4");
    expect_eq!(filed["fields"]["description"], json!("A strap for the tote"));
    expect_eq!(filed["origin"].get("unconfirmed"), None);
    expect_eq!(setup.get("Crafts/Straps")["fields"]["description"], json!("For bags"));
    let linked = setup.get("Crafts/Bag Handles/Handle v3");
    expect_eq!(linked["related"].as_array().map(Vec::len), Some(1));
    expect_eq!(linked["related"][0]["note"], json!("goes with it"));
}

#[gtest]
fn a_name_answered_with_the_files_extension_does_not_get_it_twice() {
    let setup = on_answering(&with(&[("name", json!("Handle v4.txt"))]));

    let output = setup.classify(&["run"]);

    expect_that!(output.out, contains_substring("-> Crafts/Bag Handles/Handle v4.txt\n"));
}

#[gtest]
fn a_folder_that_is_there_is_not_made_beside_it() {
    let setup = on_answering(&with(&[
        ("place", json!("Crafts")),
        ("folders", json!([{"name": "bag handles", "description": null}])),
    ]));

    let output = setup.classify(&["run"]);

    expect_that!(output.out, contains_substring("-> Crafts/Bag Handles/Handle v4.txt\n"));
}

#[gtest]
fn a_comment_has_the_agent_asked_again_with_its_last_answer() {
    let setup = on_answering(&answer());
    setup.classify(&["run"]);
    let better = with(&[("place", json!("Books")), ("type", Value::Null), ("fields", json!({}))]);
    setup.write(
        "agent.sh",
        &format!("#!/bin/sh\ncat > \"$SEEN/question\"; cat <<'END'\n{better}\nEND\n"),
    );

    comment(&setup, "Handle v4", "it is a book about handles");
    expect_eq!(suggestions(&setup)[0]["state"], json!("asked"));
    let output = setup.classify(&["changed"]);
    let after = setup.classify(&["changed"]);

    expect_eq!(output.out, "1 suggested\n");
    expect_eq!(after.out, "");
    let question = setup.read("question");
    expect_that!(question, contains_substring("You were asked this before."));
    expect_that!(
        question,
        contains_substring("\"comments\":[\"it is a book about handles\"]")
    );
    expect_that!(question, contains_substring("\"place\":\"Crafts/Bag Handles\""));
    let all = suggestions(&setup);
    expect_eq!(all.len(), 1);
    expect_eq!(all[0]["state"], json!("open"));
    expect_eq!(all[0]["edits"][0]["to"]["path"], json!("Books"));
    expect_eq!(all[0]["comments"][0]["text"], json!("it is a book about handles"));
}

#[gtest]
fn what_was_suggested_stays_when_asking_again_fails() {
    let setup = on_answering(&answer());
    setup.classify(&["run"]);
    setup.write(
        "agent.sh",
        &format!("#!/bin/sh\ncat <<'END'\n{}\nEND\n", with(&[("place", json!("Taxes"))])),
    );

    comment(&setup, "Handle v4", "");
    let output = setup.classify(&["run"]);

    expect_eq!(last_line(&output), "0 suggested, 0 not sure, 1 failed, 0 left waiting");
    let kept = &suggestions(&setup)[0];
    expect_eq!((&kept["state"], &kept["problem"]), (&json!("failed"), &Value::Null));
    expect_eq!(kept["edits"][0]["name"], json!("Handle v4"));
}

#[gtest]
fn a_capture_the_person_deals_with_by_hand_takes_its_suggestion_along() {
    let setup = on_answering(&answer());
    for name in ["deleted", "dragged", "moved"] {
        setup.write(&format!("graph/Inbox/{name}.txt"), name);
    }
    setup.classify(&["run"]);
    let inbox = setup.path("graph/Inbox");
    fs::remove_file(inbox.join("deleted.txt")).expect("the file is there");
    fs::rename(inbox.join("dragged.txt"), setup.path("graph/Books/dragged.txt")).expect("it moves");
    setup.apply(
        &json!([{"move": {"path": "Inbox/moved"}, "to": {"path": "Books"}}]),
        &["--as", "person"],
    );

    setup.classify(&["changed"]);

    let left = suggestions(&setup);
    expect_eq!(left.len(), 1);
    expect_eq!(left[0]["about"]["path"], json!("Inbox/scan0042.txt"));
    expect_eq!(setup.read("graph/Books/dragged.txt"), "dragged");
    expect_eq!(setup.get("Books/moved")["path"], json!("Books/moved"));
}

#[gtest]
fn a_capture_that_changed_is_asked_about_again() {
    let setup = on_answering(&with(&[("sure", json!(false))]));
    setup.classify(&["run"]);
    setup.write("graph/Inbox/scan0042.txt", "another scan");

    let output = setup.classify(&["run"]);

    expect_eq!(last_line(&output), "0 suggested, 1 not sure, 0 failed, 0 left waiting");
    expect_eq!(suggestions(&setup).len(), 1);
    expect_eq!(suggestions(&setup)[0]["about"]["changed"], json!(false));
}

#[gtest]
fn what_another_suggested_is_left_to_the_person() {
    let setup = on_answering(&answer());
    let suggested = json!({"about": "Inbox/scan0042.txt", "edits": [
        {"move": {"path": "Inbox/scan0042.txt"}, "to": {"path": "Books"}},
    ]});
    setup.write("suggested.json", &suggested.to_string());
    let made = Command::new(common::grove())
        .arg("--graph")
        .arg(setup.path("graph"))
        .args(["suggest", "--by", "Claude"])
        .stdin(fs::File::open(setup.path("suggested.json")).expect("the file is there"))
        .output()
        .expect("grove runs");
    expect_true!(made.status.success());

    let all = setup.classify(&["run"]);
    let named = setup.classify(&["run", "Inbox/scan0042"]);

    expect_eq!(last_line(&all), "0 suggested, 0 not sure, 0 failed, 0 left waiting");
    expect_that!(named.out, contains_substring("another's suggestion"));
    expect_eq!(suggestions(&setup)[0]["by"], json!("Claude"));
}

#[gtest]
fn what_was_said_on_records_before_there_were_suggestions_becomes_some() {
    let setup = on("exit 1");
    let said = |state: &str, answer: &Value| {
        format!(
            "[classify]\nstate = {state:?}\nwhy = \"It says so.\"\nanswer = '{}'\n",
            json!({"place": answer["place"], "type": answer["type"], "name": answer["name"], "fields": answer["fields"]})
        )
    };
    setup.write("graph/Inbox/scan0042.txt.toml", &said("unsure", &answer()));
    setup.write(
        "graph/Crafts/Bag Handles/Handle v3.pdf.toml",
        &format!("type = \"template\"\n{}", said("filed", &answer())),
    );

    // The agent isn't asked: it couldn't answer.
    let output = setup.classify(&["changed"]);

    expect_eq!((output.code, output.err.as_str()), (Some(0), ""));
    let found = suggestions(&setup);
    let about: Vec<_> = found.iter().map(|one| one["about"]["path"].clone()).collect();
    expect_that!(
        about,
        unordered_elements_are![
            eq(&json!("Inbox/scan0042.txt")),
            eq(&json!("Crafts/Bag Handles/Handle v3.pdf"))
        ]
    );
    expect_true!(found.iter().all(|one| one["problem"] == Value::Null));
    expect_eq!(setup.get("Inbox/scan0042")["fields"], json!({}));
    setup.review("a\na\n");
    expect_eq!(setup.get("Crafts/Bag Handles/Handle v4")["type"], json!("template"));
    let filed = setup.get("Crafts/Bag Handles/Handle v3");
    expect_eq!((&filed["type"], &filed["fields"]), (&json!("template"), &json!({})));
    expect_eq!(filed["origin"].get("unconfirmed"), None);
}

#[gtest]
fn an_unsure_answer_says_so() {
    let setup = on_answering(&with(&[("sure", json!(false))]));

    let output = setup.classify(&["run"]);
    let again = setup.classify(&["run"]);

    expect_eq!(last_line(&output), "0 suggested, 1 not sure, 0 failed, 0 left waiting");
    let suggested = &suggestions(&setup)[0];
    expect_eq!(
        (&suggested["state"], &suggested["sure"]),
        (&json!("open"), &json!(false))
    );
    expect_eq!(suggested["edits"][0]["to"]["path"], json!("Crafts/Bag Handles"));
    // It isn't waiting any more.
    expect_eq!(last_line(&again), "0 suggested, 0 not sure, 0 failed, 0 left waiting");
}

#[gtest]
fn without_a_place_there_is_a_suggestion_with_nothing_to_accept_yet() {
    let setup = on_answering(&with(&[
        ("place", Value::Null),
        ("type", Value::Null),
        ("description", json!("A handle")),
    ]));

    setup.classify(&["run"]);
    let review = setup.review("");

    let suggested = &suggestions(&setup)[0];
    expect_eq!(suggested["sure"], json!(false));
    expect_eq!(suggested["edits"].as_array().map(Vec::len), Some(1));
    expect_that!(review.out, contains_substring("no place fits"));
    expect_that!(review.out, not(contains_substring("[a]ccept")));
    expect_that!(review.out, contains_substring("[c]orrect"));
}

#[gtest]
fn an_answer_that_cannot_be_used_fails_the_capture_until_it_is_tried_again() {
    let setup = on_answering(&with(&[("place", json!("Taxes"))]));

    let output = setup.classify(&["run"]);
    let failed = suggestions(&setup).remove(0);
    setup.write("agent.sh", &format!("#!/bin/sh\ncat <<'END'\n{}\nEND\n", answer()));
    let again = setup.classify(&["run"]);
    let by_name = setup.classify(&["run", "Inbox/scan0042"]);

    expect_eq!(last_line(&output), "0 suggested, 0 not sure, 1 failed, 0 left waiting");
    expect_eq!(failed["state"], json!("failed"));
    expect_eq!(failed["why"], json!("\"Taxes\" is not one of the places"));
    expect_eq!(last_line(&again), "0 suggested, 0 not sure, 0 failed, 0 left waiting");
    expect_eq!(last_line(&by_name), "1 suggested, 0 not sure, 0 failed, 0 left waiting");
    expect_eq!(suggestions(&setup)[0]["state"], json!("open"));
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

    expect_eq!(
        last_line(&after_move),
        "0 suggested, 0 not sure, 0 failed, 1 left waiting"
    );
    expect_eq!(after_move.code, Some(0));
    expect_eq!(moved.get("Books/mine")["fields"], json!({}));
    expect_eq!(
        last_line(&after_change),
        "0 suggested, 0 not sure, 0 failed, 1 left waiting"
    );
    expect_eq!(changed.get("Inbox/scan0042")["fields"], json!({}));
}

#[gtest]
fn a_name_already_taken_gets_a_number_also_when_it_is_taken_later() {
    let setup = on_answering(&with(&[("name", json!("handle V3"))]));
    setup.write("graph/Crafts/Bag Handles/Handle v3 2.txt", "taken too");
    fs::remove_file(setup.path("graph/Inbox/scan0042.txt")).expect("the file is there");
    setup.write("graph/Inbox/a.txt", "first");
    setup.write("graph/Inbox/b.txt", "second");

    // `Handle v3.pdf` is there already, which another extension is told apart from.
    let output = setup.classify(&["run"]);
    expect_that!(
        output.out,
        contains_substring("Inbox/a.txt -> Crafts/Bag Handles/handle V3.txt\n")
    );
    expect_that!(
        output.out,
        contains_substring("Inbox/b.txt -> Crafts/Bag Handles/handle V3.txt\n")
    );
    setup.review("a\n");
    setup.classify(&["changed"]);
    expect_eq!(suggestions(&setup)[0]["problem"], Value::Null);
    setup.review("a\n");

    let content =
        |name: &str| fs::read_to_string(setup.path("graph/Crafts/Bag Handles").join(name)).unwrap_or_default();
    expect_eq!(content("Handle v3.pdf"), "v3");
    expect_eq!(content("Handle v3 2.txt"), "taken too");
    let mut filed = [content("handle V3.txt"), content("handle V3 3.txt")];
    filed.sort();
    expect_eq!(filed, ["first", "second"]);
}

#[gtest]
fn a_second_capture_of_a_name_is_filed_beside_the_first() {
    let setup = on_answering(&with(&[("name", Value::Null)]));

    setup.classify(&["run"]);
    setup.review("a\n");
    setup.write("graph/Inbox/scan0042.txt", "another");
    let second = setup.classify(&["run"]);
    setup.review("a\n");

    expect_that!(
        second.out,
        contains_substring("Inbox/scan0042.txt -> Crafts/Bag Handles/scan0042 2.txt\n")
    );
    expect_eq!(setup.get("Crafts/Bag Handles/scan0042 2")["type"], json!("template"));
    expect_eq!(
        setup.read("graph/Crafts/Bag Handles/scan0042.txt"),
        "Bag handle v4, 3 mm leather"
    );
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
    setup.review("a\n");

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
fn what_is_left_of_a_file_dragged_out_is_not_taken_for_a_new_one() {
    let setup = on_answering(&answer());
    fs::remove_file(setup.path("graph/Inbox/scan0042.txt")).expect("the file is there");
    setup.write("graph/Inbox/old.pdf.toml", "[classify]\nstate = \"unsure\"\n");

    let leftover = setup.classify(&["run"]);

    expect_that!(leftover.out, contains_substring("moved out; delete it"));
    expect_eq!(
        last_line(&leftover),
        "0 suggested, 0 not sure, 0 failed, 1 left waiting"
    );
}

#[gtest]
fn a_capture_the_agent_cannot_take_does_not_stop_the_others() {
    let setup = on(&format!(
        "[ -e a.txt ] && echo 'Prompt is too long' && exit 1; cat <<'END'\n{}\nEND",
        answer()
    ));
    setup.write("graph/Inbox/a.txt", "too long");

    let output = setup.classify(&["run"]);

    expect_eq!(last_line(&output), "1 suggested, 0 not sure, 1 failed, 0 left waiting");
    let failed = suggestions(&setup).into_iter().find(|one| one["state"] == "failed");
    let why = failed.unwrap_or_default()["why"].to_string();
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
    still.review("a\n");
    let left = changed.classify(&["run"]);

    expect_eq!(last_line(&filed), "1 suggested, 0 not sure, 0 failed, 0 left waiting");
    expect_eq!(still.path("graph/Crafts/Bag Handles/Handle v4/a.txt").exists(), true);
    expect_eq!(last_line(&left), "0 suggested, 0 not sure, 0 failed, 1 left waiting");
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
    expect_eq!(last_line(&output), "0 suggested, 0 not sure, 0 failed, 1 left waiting");
    expect_eq!(setup.get("Inbox/scan0042")["fields"], json!({}));
}

#[gtest]
fn a_capture_that_tg_cannot_name_does_not_stop_the_others() {
    let setup = on_answering(&answer());
    setup.write("graph/Inbox/poster.psd", "a");
    setup.write("graph/Inbox/poster/notes.txt", "b");

    let output = setup.classify(&["run"]);

    expect_eq!(output.code, Some(0));
    expect_eq!(last_line(&output), "1 suggested, 0 not sure, 0 failed, 2 left waiting");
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

    expect_eq!((first.out.as_str(), first.err.as_str()), ("1 suggested\n", ""));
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
    expect_eq!(output.out, "1 suggested, 1 not sure, 1 failed\n");
    expect_eq!(
        output.err,
        "grove classify: the agent failed. grove classify status says more\n"
    );
    // The detail is kept where the person looks, also what the agent said on its error output.
    let status = setup.classify(&["status"]);
    expect_that!(status.out, contains_substring("secret output"));
    expect_that!(status.out, contains_substring("secret: not signed in"));
}
