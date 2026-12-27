//! `apply` writing declarations, on records held in memory, through the public API.

mod common;

use common::{record, run};
use googletest::prelude::*;
use serde_json::{Value, json};
use typed_graph_core::{
    ApplyOptions, ApplyRefusal, Declarations, Edit, FieldDecl, FieldKind, Outcome, RecordInput, apply,
};

/// A root, a `Shelf` that declares a type, a locked `Vault` and a plain `Plain`.
fn graph() -> Vec<RecordInput> {
    let declares: Declarations = serde_json::from_value(json!({
        "types": {
            "locked": {"unchangeable": true},
            "note": {"description": "a note", "complete": ["due"], "fields": {
                "due": {"kind": "date", "default": "2026-01-01"},
                "tags": {"kind": "text", "many": true},
            }},
        },
        "rules": {"match": [{"pattern": "a/*", "type": "note"}]},
    }))
    .expect("valid declarations");
    let shelf: Declarations =
        serde_json::from_value(json!({"imports": [{"from": "x"}], "fields": {"size": {"kind": "number"}}}))
            .expect("valid declarations");
    vec![
        RecordInput {
            name: "root".into(),
            declares: Some(declares),
            ..Default::default()
        },
        RecordInput {
            declares: Some(shelf),
            ..record(0, "Shelf")
        },
        RecordInput {
            r#type: Some("locked".into()),
            ..record(0, "Vault")
        },
        record(0, "Plain"),
        RecordInput {
            declares: serde_json::from_value(json!({"types": {"q": {"under": ["note"]}}})).ok(),
            ..record(0, "Other")
        },
    ]
}

fn run_on_graph(edits: Value) -> std::result::Result<Outcome, ApplyRefusal> {
    run(graph(), edits)
}

fn declares_of(outcome: &Outcome, name: &str) -> Value {
    let record = outcome
        .records
        .iter()
        .find(|record| record.name == name)
        .expect("the record");
    serde_json::to_value(&record.declares).expect("serialisable")
}

fn at(name: &str) -> Value {
    json!({"path": if name == "root" { "" } else { name }})
}

