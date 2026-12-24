//! `origin`: who wrote a record, and which parts nobody has checked since an agent wrote them.

use googletest::prelude::*;
use indexmap::IndexMap;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use typed_graph_core::{
    ApplyOptions, ApplyRefusal, BlobInfo, Declarations, Edit, FieldDecl, FieldKind, FieldValue, Origin, Outcome,
    RecordInput, TypeDecl, Writer, apply,
};

fn record(home: usize, name: &str) -> RecordInput {
    RecordInput {
        home: Some(home),
        name: name.to_owned(),
        ..Default::default()
    }
}

fn origin(by: Option<Writer>, unconfirmed: &[&str]) -> Origin {
    Origin {
        by,
        unconfirmed: unconfirmed
            .iter()
            .map(|part| (*part).to_owned())
            .collect::<BTreeSet<_>>(),
    }
}

fn text(value: &str) -> FieldValue {
    FieldValue::Text(value.into())
}

/// The root, which declares the fields and an unchangeable type, then 1 `Dir`, 2 `Doc` with a field and a link,
/// 3 `Locked`, 4 `Note` (a markdown file) and 5 `Fresh` (an untouched record).
fn graph() -> Vec<RecordInput> {
    let fields: IndexMap<String, FieldDecl> = [
        (
            "tags".to_owned(),
            FieldDecl {
                many: true,
                ..FieldDecl::of_kind(FieldKind::Text)
            },
        ),
        ("signed".to_owned(), FieldDecl::of_kind(FieldKind::Date)),
    ]
    .into_iter()
    .collect();
    let types = [(
        "locked".to_owned(),
        TypeDecl {
            unchangeable: Some(true),
            ..Default::default()
        },
    )]
    .into_iter()
    .collect();
    let root = RecordInput {
        name: "root".into(),
        declares: Some(Declarations {
            fields,
            types,
            ..Default::default()
        }),
        ..Default::default()
    };
    let mut doc = record(0, "Doc");
    doc.fields
        .insert("signed".into(), FieldValue::Date("2026-01-01".into()));
    doc.fields.insert("tags".into(), FieldValue::Many(vec![text("a")]));
    let note = RecordInput {
        blob: Some(BlobInfo {
            media_type: "text/markdown".into(),
            extension: "md".into(),
            size: 0,
            hash: String::new(),
        }),
        text: Some("hi".into()),
        ..record(0, "Note")
    };
    let locked = RecordInput {
        r#type: Some("locked".into()),
        ..record(0, "Locked")
    };
    vec![root, record(0, "Dir"), doc, locked, note, record(0, "Fresh")]
}

fn with_origin(mut records: Vec<RecordInput>, name: &str, origin: Origin) -> Vec<RecordInput> {
    for record in &mut records {
        if record.name == name {
            record.origin = Some(origin.clone());
        }
    }
    records
}

fn run(records: Vec<RecordInput>, edits: Value, who: Option<Writer>) -> std::result::Result<Outcome, ApplyRefusal> {
    let edits: Vec<Edit> = serde_json::from_value(edits).expect("the edits are valid");
    let mut new_id = || "id".to_owned();
    let options = ApplyOptions {
        r#as: who,
        ..Default::default()
    };
    apply(records, &edits, &options, &mut new_id)
}

fn origin_of(outcome: &Outcome, name: &str) -> Option<Origin> {
    outcome
        .records
        .iter()
        .find(|record| record.name == name)
        .and_then(|record| record.origin.clone())
}

fn path(p: &str) -> Value {
    json!({"path": p})
}

fn code(result: std::result::Result<Outcome, ApplyRefusal>) -> Option<&'static str> {
    result.err().map(|refusal| refusal.code)
}

