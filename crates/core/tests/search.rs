//! Search by words, through `Graph::search`.

use googletest::prelude::*;
use std::sync::Arc;
use typed_graph_core::{BlobInfo, FieldValue, Graph, Number, RecordInput, Ref, SearchOptions, Words};

fn record(home: usize, name: &str) -> RecordInput {
    RecordInput {
        home: Some(home),
        name: name.to_owned(),
        ..Default::default()
    }
}

fn note(home: usize, name: &str, text: &str) -> RecordInput {
    RecordInput {
        blob: Some(BlobInfo {
            media_type: "text/plain".into(),
            extension: "txt".into(),
            size: 0,
            hash: String::new(),
        }),
        text: Some(text.to_owned()),
        ..record(home, name)
    }
}

fn with(mut input: RecordInput, name: &str, value: FieldValue) -> RecordInput {
    input.fields.insert(name.to_owned(), value);
    input
}

fn text(value: &str) -> FieldValue {
    FieldValue::Text(value.into())
}

fn graph(records: Vec<RecordInput>) -> Graph {
    let root = RecordInput {
        name: "root".into(),
        ..Default::default()
    };
    Graph::load(std::iter::once(root).chain(records).collect())
}

fn find(graph: &Graph, words: &str, options: &SearchOptions) -> Vec<String> {
    let found = graph.search(words, options);
    found.iter().map(|&idx| graph.view(idx, true).path).collect()
}

fn anywhere() -> SearchOptions {
    SearchOptions::default()
}

