//! `grove classify list`, `accept`, `back`, `retry` and `correct`: the review's steps, one at a time.

mod common;

use common::{Output, Setup, answer, files, with};
use googletest::prelude::*;
use serde_json::{Value, json};
use std::fs;

const FILED: &str = "Crafts/Bag Handles/Handle v4";

/// Makes the agent say this to the next `run`.
fn say(setup: &Setup, answer: &Value) {
    setup.write("agent.sh", &format!("#!/bin/sh\ncat <<'END'\n{answer}\nEND\n"));
}

/// A graph with one capture filed, one that isn't sure and one that failed.
fn three() -> Setup {
    let setup = Setup::answering(&answer());
    setup.turn_on();
    setup.classify(&["run"]);
    setup.write("graph/Inbox/y.txt", "y");
    say(
        &setup,
        &with(&[
            ("place", json!("Books")),
            ("type", Value::Null),
            ("fields", json!({})),
            ("sure", json!(false)),
        ]),
    );
    setup.classify(&["run"]);
    setup.write("graph/Inbox/z.txt", "z");
    say(&setup, &with(&[("place", json!("Taxes"))]));
    setup.classify(&["run"]);
    setup
}

/// A graph with one capture, which is filed or, when `sure` is false, isn't sure.
fn one(sure: bool) -> Setup {
    let setup = Setup::answering(&with(&[("sure", json!(sure))]));
    setup.turn_on();
    setup.classify(&["run"]);
    setup
}

fn done(output: &Output) -> Value {
    assert_eq!((output.code, output.err.as_str()), (Some(0), ""), "{}", output.out);
    serde_json::from_str(&output.out).expect("JSON")
}

fn list(setup: &Setup) -> Value {
    done(&setup.classify(&["list"]))
}

/// What `list` says of one record, which it names by the path the review finds it by: with its extension, when it has
/// one.
fn item(setup: &Setup, path: &str) -> Value {
    let list = list(setup);
    let named = |item: &&Value| {
        let found = item["path"].as_str().unwrap_or_default();
        found == path || found.strip_prefix(path).is_some_and(|rest| rest.starts_with('.'))
    };
    let found = list.as_array().and_then(|items| items.iter().find(named));
    found.cloned().unwrap_or_else(|| panic!("{path} is not in {list}"))
}

/// The path `list` gives for a record.
fn at(setup: &Setup, path: &str) -> String {
    item(setup, path)["path"].as_str().unwrap_or_default().to_owned()
}

fn revision(setup: &Setup, path: &str) -> String {
    item(setup, path)["revision"].as_str().unwrap_or_default().to_owned()
}

#[gtest]
fn list_has_what_is_to_go_over_in_the_order_the_review_goes() {
    let setup = three();

    let list = list(&setup);

    let items = list.as_array().expect("an array");
    let paths: Vec<_> = items.iter().map(|item| item["path"].clone()).collect();
    expect_eq!(
        paths,
        vec![
            json!(format!("{FILED}.txt")),
            json!("Inbox/y.txt"),
            json!("Inbox/z.txt")
        ]
    );
    let states: Vec<_> = items.iter().map(|item| item["state"].clone()).collect();
    expect_eq!(states, vec![json!("filed"), json!("unsure"), json!("failed")]);
    let filed = &items[0];
    expect_eq!(
        filed["heading"],
        json!("Inbox/scan0042  ->  Crafts/Bag Handles/Handle v4")
    );
    expect_eq!(filed["type"], json!("template"));
    expect_eq!(filed["fields"], json!({"material": "3 mm leather"}));
    expect_eq!(filed["why"], json!("It says so."));
    expect_eq!(filed["description"], json!(false));
    expect_eq!(filed["choices"], json!(["accept", "correct", "back"]));
    expect_eq!(filed["revision"], setup.get(FILED)["revision"]);
    let file = setup.path("graph/Crafts/Bag Handles/Handle v4.txt");
    expect_eq!(filed["file"], json!(file));
    expect_eq!(
        items[1]["heading"],
        json!("Inbox/y  ->  perhaps \"Books\" as \"Handle v4\"")
    );
    expect_eq!(items[1]["choices"], json!(["accept", "correct"]));
    expect_eq!(items[2]["heading"], json!("Inbox/z  ->  failed"));
    expect_eq!(items[2]["choices"], json!(["retry", "correct"]));
    expect_eq!(items[2].get("type"), None);
}

#[gtest]
fn list_is_empty_when_there_is_nothing_to_go_over_and_refuses_a_graph_not_set_up() {
    let setup = Setup::answering(&answer());
    let off = setup.classify(&["list"]);
    setup.turn_on();

    expect_eq!(off.code, Some(6));
    expect_eq!(list(&setup), json!([]));
}

#[gtest]
fn accepting_an_unsure_record_files_it_where_the_answer_says() {
    let setup = one(false);
    let revision = revision(&setup, "Inbox/scan0042");

    let output = setup.classify(&["accept", "Inbox/scan0042", "--revision", &revision]);

    expect_eq!(done(&output), json!({"path": FILED}));
    let record = setup.get(FILED);
    expect_eq!(record["type"], json!("template"));
    expect_eq!(record["fields"], json!({"material": "3 mm leather"}));
    expect_eq!(list(&setup), json!([]));
}

#[gtest]
fn accepting_a_filed_record_settles_it_in_place() {
    let setup = one(true);
    let revision = revision(&setup, FILED);

    let output = setup.classify(&["accept", &at(&setup, FILED), "--revision", &revision]);

    expect_eq!(done(&output), json!({"path": FILED}));
    expect_eq!(setup.get(FILED)["fields"], json!({"material": "3 mm leather"}));
    expect_eq!(list(&setup), json!([]));
}