#[gtest]
fn an_agent_lists_each_part_it_writes() -> Result<()> {
    let agent = Some(Writer::Agent);
    let listed = |edits: Value, name: &str| -> Option<Origin> {
        origin_of(&run(graph(), edits, agent).expect("the edits apply"), name)
    };
    let table = [
        (
            "create",
            json!([{"create": {"under": path(""), "name": "New", "type": "locked", "title": "T",
                "fields": {"signed": "2026-02-02", "tags": ["x"]},
                "content": {"mediaType": "text/plain", "bytes": "aGk="}}}]),
            "New",
            origin(Some(Writer::Agent), &["content", "signed", "tags", "title", "type"]),
        ),
        (
            "set",
            json!([{"set": path("Doc"), "field": "signed", "value": "2026-05-05"}]),
            "Doc",
            origin(None, &["signed"]),
        ),
        (
            "unset",
            json!([{"unset": path("Doc"), "field": "signed"}]),
            "Doc",
            origin(None, &["signed"]),
        ),
        (
            "add",
            json!([{"add": path("Doc"), "field": "tags", "value": "b"}]),
            "Doc",
            origin(None, &["tags"]),
        ),
        (
            "remove",
            json!([{"remove": path("Doc"), "field": "tags", "value": "a"}]),
            "Doc",
            origin(None, &["tags"]),
        ),
        (
            "content",
            json!([{"content": path("Note"), "blob": {"mediaType": "text/markdown", "bytes": "aGkh"}}]),
            "Note",
            origin(None, &["content"]),
        ),
        (
            "move to another home",
            json!([{"move": path("Doc"), "to": path("Dir")}]),
            "Doc",
            origin(None, &["parent"]),
        ),
    ];

    for (what, edits, name, expected) in table {
        expect_eq!(listed(edits, name), Some(expected), "{what}");
    }
    Ok(())
}

#[gtest]
fn an_agent_lists_nothing_for_a_rename_or_an_edit_that_changes_nothing() {
    let agent = Some(Writer::Agent);
    for (what, edits) in [
        (
            "rename",
            json!([{"move": path("Doc"), "to": path(""), "name": "Paper"}]),
        ),
        (
            "same value",
            json!([{"set": path("Doc"), "field": "signed", "value": "2026-01-01"}]),
        ),
        ("unset of nothing", json!([{"unset": path("Doc"), "field": "title"}])),
        ("identify", json!([{"identify": path("Doc")}])),
        ("delete", json!([{"delete": path("Fresh")}])),
    ] {
        let outcome = run(graph(), edits, agent).expect("the edits apply");

        expect_eq!(origin_of(&outcome, "Doc"), None, "{what}");
    }
}

#[gtest]
fn a_person_takes_a_part_out_even_when_the_value_was_the_same_and_by_stays() -> Result<()> {
    let records = with_origin(
        graph(),
        "Doc",
        origin(Some(Writer::Agent), &["signed", "tags", "title"]),
    );

    let outcome = run(
        records,
        json!([{"set": path("Doc"), "field": "signed", "value": "2026-01-01"}]),
        Some(Writer::Person),
    )
    .or_fail()?;

    expect_eq!(
        origin_of(&outcome, "Doc"),
        Some(origin(Some(Writer::Agent), &["tags", "title"]))
    );
    expect_eq!(outcome.changed.len(), 1);
    Ok(())
}

#[gtest]
fn a_person_leaves_no_origin_when_nothing_is_left() -> Result<()> {
    let records = with_origin(graph(), "Doc", origin(None, &["signed"]));

    let outcome = run(
        records,
        json!([{"set": path("Doc"), "field": "signed", "value": "2026-01-01"}]),
        Some(Writer::Person),
    )
    .or_fail()?;

    expect_eq!(origin_of(&outcome, "Doc"), None);
    Ok(())
}

#[gtest]
fn without_as_an_existing_origin_is_untouched_also_on_the_parts_written() -> Result<()> {
    let kept = origin(Some(Writer::Agent), &["signed"]);
    let records = with_origin(graph(), "Doc", kept.clone());

    let outcome = run(
        records,
        json!([{"set": path("Doc"), "field": "tags", "value": ["z"]},
            {"set": path("Doc"), "field": "signed", "value": "2026-09-09"}]),
        None,
    )
    .or_fail()?;

    expect_eq!(origin_of(&outcome, "Doc"), Some(kept));
    Ok(())
}

#[gtest]
fn a_person_creates_with_by_and_nothing_unconfirmed() -> Result<()> {
    let outcome = run(
        graph(),
        json!([{"create": {"under": path(""), "name": "New", "title": "T"}}]),
        Some(Writer::Person),
    )
    .or_fail()?;

    expect_eq!(origin_of(&outcome, "New"), Some(origin(Some(Writer::Person), &[])));
    Ok(())
}