#[gtest]
fn pieces_and_lists_are_written_at_several_depths() {
    let cases: Vec<(Value, Value)> = vec![
        (
            json!([{"set": at("Plain"), "field": "declares.types.t", "value": {"content": "none"}}]),
            json!({"types": {"t": {"content": "none"}}}),
        ),
        (
            json!([{"set": at("root"), "field": "declares.types.note.fields.due.kind", "value": "text"}]),
            json!({"types": {"locked": {"unchangeable": true}, "note": {"description": "a note", "complete": ["due"],
                "fields": {"due": {"kind": "text", "default": "2026-01-01"},
                "tags": {"kind": "text", "many": true}}}},
                "rules": {"match": [{"pattern": "a/*", "type": "note"}]}}),
        ),
        (
            json!([{"set": at("Plain"), "field": "declares.types.a", "value": {}},
                {"set": at("Plain"), "field": "declares.types.a.children.blob", "value": {"text/*": "a"}}]),
            json!({"types": {"a": {"children": {"blob": {"text/*": "a"}}}}}),
        ),
        (
            json!([{"set": at("Plain"), "field": "declares.types.a", "value": {}},
                {"add": at("Plain"), "field": "declares.types.a.under", "value": "note"}]),
            json!({"types": {"a": {"under": ["note"]}}}),
        ),
        (
            json!([
                {"set": at("Plain"), "field": "declares.types.a", "value": {}},
                {"add": at("Plain"), "field": "declares.types.a.under", "value": "note"},
                {"add": at("Plain"), "field": "declares.types.a.under", "value": "note"},
                {"remove": at("Plain"), "field": "declares.types.a.under", "value": "note"}
            ]),
            json!({"types": {"a": {"under": []}}}),
        ),
        (
            json!([{"set": at("Plain"), "field": "declares.sourceKinds.web", "value": {"description": "w"}},
                {"set": at("Plain"), "field": "declares.sourceKinds.web.description", "value": "x"}]),
            json!({"sourceKinds": {"web": {"description": "x"}}}),
        ),
        (
            json!([{"set": at("Plain"), "field": "declares.rules.match", "value": [{"pattern": "*", "type": "container"}]}]),
            json!({"rules": {"match": [{"pattern": "*", "type": "container"}]}}),
        ),
        (
            json!([{"add": at("root"), "field": "declares.rules.match", "value": {"pattern": "b/*", "type": "note"}}]),
            json!({"types": {"locked": {"unchangeable": true}, "note": {"description": "a note", "complete": ["due"],
                "fields": {"due": {"kind": "date", "default": "2026-01-01"}, "tags": {"kind": "text", "many": true}}}},
                "rules": {"match": [{"pattern": "a/*", "type": "note"}, {"pattern": "b/*", "type": "note"}]}}),
        ),
        (
            json!([{"set": at("Plain"), "field": "declares.fields.g", "value":
                {"kind": "group", "fields": {"x": {"kind": "text"}}}},
                {"set": at("Plain"), "field": "declares.fields.g.fields.y", "value": {"kind": "number"}}]),
            json!({"fields": {"g": {"kind": "group", "fields": {"x": {"kind": "text"}, "y": {"kind": "number"}}}}}),
        ),
        (
            json!([{"set": at("Plain"), "field": "declares.types.a", "value": {"children": {"container": "a"}}},
                {"unset": at("Plain"), "field": "declares.types.a.children.container"},
                {"set": at("Plain"), "field": "declares.rules", "value": {"match": []}}]),
            json!({"types": {"a": {}}}),
        ),
        (
            json!([{"unset": at("Shelf"), "field": "declares.fields.size"}]),
            json!({"imports": [{"from": "x"}]}),
        ),
    ];

    for (edits, expected) in cases {
        let outcome = run_on_graph(edits.clone());

        expect_that!(
            outcome.as_ref().ok().map(|o| declares_of(
                o,
                if edits.to_string().contains("Shelf") {
                    "Shelf"
                } else if edits.to_string().contains("Plain") {
                    "Plain"
                } else {
                    "root"
                }
            )),
            some(eq(&expected)),
            "for {edits}: {:?}",
            outcome.as_ref().err()
        );
    }
}

#[gtest]
fn edits_that_are_refused_say_why() {
    let cases: Vec<(Value, &str)> = vec![
        (
            json!([{"set": at("Plain"), "field": "declares.kinds", "value": 1}]),
            "unknown_field",
        ),
        (
            json!([{"set": at("Plain"), "field": "declares.types.note.colour", "value": 1}]),
            "unknown_field",
        ),
        (
            json!([{"set": at("Plain"), "field": "declares.types.nope.content", "value": "none"}]),
            "unknown_field",
        ),
        (
            json!([{"add": at("Plain"), "field": "declares.types.nope.complete", "value": "x"}]),
            "unknown_field",
        ),
        (
            json!([{"add": at("root"), "field": "declares.types.note.description", "value": "x"}]),
            "invalid_value",
        ),
        (
            json!([{"remove": at("root"), "field": "declares.types", "value": "x"}]),
            "invalid_value",
        ),
        (
            json!([{"set": at("root"), "field": "declares.types.note.content", "value": "both"}]),
            "invalid_value",
        ),
        (
            json!([{"set": at("root"), "field": "declares.types.note.fields.x", "value": {"many": true}}]),
            "invalid_value",
        ),
        (
            json!([{"set": at("root"), "field": "declares.types.note.fields.x", "value": {"kind": "text", "x": 1}}]),
            "invalid_value",
        ),
        (
            json!([{"set": at("Plain"), "field": "declares.types.a", "value": {"children": "x"}},
                {"set": at("Plain"), "field": "declares.types.a.children.container", "value": "y"}]),
            "invalid_value",
        ),
        (
            json!([{"set": at("root"), "field": "declares", "value": []}]),
            "invalid_value",
        ),
        (
            json!([{"set": at("root"), "field": "declares", "value": {"types": {"note": []}}}]),
            "invalid_value",
        ),
        (
            json!([{"add": at("root"), "field": "declares.rules.match", "value": ["b/*", null, "note"]}]),
            "invalid_value",
        ),
        (
            json!([{"set": at("Plain"), "field": "declares.imports", "value": [{"from": "y"}]}]),
            "unsupported",
        ),
        (
            json!([{"set": at("Plain"), "field": "view", "value": {}}]),
            "unsupported",
        ),
        (
            json!([{"set": at("Vault"), "field": "declares.types.t", "value": {}}]),
            "unchangeable",
        ),
    ];

    for (edits, code) in cases {
        let refusal = run_on_graph(edits.clone()).err();

        expect_that!(
            refusal.as_ref().map(|r| r.code),
            some(eq(code)),
            "for {edits}: {refusal:?}"
        );
    }
}