#[gtest]
fn sending_back_a_filed_record_puts_it_in_the_inbox() {
    let setup = one(true);
    let revision = revision(&setup, FILED);

    let output = setup.classify(&["back", &at(&setup, FILED), "--revision", &revision]);

    expect_eq!(done(&output), json!({"path": "Inbox/scan0042"}));
    expect_eq!(setup.path("graph/Inbox/scan0042.txt").exists(), true);
    let record = setup.get("Inbox/scan0042");
    expect_eq!(record["fields"]["classify"]["state"], json!("unsure"));
    expect_eq!(item(&setup, "Inbox/scan0042")["choices"], json!(["accept", "correct"]));
}

#[gtest]
fn a_record_that_changed_since_the_list_is_refused_and_nothing_is_written() {
    let setup = one(true);
    let revision = revision(&setup, FILED);
    setup.apply(
        &json!([{"set": {"path": FILED}, "field": "material", "value": "felt"}]),
        &["--as", "person"],
    );
    let before = files(&setup.path("graph"));

    let output = setup.classify(&["accept", &at(&setup, FILED), "--revision", &revision]);

    expect_that!(output.code, some(any![eq(3), eq(4)]));
    expect_that!(output.err, contains_substring("changed"));
    expect_that!(output.err, not(starts_with("{")));
    expect_eq!(output.err.trim_end().lines().count(), 1);
    expect_that!(files(&setup.path("graph")), eq(&before));
}

#[gtest]
fn a_choice_the_record_doesnt_offer_is_refused_with_exit_3() {
    let setup = three();
    let before = files(&setup.path("graph"));
    let failed = revision(&setup, "Inbox/z");

    let accept = setup.classify(&["accept", &at(&setup, "Inbox/z"), "--revision", &failed]);
    let back = setup.classify(&[
        "back",
        &at(&setup, "Inbox/y"),
        "--revision",
        &revision(&setup, "Inbox/y"),
    ]);
    let retry = setup.classify(&["retry", &at(&setup, FILED)]);

    expect_eq!(accept.code, Some(3));
    expect_that!(
        accept.err,
        contains_substring("Inbox/z.txt can't be accepted: it failed")
    );
    expect_eq!(back.code, Some(3));
    expect_that!(back.err, contains_substring("Inbox/y.txt can't be sent back"));
    expect_eq!(retry.code, Some(3));
    expect_that!(retry.err, contains_substring("can't be tried again"));
    expect_that!(files(&setup.path("graph")), eq(&before));
}

#[gtest]
fn the_draft_is_the_text_the_editor_gets() {
    let setup = one(true);
    setup.write("edit.sh", "cp \"$1\" \"$SEEN/opened\"");
    setup.classify_with(&["review"], "c\n");

    let output = setup.classify(&["correct", &at(&setup, FILED), "--draft"]);

    expect_eq!(output.code, Some(0));
    let opened = fs::read_to_string(setup.path("opened")).unwrap_or_default();
    expect_eq!(output.out, opened);
    expect_that!(output.out, contains_substring("place = \"Crafts/Bag Handles\"\n"));
}

#[gtest]
fn a_corrected_text_settles_the_record_by_it() {
    let setup = one(true);
    let draft = setup.classify(&["correct", &at(&setup, FILED), "--draft"]).out;
    let revision = revision(&setup, FILED);
    let text = draft.replace("place = \"Crafts/Bag Handles\"", "place = \"Crafts\"");

    let output = setup.classify_with(&["correct", &at(&setup, FILED), "--revision", &revision], &text);

    expect_eq!(done(&output), json!({"path": "Crafts/Handle v4"}));
    let record = setup.get("Crafts/Handle v4");
    expect_eq!(record["type"], json!("template"));
    expect_eq!(record["fields"], json!({"material": "3 mm leather"}));
    expect_eq!(list(&setup), json!([]));
}

#[gtest]
fn the_draft_unchanged_writes_nothing_and_a_text_that_doesnt_read_is_refused() {
    let setup = one(true);
    let draft = setup.classify(&["correct", &at(&setup, FILED), "--draft"]).out;
    let revision = revision(&setup, FILED);
    let before = files(&setup.path("graph"));

    let same = setup.classify_with(&["correct", &at(&setup, FILED), "--revision", &revision], &draft);
    let bad = setup.classify_with(&["correct", &at(&setup, FILED), "--revision", &revision], "place = [");

    expect_eq!(done(&same), json!({"path": at(&setup, FILED)}));
    expect_eq!(bad.code, Some(3));
    expect_that!(files(&setup.path("graph")), eq(&before));
}

#[gtest]
fn retrying_a_failed_record_asks_the_agent_once() {
    let setup = three();
    setup.write(
        "agent.sh",
        &format!(
            "#!/bin/sh\necho x >> \"$SEEN/asked\"\ncat <<'END'\n{}\nEND\n",
            with(&[
                ("place", json!("Books")),
                ("name", json!("Zed")),
                ("type", Value::Null),
                ("fields", json!({}))
            ])
        ),
    );

    let output = setup.classify(&["retry", &at(&setup, "Inbox/z")]);

    expect_eq!(output.code, Some(0));
    expect_that!(output.out, contains_substring("filed   Inbox/z -> Books/Zed"));
    expect_eq!(fs::read_to_string(setup.path("asked")).unwrap_or_default(), "x\n");
}