#[gtest]
fn confirm_takes_out_one_part_or_all_and_a_part_not_listed_changes_nothing() -> Result<()> {
    let records = with_origin(
        graph(),
        "Doc",
        origin(Some(Writer::Agent), &["signed", "tags", "title"]),
    );
    let person = Some(Writer::Person);

    let one = run(
        records.clone(),
        json!([{"confirm": path("Doc"), "field": "tags"}]),
        person,
    )
    .or_fail()?;
    let all = run(records.clone(), json!([{"confirm": path("Doc")}]), person).or_fail()?;
    let unlisted = run(records, json!([{"confirm": path("Doc"), "field": "aliases"}]), person).or_fail()?;

    expect_eq!(
        origin_of(&one, "Doc"),
        Some(origin(Some(Writer::Agent), &["signed", "title"]))
    );
    expect_eq!(origin_of(&all, "Doc"), Some(origin(Some(Writer::Agent), &[])));
    expect_eq!(unlisted.changed.len(), 0);
    Ok(())
}

#[gtest]
fn a_confirmation_holds_when_a_link_of_the_record_is_rewritten_in_the_same_apply() -> Result<()> {
    let mut records = with_origin(graph(), "Doc", origin(Some(Writer::Agent), &["related", "title"]));
    records[2].related = Some(vec![text("Fresh")]);

    let outcome = run(
        records,
        json!([
            {"move": path("Fresh"), "to": path("Dir")},
            {"confirm": path("Doc"), "field": "related"},
            {"set": path("Doc"), "field": "title", "value": "New"},
        ]),
        Some(Writer::Person),
    )
    .or_fail()?;

    expect_eq!(origin_of(&outcome, "Doc"), Some(origin(Some(Writer::Agent), &[])));
    expect_eq!(
        outcome.records.iter().find(|r| r.name == "Doc").or_fail()?.related,
        Some(vec![text("Dir/Fresh")])
    );
    Ok(())
}

#[gtest]
fn confirm_refuses_a_part_there_is_none_of_but_takes_one_listed_whose_field_is_gone() -> Result<()> {
    let records = with_origin(graph(), "Doc", origin(Some(Writer::Agent), &["gone", "title"]));
    let person = Some(Writer::Person);

    let misspelt = run(
        records.clone(),
        json!([{"confirm": path("Doc"), "field": "titel"}]),
        person,
    );
    let no_origin = run(graph(), json!([{"confirm": path("Doc"), "field": "titel"}]), person);
    let gone = run(records, json!([{"confirm": path("Doc"), "field": "gone"}]), person).or_fail()?;
    let confirm_root = |field: &str| run(graph(), json!([{"confirm": path(""), "field": field}]), person);

    expect_eq!(code(misspelt), Some("unknown_field"));
    expect_eq!(code(no_origin), Some("unknown_field"));
    expect_eq!(code(confirm_root("declares.typs.locked")), Some("unknown_field"));
    expect_eq!(code(confirm_root("declares.types.loked")), Some("unknown_field"));
    expect_eq!(code(confirm_root("declares.types.locked")), None);
    expect_eq!(code(confirm_root("declares")), None);
    expect_eq!(origin_of(&gone, "Doc"), Some(origin(Some(Writer::Agent), &["title"])));
    Ok(())
}

#[gtest]
fn confirm_is_allowed_on_an_unchangeable_record_and_only_as_a_person() -> Result<()> {
    let records = with_origin(graph(), "Locked", origin(None, &["title"]));
    let edits = json!([{"confirm": path("Locked")}]);

    let confirmed = run(records.clone(), edits.clone(), Some(Writer::Person)).or_fail()?;

    expect_eq!(origin_of(&confirmed, "Locked"), None);
    expect_eq!(
        code(run(records.clone(), edits.clone(), Some(Writer::Agent))),
        Some("writes_origin")
    );
    expect_eq!(code(run(records, edits, None)), Some("writes_origin"));
    Ok(())
}

#[gtest]
fn taking_out_a_part_takes_out_what_is_below_it_by_path() -> Result<()> {
    let listed = [
        "declares.types.agreement.title",
        "declares.typesetting",
        "declares.sourceKinds.web",
    ];
    let records = with_origin(graph(), "Doc", origin(None, &listed));

    let outcome = run(
        records,
        json!([{"confirm": path("Doc"), "field": "declares.types"}]),
        Some(Writer::Person),
    )
    .or_fail()?;

    expect_eq!(
        origin_of(&outcome, "Doc"),
        Some(origin(None, &["declares.sourceKinds.web", "declares.typesetting"]))
    );
    Ok(())
}