#[gtest]
fn a_field_is_set_as_internal_and_one_that_is_not_says_nothing_of_it() -> Result<()> {
    let outcome = run_on_graph(json!([
        {"set": at("Plain"), "field": "declares.types.t", "value": {"fields": {"a": {"kind": "text"}}}},
        {"set": at("Plain"), "field": "declares.types.t.fields.a.internal", "value": true},
        {"set": at("Plain"), "field": "declares.fields.b", "value": {"kind": "text"}},
        {"set": at("Plain"), "field": "declares.fields.b.internal", "value": true},
        {"set": at("Plain"), "field": "declares.fields.c", "value": {"kind": "text", "internal": false}},
    ]))
    .or_fail()?;

    expect_eq!(
        declares_of(&outcome, "Plain"),
        json!({"types": {"t": {"fields": {"a": {"kind": "text", "internal": true}}}},
            "fields": {"b": {"kind": "text", "internal": true}, "c": {"kind": "text"}}})
    );
    Ok(())
}

#[gtest]
fn what_is_absent_on_the_way_is_made_by_set_and_nothing_by_unset() -> Result<()> {
    let outcome = run_on_graph(json!([
        {"unset": at("Plain"), "field": "declares.types.nope.content"},
        {"remove": at("Plain"), "field": "declares.types.nope.complete", "value": "x"},
        {"unset": at("Plain"), "field": "declares.rules.match"},
    ]))
    .or_fail()?;

    expect_that!(outcome.changed, is_empty());
    Ok(())
}

#[gtest]
fn a_later_edit_uses_what_an_earlier_one_declared_and_create_may_declare() -> Result<()> {
    let outcome = run_on_graph(json!([
        {"set": at("Plain"), "field": "declares.types.t", "value": {"fields": {"n": {"kind": "number"}}}},
        {"create": {"under": at("Plain"), "name": "One", "type": "t", "fields": {"n": 3}}},
        {"create": {"under": at("root"), "name": "Made", "fields": {"declares.types.u": {"content": "none"}}}},
    ]))
    .or_fail()?;

    expect_eq!(
        declares_of(&outcome, "Made"),
        json!({"types": {"u": {"content": "none"}}})
    );
    expect_eq!(outcome.changed.len(), 3);
    Ok(())
}

#[gtest]
fn a_date_default_stays_a_date_and_an_invalid_one_is_refused() -> Result<()> {
    let outcome = run_on_graph(json!([{"set": at("Plain"), "field": "declares.fields.when",
        "value": {"kind": "date", "default": "2026-02-03"}}]))
    .or_fail()?;
    let record = outcome.records.iter().find(|r| r.name == "Plain").or_fail()?;
    let default = record
        .declares
        .as_ref()
        .and_then(|d| d.fields.get("when"))
        .and_then(|f| f.default.as_ref());

    expect_eq!(format!("{default:?}"), "Some(Date(\"2026-02-03\"))");
    let refused = run_on_graph(json!([{"set": at("Plain"), "field": "declares.fields.when",
        "value": {"kind": "date", "default": "soon"}}]));
    expect_eq!(
        refused.err().map(|r| (r.code, r.edit)),
        Some(("invalid_value", Some(0)))
    );
    Ok(())
}

