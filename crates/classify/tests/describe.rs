//! `grove classify run` on what is in its place already, and the review of it.

mod common;

use common::{Output, Setup, answer, files, with};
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

fn review(setup: &Setup, typed: &str) -> Output {
    let output = setup.classify_with(&["review"], typed);
    assert_eq!((output.code, output.err.as_str()), (Some(0), ""), "{}", output.out);
    output
}

fn seen(setup: &Setup, name: &str) -> String {
    fs::read_to_string(setup.path(name)).unwrap_or_default()
}

#[gtest]
fn each_record_without_a_type_is_described_where_it_is() {
    // A place and a name in the answer change nothing.
    let setup = on(&answer());
    setup.write("graph/Crafts/Bag Handles/Old/Handle v1.pdf", "v1");
    setup.write("graph/Crafts/Bag Handles/Handle v2.pdf", "v2");
    setup.write("graph/Crafts/Bag Handles/Handle v2.pdf.toml", "type = \"drawing\"\n");

    let output = run(&setup, "Crafts/Bag Handles");
    let again = run(&setup, "Crafts/Bag Handles");

    expect_that!(
        output.out.lines().collect::<Vec<_>>(),
        unordered_elements_are![
            eq(&"described  Crafts/Bag Handles: template"),
            eq(&"described  Crafts/Bag Handles/Handle v3: template"),
            eq(&"described  Crafts/Bag Handles/Old: template"),
            eq(&"described  Crafts/Bag Handles/Old/Handle v1: template"),
            eq(&"4 described, 0 not sure, 0 failed, 0 left. See them with: grove classify review"),
        ]
    );
    expect_that!(again.out, starts_with("Nothing to describe"));
    let record = setup.get(HANDLE);
    expect_eq!(record["fields"]["material"], json!("3 mm leather"));
    expect_eq!(record["fields"]["classify"]["state"], json!("filed"));
    expect_eq!(record["fields"]["classify"].get("came_as"), None);
    expect_eq!(record.get("aliases"), None);
    expect_that!(
        record["origin"]["unconfirmed"].as_array().cloned().unwrap_or_default(),
        not(contains(eq(&json!("parent"))))
    );
    let graph = setup.path("graph");
    expect_eq!(
        fs::read_to_string(graph.join(format!("{HANDLE}.pdf"))).ok().as_deref(),
        Some("v3")
    );
    expect_eq!(setup.get("Crafts/Bag Handles/Handle v2")["type"], json!("drawing"));
    expect_eq!(setup.get("Crafts").get("type"), None);
}

#[gtest]
fn the_whole_graph_is_described_without_its_inbox() {
    let setup = on(&described_as(&[("type", Value::Null), ("fields", json!({}))]));

    let output = run(&setup, "/");

    expect_that!(
        output.out,
        ends_with("0 described, 5 not sure, 0 failed, 0 left. See them with: grove classify review\n")
    );
    expect_that!(output.out, not(contains_substring("Inbox")));
    expect_eq!(setup.get("Books/Meyer")["fields"]["classify"]["state"], json!("unsure"));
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
}

#[gtest]
fn an_answer_that_does_not_fit_fails_and_is_asked_again_by_name() {
    // `template` is declared below `Crafts` only.
    let setup = on(&described_as(&[]));

    let output = run(&setup, "Books/Meyer");
    let folder = run(&setup, "Books");
    let named = run(&setup, "Books/Meyer");

    expect_that!(output.out, starts_with("failed  Books/Meyer: "));
    expect_that!(folder.out, not(contains_substring("Books/Meyer")));
    expect_that!(named.out, starts_with("failed  Books/Meyer: "));
}

#[gtest]
fn accepting_confirms_a_description_where_it_is() {
    let setup = on(&described_as(&[]));
    run(&setup, HANDLE);

    let output = review(&setup, "a\n");

    expect_that!(output.out, contains_substring(format!("1 of 1   {HANDLE}\n")));
    expect_that!(output.out, contains_substring("[b]ack as it was"));
    let record = setup.get(HANDLE);
    expect_eq!(record["type"], json!("template"));
    expect_eq!(record["fields"], json!({"material": "3 mm leather"}));
    expect_eq!(record["origin"].get("unconfirmed"), None);
}

