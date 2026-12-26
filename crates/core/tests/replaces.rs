//! `replaces`: the built-in relation to the records a record supersedes, its inverse and its cycles.

mod common;

use common::{graph_of, record, run, search};
use googletest::prelude::*;
use serde_json::json;
use typed_graph_core::{FieldValue, Graph, RecordInput, Ref, SearchOptions};

fn replacing(home: usize, name: &str, targets: &[&str]) -> RecordInput {
    RecordInput {
        replaces: Some(
            targets
                .iter()
                .map(|target| FieldValue::Text((*target).into()))
                .collect(),
        ),
        ..record(home, name)
    }
}

fn view(graph: &Graph, path: &str) -> typed_graph_core::RecordView {
    graph.view(graph.resolve(&Ref::parse(path)).expect("the record exists"), true)
}

/// The paths of the records that replace this one, by the inverse's name.
fn replaced_by(graph: &Graph, path: &str) -> Vec<String> {
    view(graph, path)
        .inverses
        .get("replaced by")
        .map(|links| links.iter().map(|link| link.from.path.clone()).collect())
        .unwrap_or_default()
}

fn cycle_warned(graph: &Graph, path: &str) -> bool {
    view(graph, path)
        .problems
        .iter()
        .any(|problem| problem.code == "replacement_cycle" && problem.field.as_deref() == Some("replaces"))
}

fn found(graph: &Graph, replaced: bool) -> Vec<String> {
    let options = SearchOptions {
        replaced,
        ..Default::default()
    };
    let hits = search(graph, "memo", &options);
    hits.iter().map(|&idx| graph.view(idx, true).path).collect()
}

#[gtest]
fn a_replaced_record_shows_what_replaces_it() {
    let graph = graph_of(vec![record(0, "Old"), replacing(0, "New", &["Old"])]);

    expect_eq!(replaced_by(&graph, "Old"), vec!["New"]);
    expect_eq!(replaced_by(&graph, "New"), Vec::<String>::new());
    expect_eq!(view(&graph, "New").replaces, Some(vec![json!({"to": {"path": "Old"}})]));
}

#[gtest]
fn records_on_a_cycle_read_as_current_and_say_so() {
    // Self is a cycle of one, P and Q of two, R replaces P from outside, and Q replaces Z, which is not on it.
    let graph = graph_of(vec![
        replacing(0, "Self", &["Self"]),
        replacing(0, "P", &["Q"]),
        replacing(0, "Q", &["P", "Z"]),
        replacing(0, "R", &["P"]),
        record(0, "Z"),
        record(0, "Fine"),
    ]);

    for path in ["Self", "P", "Q"] {
        expect_that!(cycle_warned(&graph, path), eq(true), "{path} warns");
        expect_eq!(
            replaced_by(&graph, path),
            Vec::<String>::new(),
            "{path} reads as current"
        );
    }
    expect_that!(cycle_warned(&graph, "R"), eq(false));
    expect_that!(cycle_warned(&graph, "Z"), eq(false));
    expect_eq!(replaced_by(&graph, "Z"), vec!["Q"]);
}

#[gtest]
fn search_leaves_out_replaced_records_unless_asked() {
    let mut old = record(0, "Old");
    old.title = Some("memo old".into());
    let mut new = replacing(0, "New", &["Old"]);
    new.title = Some("memo new".into());
    let graph = graph_of(vec![old, new]);

    expect_eq!(found(&graph, false), vec!["New"]);
    expect_eq!(found(&graph, true), vec!["New", "Old"]);
}

#[gtest]
fn replaces_is_written_like_related() {
    let records = vec![
        RecordInput {
            name: "root".into(),
            ..Default::default()
        },
        record(0, "A"),
        record(0, "B"),
        record(0, "C"),
    ];

    let outcome = run(
        records,
        json!([
            {"add": {"path": "C"}, "field": "replaces", "value": {"to": {"path": "B"}}},
            {"add": {"path": "C"}, "field": "replaces", "value": {"to": {"path": "A"}}},
            {"remove": {"path": "C"}, "field": "replaces", "value": {"to": {"path": "B"}}},
        ]),
    )
    .expect("the edits apply");
    let c = outcome.records.iter().find(|record| record.name == "C").expect("C");
    expect_eq!(c.replaces, Some(vec![FieldValue::Text("A".into())]));

    let cleared =
        run(outcome.records, json!([{"unset": {"path": "C"}, "field": "replaces"}])).expect("the edits apply");
    let c = cleared.records.iter().find(|record| record.name == "C").expect("C");
    expect_eq!(c.replaces, None);
}

#[gtest]
fn a_move_rewrites_the_links_of_replaces() {
    let records = vec![
        RecordInput {
            name: "root".into(),
            ..Default::default()
        },
        record(0, "Old"),
        replacing(0, "New", &["Old"]),
        record(0, "Dir"),
    ];

    let outcome = run(records, json!([{"move": {"path": "Old"}, "to": {"path": "Dir"}}])).expect("the edits apply");

    let new = outcome.records.iter().find(|record| record.name == "New").expect("New");
    expect_eq!(new.replaces, Some(vec![FieldValue::Text("Dir/Old".into())]));
}

#[gtest]
fn the_revision_ignores_the_order_of_replaces() {
    let one = graph_of(vec![record(0, "A"), record(0, "B"), replacing(0, "C", &["A", "B"])]);
    let other = graph_of(vec![record(0, "A"), record(0, "B"), replacing(0, "C", &["B", "A"])]);

    expect_eq!(view(&one, "C").revision, view(&other, "C").revision);
}