#[gtest]
fn only_the_record_written_is_refused_for_an_invalid_declaration() -> Result<()> {
    // `Plain` declaring a bad `children` is refused, with the first edit that touched it.
    let own = run_on_graph(json!([
        {"set": at("root"), "field": "declares.types.note.description", "value": "x"},
        {"set": at("Plain"), "field": "declares.types.t", "value": {"children": "nowhere"}},
    ]));
    // Removing a type another record's declarations name is reported on that record.
    let other = run_on_graph(json!([{"unset": at("root"), "field": "declares.rules"},
        {"unset": at("root"), "field": "declares.types.note"}]))
    .or_fail()?;
    // The second edit repairs the first.
    let repaired = run_on_graph(json!([
        {"set": at("Plain"), "field": "declares.types.t", "value": {"children": "later"}},
        {"set": at("Plain"), "field": "declares.types.later", "value": {}},
    ]));

    expect_eq!(own.err().map(|r| (r.code, r.edit)), Some(("invalid_value", Some(1))));
    expect_that!(
        other
            .applied
            .problems
            .iter()
            .any(|e| e.problem.code == "invalid_declaration"),
        eq(true)
    );
    expect_that!(repaired.is_ok(), eq(true));
    Ok(())
}

#[gtest]
fn imports_are_kept_when_something_else_changes_and_may_be_cleared() -> Result<()> {
    let kept = run_on_graph(json!([{"set": at("Shelf"), "field": "declares.fields.size", "value": {"kind": "text"}}]))
        .or_fail()?;
    let cleared = run_on_graph(json!([{"set": at("Shelf"), "field": "declares.imports", "value": []}])).or_fail()?;
    let same =
        run_on_graph(json!([{"set": at("Shelf"), "field": "declares.imports", "value": [{"from": "x"}]}])).or_fail()?;

    expect_eq!(declares_of(&kept, "Shelf")["imports"], json!([{"from": "x"}]));
    expect_that!(declares_of(&cleared, "Shelf").get("imports"), none());
    expect_that!(same.changed, is_empty());
    Ok(())
}

#[gtest]
fn nothing_left_is_no_declarations_and_the_same_value_is_no_change() -> Result<()> {
    let emptied = run_on_graph(json!([{"unset": at("Shelf"), "field": "declares"}])).or_fail()?;
    let cleared = run_on_graph(json!([
        {"unset": at("Shelf"), "field": "declares.imports"},
        {"unset": at("Shelf"), "field": "declares.fields.size"},
    ]))
    .or_fail()?;
    let same =
        run_on_graph(json!([{"set": at("root"), "field": "declares.types.locked", "value": {"unchangeable": true}}]))
            .or_fail()?;

    expect_that!(emptied.records[1].declares.is_none(), eq(true));
    expect_that!(cleared.records[1].declares.is_none(), eq(true));
    expect_that!(same.changed, is_empty());
    Ok(())
}

#[gtest]
fn reordering_fields_is_a_change() -> Result<()> {
    let outcome = run_on_graph(
        json!([{"set": at("root"), "field": "declares.types.note.fields", "value": {
        "tags": {"kind": "text", "many": true}, "due": {"kind": "date", "default": "2026-01-01"}}}]),
    )
    .or_fail()?;

    expect_eq!(outcome.changed.len(), 1);
    expect_that!(outcome.metadata_kept.contains(&0), eq(true));
    let order: Vec<&String> = outcome.records[0].declares.as_ref().or_fail()?.types["note"]
        .fields
        .keys()
        .collect();
    expect_eq!(order, vec!["tags", "due"]);
    Ok(())
}

#[gtest]
fn an_invalid_default_that_is_already_there_blocks_nothing() -> Result<()> {
    let mut records = graph();
    records[3].declares =
        Some(serde_json::from_value(json!({"fields": {"when": {"kind": "date", "default": "soon"}}})).or_fail()?);
    let edits: Vec<Edit> = serde_json::from_value(json!([
        {"set": at("Plain"), "field": "declares.fields.other", "value": {"kind": "text"}}]))
    .or_fail()?;

    let outcome = apply(records, &edits, &ApplyOptions::default(), &mut || "id".to_owned());

    expect_that!(outcome.is_ok(), eq(true));
    Ok(())
}

#[gtest]
fn field_decl_of_kind_is_what_a_bare_kind_reads_as() -> Result<()> {
    let decl: FieldDecl = serde_json::from_value(json!({"kind": "text"})).or_fail()?;

    expect_eq!(decl.kind, FieldKind::Text);
    Ok(())
}
