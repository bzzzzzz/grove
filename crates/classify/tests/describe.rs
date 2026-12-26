//! `grove classify run` on what is in its place already, and the review of it.

mod common;

use common::{Output, Setup, answer, expect_template, files, suggestions, with};
use googletest::prelude::*;
use serde_json::{Value, json};
use std::fs;

const HANDLE: &str = "Crafts/Bag Handles/Handle v3";

fn described_as(changes: &[(&str, Value)]) -> Value {
    let mut answer = with(&[("place", Value::Null), ("name", Value::Null)]);
    for (key, value) in changes {
        answer[*key] = value.clone();
    }
    answer
}

/// A graph that is set up, with an agent that gives this answer and keeps what it was asked.
fn on(answer: &Value) -> Setup {
    let setup = Setup::new(&format!(
        "ls >> \"$SEEN/listed\"; cat > \"$SEEN/question\"; cat <<'END'\n{answer}\nEND"
    ));
    setup.turn_on();
    setup
}

fn run(setup: &Setup, reference: &str) -> Output {
    let output = setup.classify(&["run", reference]);
    assert_eq!((output.code, output.err.as_str()), (Some(0), ""), "{}", output.out);
    output
}

fn seen(setup: &Setup, name: &str) -> String {
    fs::read_to_string(setup.path(name)).unwrap_or_default()
}

#[gtest]
fn each_record_without_a_type_gets_a_suggestion_where_it_is() {
    // A place, a name, a folder and a link in the answer change nothing.
    let setup = on(&with(&[
        ("folders", json!([{"name": "New", "description": null}])),
        ("links", json!([{"from": "Books/Meyer", "why": "x"}])),
    ]));
    setup.write("graph/Crafts/Bag Handles/Old/Handle v1.pdf", "v1");
    setup.write("graph/Crafts/Bag Handles/Handle v2.pdf", "v2");
    setup.write("graph/Crafts/Bag Handles/Handle v2.pdf.toml", "type = \"drawing\"\n");

    let output = run(&setup, "Crafts/Bag Handles");
    let again = run(&setup, "Crafts/Bag Handles");

    expect_that!(
        output.out,
        contains_substring("4 suggested, 0 not sure, 0 failed, 0 left waiting\n")
    );
    expect_that!(
        output.out,
        contains_substring(format!("suggested  {HANDLE}.pdf -> {HANDLE}.pdf\n"))
    );
    expect_that!(again.out, starts_with("Nothing to describe"));
    expect_eq!(setup.get(HANDLE).get("type"), None);
    expect_eq!(suggestions(&setup).len(), 4);
    let of_handle = suggestions(&setup).into_iter().find(|one| one["title"] == "Handle v3");
    let target = json!({"path": format!("{HANDLE}.pdf")});
    expect_eq!(
        of_handle.unwrap_or_default()["edits"],
        json!([
            {"set": target, "field": "type", "value": "template"},
            {"set": target, "field": "material", "value": "3 mm leather"},
            {"confirm": target},
        ])
    );
}

#[gtest]
fn the_whole_graph_is_described_without_its_inbox_and_nothing_is_made_of_no_answer() {
    let setup = on(&described_as(&[("type", Value::Null), ("fields", json!({}))]));

    let output = run(&setup, "/");

    expect_that!(
        output.out,
        contains_substring("0 suggested, 0 not sure, 0 failed, 5 left waiting\n")
    );
    expect_that!(output.out, not(contains_substring("Inbox")));
    expect_eq!(suggestions(&setup), Vec::<Value>::new());
}

#[gtest]
fn the_agent_is_given_the_record_and_the_folders_above_it() {
    let setup = on(&described_as(&[]));
    fs::remove_file(setup.path("listed")).ok();

    run(&setup, HANDLE);

    expect_eq!(seen(&setup, "listed"), "Handle v3.pdf\n");
    let question = seen(&setup, "question");
    let material: Value = question
        .lines()
        .find_map(|line| serde_json::from_str(line).ok())
        .unwrap_or_default();
    let places: Vec<&Value> = material["places"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|place| &place["path"])
        .collect();
    expect_eq!(material["record"], json!("Handle v3.pdf"));
    expect_eq!(
        places,
        vec![&json!("/"), &json!("Crafts"), &json!("Crafts/Bag Handles")]
    );
    expect_that!(question, not(contains_substring("- links:")));
}

#[gtest]
fn an_answer_that_does_not_fit_is_said_and_leaves_nothing() {
    // `template` is declared below `Crafts` only.
    let setup = on(&described_as(&[]));

    let output = run(&setup, "Books/Meyer");

    expect_that!(output.out, starts_with("failed  Books/Meyer.txt: "));
    expect_eq!(suggestions(&setup), Vec::<Value>::new());
}

#[gtest]
fn accepting_writes_it_and_moves_nothing() {
    let setup = on(&described_as(&[("sure", json!(false))]));
    run(&setup, HANDLE);

    let output = setup.review("a\n");

    expect_that!(
        output.out,
        contains_substring(format!("1 of 1   {HANDLE}.pdf   (not sure)\n"))
    );
    let record = setup.get(HANDLE);
    expect_eq!(record["path"], json!(HANDLE));
    expect_eq!(record.get("aliases"), None);
    expect_template(&record);
    expect_eq!(record["origin"].get("unconfirmed"), None);
}

#[gtest]
fn rejecting_deletes_only_the_suggestion() {
    let setup = on(&answer());
    run(&setup, HANDLE);
    let count = files(&setup.path("graph")).len();

    let output = setup.review("r\ny\n");

    expect_that!(
        output.out,
        contains_substring("Delete the suggestion? What it is about stays as it is.")
    );
    expect_eq!(files(&setup.path("graph")).len(), count - 1);
    expect_eq!(seen(&setup, &format!("graph/{HANDLE}.pdf")), "v3");
}

#[gtest]
fn what_is_on_a_record_holds_but_for_its_description() {
    let setup = on(&described_as(&[
        ("fields", json!({"material": "leather"})),
        ("description", json!("A handle")),
    ]));
    setup.apply(
        &json!([
            {"set": {"path": HANDLE}, "field": "type", "value": "template"},
            {"set": {"path": HANDLE}, "field": "material", "value": "felt"},
            {"set": {"path": HANDLE}, "field": "description", "value": "theirs"},
            {"unset": {"path": HANDLE}, "field": "type"},
        ]),
        &["--as", "person"],
    );

    run(&setup, HANDLE);
    let changes = suggestions(&setup).remove(0)["changes"].clone();
    setup.review("a\n");

    let described = changes
        .as_array()
        .into_iter()
        .flatten()
        .find(|one| one["field"] == "description");
    expect_eq!(described.map(|one| &one["before"]), Some(&json!("theirs")));
    let record = setup.get(HANDLE);
    expect_eq!(record["fields"], json!({"material": "felt", "description": "A handle"}));
}