fn paths(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[gtest]
fn a_word_is_found_in_the_name_title_aliases_fields_and_text_and_ranked_in_that_order() {
    let in_title = RecordInput {
        title: Some("A Falcon".into()),
        ..record(0, "R1b")
    };
    let in_alias = RecordInput {
        aliases: Some(vec!["Falcon".into()]),
        ..record(0, "R2")
    };
    let graph = graph(vec![
        note(0, "R4", "the falcon flew"),
        with(record(0, "R3"), "note", text("a falcon")),
        in_alias,
        record(0, "Falcon"),
        in_title,
    ]);

    let found = find(&graph, "FALCON", &anywhere());

    expect_eq!(found, paths(&["Falcon", "R1b", "R2", "R3", "R4"]));
}

#[gtest]
fn every_word_must_appear_and_the_words_may_be_in_different_parts() {
    let graph = graph(vec![
        with(record(0, "Falcon"), "stage", text("heavy")),
        record(0, "Falcon heavy"),
        record(0, "Falcon nine"),
        note(0, "Notes", "heavy lifting"),
    ]);

    let found = find(&graph, "falcon heavy", &anywhere());

    expect_eq!(found, paths(&["Falcon heavy", "Falcon"]));
    expect_eq!(find(&graph, "falcon heavy missing", &anywhere()), paths(&[]));
}

#[gtest]
fn fields_are_searched_in_lists_and_groups_and_by_every_value_kind() {
    let nested = FieldValue::Group(
        [(
            "inner".to_owned(),
            FieldValue::Many(vec![text("deep"), FieldValue::Number(Number::Integer(42))]),
        )]
        .into_iter()
        .collect(),
    );
    let graph = graph(vec![
        with(record(0, "A"), "g", nested),
        with(record(0, "B"), "d", FieldValue::Date("2026-03-01".into())),
        with(record(0, "C"), "f", FieldValue::Boolean(true)),
    ]);

    expect_eq!(find(&graph, "deep 42", &anywhere()), paths(&["A"]));
    expect_eq!(find(&graph, "2026 03", &anywhere()), paths(&["B"]));
    expect_eq!(find(&graph, "true", &anywhere()), paths(&["C"]));
}

#[gtest]
fn a_word_matches_inside_another_and_case_and_punctuation_do_not_matter() {
    let graph = graph(vec![note(0, "A", "Falconry, and FALCON-like birds")]);

    expect_eq!(find(&graph, "falcon", &anywhere()), paths(&["A"]));
    expect_eq!(find(&graph, "falc", &anywhere()), paths(&["A"]));
    expect_eq!(find(&graph, "con", &anywhere()), paths(&["A"]));
    expect_eq!(find(&graph, "falcons", &anywhere()), paths(&[]));
    expect_eq!(find(&graph, "like Falcon", &anywhere()), paths(&["A"]));
}

#[gtest]
fn a_name_that_starts_with_the_word_beats_a_text_that_has_it_and_that_beats_the_inside() {
    let graph = graph(vec![
        record(0, "Viola"),
        record(0, "Olaf"),
        note(0, "Z", "ola"),
        note(0, "Y", "an olive"),
    ]);

    expect_eq!(find(&graph, "ola", &anywhere()), paths(&["Olaf", "Z", "Viola"]));
}

#[gtest]
fn a_word_is_found_across_latin_and_cyrillic_letters() {
    let graph = graph(vec![
        record(0, "Оладьи"),
        note(0, "Parts", "Viola strings"),
        record(0, "Toy"),
    ]);

    expect_eq!(find(&graph, "ola", &anywhere()), paths(&["Оладьи", "Parts"]));
    expect_eq!(find(&graph, "Oladyi", &anywhere()), paths(&["Оладьи"]));
    expect_eq!(find(&graph, "виола", &anywhere()), paths(&["Parts"]));
    // Words of the same letters are compared as they are written.
    expect_eq!(find(&graph, "toi", &anywhere()), paths(&[]));
    expect_eq!(find(&graph, "ъ", &anywhere()), paths(&[]));
    expect_eq!(find(&graph, "aaa", &anywhere()), paths(&[]));
}

#[gtest]
fn a_text_with_no_word_matches_nothing() {
    let graph = graph(vec![note(0, "A", "words")]);

    expect_eq!(find(&graph, "", &anywhere()), paths(&[]));
    expect_eq!(find(&graph, " ... !! ", &anywhere()), paths(&[]));
}

#[gtest]
fn ties_are_broken_by_path() {
    let graph = graph(vec![
        record(0, "Zed"),
        record(0, "Ann"),
        with(record(0, "Mid"), "x", text("zed")),
    ]);

    expect_eq!(find(&graph, "zed ann", &anywhere()), paths(&[]));
    expect_eq!(find(&graph, "zed", &anywhere()), paths(&["Zed", "Mid"]));
    let level = graph_of_equals();
    expect_eq!(find(&level, "same", &anywhere()), paths(&["A", "B2"]));
}

fn graph_of_equals() -> Graph {
    graph(vec![
        with(record(0, "B2"), "x", text("same")),
        with(record(0, "A"), "x", text("same")),
    ])
}

#[gtest]
fn types_keep_the_records_of_any_of_them_compared_by_key() {
    let typed = |name: &str, kind: &str| RecordInput {
        r#type: Some(kind.to_owned()),
        ..with(record(0, name), "x", text("word"))
    };
    let graph = graph(vec![
        typed("A", "blob"),
        typed("B", "container"),
        with(record(0, "C"), "x", text("word")),
    ]);

    let only = |types: &[&str]| SearchOptions {
        types: types.iter().map(|t| (*t).to_owned()).collect(),
        ..anywhere()
    };

    expect_eq!(find(&graph, "word", &only(&[])), paths(&["A", "B", "C"]));
    expect_eq!(find(&graph, "word", &only(&["container"])), paths(&["B", "C"]));
    expect_eq!(
        find(&graph, "word", &only(&["BLOB", "Container"])),
        paths(&["A", "B", "C"])
    );
    expect_eq!(find(&graph, "word", &only(&["other"])), paths(&[]));
}

#[gtest]
fn the_scope_limits_to_the_records_below_and_the_service_tree_is_left_out_unless_asked() {
    let graph = graph(vec![
        record(0, "Top"),
        with(record(1, "Inner"), "x", text("needle")),
        with(record(0, "Outer"), "x", text("needle")),
        record(0, ".service"),
        with(record(4, "Hidden"), "x", text("needle")),
    ]);
    let scope = |path: &str, service: bool| SearchOptions {
        scope: Some(graph.resolve(&Ref::parse(path)).expect("the record exists")),
        service,
        ..anywhere()
    };

    expect_eq!(find(&graph, "needle", &anywhere()), paths(&["Outer", "Top/Inner"]));
    expect_eq!(find(&graph, "needle", &scope("Top", false)), paths(&["Top/Inner"]));
    expect_eq!(
        find(&graph, "needle", &scope("", false)),
        paths(&["Outer", "Top/Inner"])
    );
    expect_eq!(
        find(&graph, "needle", &scope(".service", false)),
        paths(&[".service/Hidden"])
    );
    let with_service = SearchOptions {
        service: true,
        ..anywhere()
    };
    expect_eq!(
        find(&graph, "needle", &with_service),
        paths(&[".service/Hidden", "Outer", "Top/Inner"])
    );
}

#[gtest]
fn a_text_read_from_a_document_is_searched_as_the_records_own() {
    let graph = graph(vec![record(0, "Scan"), note(0, "Note", "seen by nobody")]);
    let read = Arc::new(Words::of(["The invoice for the Оладьи"]));

    let index = graph.index_words(|idx| (graph.view(idx, true).path == "Scan").then(|| Arc::clone(&read)));

    let find = |words: &str| graph.search_in(&index, words, &anywhere()).len();
    expect_eq!((find("invoice"), find("voice oladi"), find("nobody")), (1, 1, 0));
    let is_by_text = |words: &str| graph.search_in(&index, words, &anywhere())[0].is_by_text;
    expect_eq!((is_by_text("scan"), is_by_text("scan invoice")), (false, true));
}