#[gtest]
fn an_edit_never_writes_origin() {
    let agent = Some(Writer::Agent);
    for edits in [
        json!([{"set": path("Doc"), "field": "origin", "value": {"by": "person"}}]),
        json!([{"unset": path("Doc"), "field": "origin"}]),
        json!([{"add": path("Doc"), "field": "origin.unconfirmed", "value": "x"}]),
        json!([{"remove": path("Doc"), "field": "origin.unconfirmed", "value": "x"}]),
        json!([{"create": {"under": path(""), "name": "New", "fields": {"origin": {"by": "person"}}}}]),
    ] {
        expect_eq!(
            code(run(graph(), edits.clone(), agent)),
            Some("writes_origin"),
            "{edits}"
        );
        expect_eq!(
            code(run(graph(), edits.clone(), None)),
            Some("writes_origin"),
            "{edits}"
        );
    }
}

#[gtest]
fn a_copy_gets_the_origin_of_the_apply_never_the_originals() -> Result<()> {
    let mut source = RecordInput {
        title: Some("T".into()),
        related: Some(vec![text("Doc")]),
        replaces: Some(vec![text("Fresh")]),
        origin: Some(origin(Some(Writer::Person), &["title"])),
        declares: Some(Declarations::default()),
        r#trait: Some(json!({})),
        view: Some(json!({"query": ""})),
        mount: Some(json!({})),
        settings: Some(json!({})),
        ..record(0, "Source")
    };
    source.fields.insert("tags".into(), FieldValue::Many(vec![text("a")]));
    source.blob = Some(BlobInfo {
        media_type: "text/plain".into(),
        extension: "txt".into(),
        size: 0,
        hash: String::new(),
    });
    let mut records = graph();
    records.push(source);
    let edits = json!([{"copy": path("Source"), "to": path("Dir")}]);
    let copy_of = |outcome: &Outcome| {
        outcome
            .records
            .iter()
            .filter(|record| record.name == "Source")
            .nth(1)
            .and_then(|record| record.origin.clone())
    };

    let by_nobody = run(records.clone(), edits.clone(), None).or_fail()?;
    let by_person = run(records.clone(), edits.clone(), Some(Writer::Person)).or_fail()?;
    let by_agent = run(records, edits, Some(Writer::Agent)).or_fail()?;

    expect_eq!(copy_of(&by_nobody), None);
    expect_eq!(copy_of(&by_person), Some(origin(Some(Writer::Person), &[])));
    expect_eq!(
        copy_of(&by_agent),
        Some(origin(
            Some(Writer::Agent),
            &[
                "content", "declares", "mount", "related", "replaces", "settings", "tags", "title", "trait", "view"
            ]
        ))
    );
    Ok(())
}

#[gtest]
fn a_built_in_part_stored_malformed_is_not_written_over_by_an_edit_to_it() -> Result<()> {
    let mut records = graph();
    records[2]
        .fields
        .insert("title".into(), FieldValue::Number(typed_graph_core::Number::Integer(5)));

    let refused = run(
        records.clone(),
        json!([{"set": path("Doc"), "field": "title", "value": "T"}]),
        None,
    );
    let elsewhere = run(
        records,
        json!([{"set": path("Doc"), "field": "signed", "value": "2026-05-05"}]),
        None,
    );

    let refusal = refused.err().or_fail()?;
    expect_eq!(refusal.code, "invalid_value");
    expect_that!(
        refusal.message,
        all![
            contains_substring("Doc"),
            contains_substring("title"),
            contains_substring("by hand")
        ]
    );
    expect_that!(elsewhere, ok(anything()));
    Ok(())
}

#[gtest]
fn a_field_called_origin_is_never_overwritten_by_an_apply_as_somebody() -> Result<()> {
    let mut records = graph();
    records[2].fields.insert("origin".into(), text("Italy"));
    let edits = json!([{"set": path("Doc"), "field": "signed", "value": "2026-05-05"}]);

    let as_agent = run(records.clone(), edits.clone(), Some(Writer::Agent));
    let as_nobody = run(records, edits, None);

    expect_eq!(code(as_agent), Some("invalid_value"));
    expect_that!(as_nobody, ok(anything()));
    Ok(())
}

#[gtest]
fn a_move_that_leaves_an_alias_is_refused_over_a_malformed_aliases() {
    let mut records = graph();
    records[2].fields.insert(
        "aliases".into(),
        FieldValue::Many(vec![FieldValue::Number(typed_graph_core::Number::Integer(1))]),
    );

    let result = run(records, json!([{"move": path("Doc"), "to": path("Dir")}]), None);

    expect_eq!(code(result), Some("invalid_value"));
}