#[gtest]
fn accepting_an_unsure_description_writes_it_and_moves_nothing() {
    let setup = on(&described_as(&[("sure", json!(false))]));
    run(&setup, HANDLE);
    let unsure = setup.get(HANDLE);

    let output = review(&setup, "a\n");

    expect_eq!(unsure.get("type"), None);
    expect_that!(output.out, contains_substring(format!("{HANDLE}  ->  not sure\n")));
    let record = setup.get(HANDLE);
    expect_eq!(record["path"], json!(HANDLE));
    expect_eq!(record.get("aliases"), None);
    expect_eq!(record["type"], json!("template"));
    expect_eq!(record["fields"], json!({"material": "3 mm leather"}));
}

#[gtest]
fn back_leaves_it_as_it_was_with_what_the_person_wrote() {
    let setup = on(&described_as(&[("fields", json!({"material": "leather", "count": 2}))]));
    let graph = setup.path("graph");
    let untouched = files(&graph);
    run(&setup, HANDLE);
    review(&setup, "b\n");
    let back = files(&graph);

    run(&setup, HANDLE);
    let metadata = graph.join(format!("{HANDLE}.pdf.toml"));
    let text = fs::read_to_string(&metadata).expect("the metadata is there");
    fs::write(&metadata, text.replace("\"leather\"", "\"felt\"")).expect("it is written");
    review(&setup, "b\n");

    let record = setup.get(HANDLE);
    expect_eq!(record["path"], json!(HANDLE));
    expect_eq!(record.get("type"), None);
    expect_that!(record["fields"]["material"].to_string(), contains_substring("felt"));
    expect_eq!(record["fields"].get("count"), None);
    expect_eq!(record["fields"].get("classify"), None);
    expect_that!(back, eq(&untouched));
}

#[gtest]
fn a_failed_description_can_be_corrected_where_it_is() {
    let setup = on(&described_as(&[("type", json!("nothing"))]));
    run(&setup, HANDLE);
    setup.write(
        "edit.sh",
        "cp \"$1\" \"$SEEN/opened\"; sed -i.bak 's/^type = .*/type = \"template\"/' \"$1\"\n",
    );

    review(&setup, "c\n");

    expect_that!(
        seen(&setup, "opened"),
        contains_substring("place = \"Crafts/Bag Handles\"\n")
    );
    expect_that!(seen(&setup, "opened"), contains_substring("name = \"Handle v3\"\n"));
    expect_eq!(setup.get(HANDLE)["type"], json!("template"));
}

#[gtest]
fn a_capture_the_person_moved_out_themselves_is_described_where_they_put_it() {
    let setup = on(&with(&[("sure", json!(false))]));
    setup.classify(&["run"]);
    let inbox = setup.path("graph/Inbox");
    let crafts = setup.path("graph/Crafts");
    for file in ["scan0042.txt", "scan0042.txt.toml"] {
        fs::rename(inbox.join(file), crafts.join(file)).expect("it moves");
    }

    review(&setup, "a\n");

    let record = setup.get("Crafts/scan0042");
    expect_eq!(record["path"], json!("Crafts/scan0042"));
    expect_eq!(record["type"], json!("template"));
}

#[gtest]
fn what_another_agent_wrote_holds_and_stays_unconfirmed_when_put_back() {
    let setup = on(&described_as(&[(
        "fields",
        json!({"material": "leather", "description": "mine"}),
    )]));
    let edits = json!([{"set": {"path": HANDLE}, "field": "description", "value": "theirs"}]);
    setup.apply(&edits, &["--as", "agent"]);
    let graph = setup.path("graph");
    let before = files(&graph);

    run(&setup, HANDLE);
    let described = setup.get(HANDLE);
    review(&setup, "b\n");

    expect_eq!(described["fields"]["description"], json!("theirs"));
    expect_eq!(described["fields"]["material"], json!("leather"));
    expect_eq!(setup.get(HANDLE)["origin"]["unconfirmed"], json!(["description"]));
    expect_that!(files(&graph), eq(&before));
}
