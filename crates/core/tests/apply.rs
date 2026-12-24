//! `apply` on records held in memory, through the public API.

use googletest::prelude::*;
use indexmap::IndexMap;
use serde_json::{Value, json};
use std::collections::HashMap;
use typed_graph_core::{
    ApplyOptions, ApplyRefusal, BlobInfo, ChildTypes, Declarations, Edit, FieldDecl, FieldKind, FieldValue, Graph,
    Number, Outcome, RecordInput, Ref, SourceKind, TypeDecl, apply,
};

fn record(home: usize, name: &str) -> RecordInput {
    RecordInput {
        home: Some(home),
        name: name.to_owned(),
        ..Default::default()
    }
}

fn note(home: usize, name: &str) -> RecordInput {
    let blob = BlobInfo {
        media_type: "text/markdown".into(),
        extension: "md".into(),
        size: 0,
        hash: String::new(),
    };
    RecordInput {
        blob: Some(blob),
        ..record(home, name)
    }
}

fn typed(mut input: RecordInput, type_name: &str) -> RecordInput {
    input.r#type = Some(type_name.to_owned());
    input
}

fn text(value: &str) -> FieldValue {
    FieldValue::Text(value.into())
}

fn field(kind: FieldKind) -> FieldDecl {
    FieldDecl::of_kind(kind)
}

fn many(kind: FieldKind) -> FieldDecl {
    FieldDecl {
        many: true,
        ..field(kind)
    }
}

fn choice(choices: &[&str]) -> FieldDecl {
    FieldDecl {
        choices: Some(choices.iter().map(|c| (*c).to_owned()).collect()),
        ..field(FieldKind::Choice)
    }
}

fn group(entries: &[(&str, FieldDecl)]) -> FieldDecl {
    FieldDecl {
        fields: entries
            .iter()
            .map(|(name, decl)| ((*name).to_owned(), decl.clone()))
            .collect(),
        ..field(FieldKind::Group)
    }
}

/// A graph of: the root declaring fields and types; `Purchases` (a shelf, whose children are purchases) holding
/// `Laptop`; `Locked` (unchangeable); a note `Notes`.
fn graph() -> Vec<RecordInput> {
    let fields: IndexMap<String, FieldDecl> = [
        ("tags", many(FieldKind::Text)),
        ("signed", field(FieldKind::Date)),
        ("at", field(FieldKind::Datetime)),
        ("rank", choice(&["a", "b"])),
        ("friend", field(FieldKind::Link)),
        ("friends", many(FieldKind::Link)),
        ("origin_source", field(FieldKind::Source)),
        (
            "publish",
            group(&[
                ("address", field(FieldKind::Text)),
                ("visible", field(FieldKind::Boolean)),
            ]),
        ),
        ("count", field(FieldKind::Number)),
    ]
    .into_iter()
    .map(|(name, decl)| (name.to_owned(), decl))
    .collect();
    let types: IndexMap<String, TypeDecl> = [
        (
            "shelf".to_owned(),
            TypeDecl {
                children: Some(ChildTypes::Name("purchase".into())),
                ..Default::default()
            },
        ),
        (
            "purchase".to_owned(),
            TypeDecl {
                fields: [("price".to_owned(), field(FieldKind::Number))].into_iter().collect(),
                complete: vec!["price".into()],
                ..Default::default()
            },
        ),
        (
            "locked".to_owned(),
            TypeDecl {
                unchangeable: Some(true),
                ..Default::default()
            },
        ),
    ]
    .into_iter()
    .collect();
    let declares = Declarations {
        fields,
        types,
        source_kinds: [(
            "web".to_owned(),
            SourceKind {
                description: "a page".into(),
            },
        )]
        .into_iter()
        .collect(),
        ..Default::default()
    };
    vec![
        RecordInput {
            name: "root".into(),
            declares: Some(declares),
            ..Default::default()
        },
        typed(record(0, "Purchases"), "shelf"),
        record(1, "Laptop"),
        typed(record(0, "Locked"), "locked"),
        note(0, "Notes"),
    ]
}

fn run(records: Vec<RecordInput>, edits: Value) -> std::result::Result<Outcome, ApplyRefusal> {
    run_with(records, edits, &ApplyOptions::default())
}

fn run_with(
    records: Vec<RecordInput>,
    edits: Value,
    options: &ApplyOptions,
) -> std::result::Result<Outcome, ApplyRefusal> {
    let edits: Vec<Edit> = serde_json::from_value(edits).expect("the edits are valid JSON edits");
    let mut count = 0;
    let mut new_id = || {
        count += 1;
        format!("id{count}")
    };
    apply(records, &edits, options, &mut new_id)
}

fn refusal_code(result: std::result::Result<Outcome, ApplyRefusal>) -> Option<&'static str> {
    result.err().map(|refusal| refusal.code)
}

fn find<'a>(outcome: &'a Outcome, name: &str) -> &'a RecordInput {
    outcome
        .records
        .iter()
        .find(|record| record.name == name)
        .expect("a record with the name")
}

fn problem_codes(refusal: &ApplyRefusal) -> Vec<&str> {
    refusal.problems.iter().map(|e| e.problem.code.as_str()).collect()
}

fn path(p: &str) -> Value {
    json!({"path": p})
}

#[gtest]
fn create_under_a_container_gets_the_childs_type_and_what_it_lacks() -> Result<()> {
    let outcome = run(
        graph(),
        json!([{"create": {"under": path("Purchases"), "name": "Phone", "title": "A phone", "fields": {"tags": ["x"]}}}]),
    )
    .or_fail()?;

    let view = &outcome.applied.changed[0];
    expect_eq!(view.path, "Purchases/Phone");
    expect_eq!(view.resolved.name, "purchase");
    expect_eq!(view.missing, vec!["price"]);
    expect_eq!(view.title, "A phone");
    expect_eq!(
        find(&outcome, "Phone").fields["tags"],
        FieldValue::Many(vec![text("x")])
    );
    expect_eq!(outcome.origins.last().copied(), Some(None));
    Ok(())
}

#[gtest]
fn create_a_blob_carries_its_info_and_bytes() -> Result<()> {
    let edit = json!([{"create": {"under": path("Purchases/Laptop"), "name": "receipt",
        "content": {"mediaType": "application/pdf", "bytes": "JVBERi0="}}}]);

    let outcome = run(graph(), edit).or_fail()?;

    let created = find(&outcome, "receipt");
    let info = created.blob.clone().or_fail()?;
    expect_eq!(info.media_type, "application/pdf");
    expect_eq!(info.extension, "pdf");
    expect_eq!(info.size, 5);
    expect_that!(info.hash, starts_with("sha256:"));
    let index = outcome.changed[0];
    expect_eq!(outcome.content[&index], Some(b"%PDF-".to_vec()));
    Ok(())
}

#[gtest]
fn markdown_with_no_extension_named_is_written_md() -> Result<()> {
    let edit = json!([{"create": {"under": path("Purchases/Laptop"), "name": "notes",
        "content": {"mediaType": "text/markdown", "bytes": "IyBJZGVhCg=="}}}]);

    let outcome = run(graph(), edit).or_fail()?;

    expect_eq!(find(&outcome, "notes").blob.clone().or_fail()?.extension, "md");
    Ok(())
}

#[gtest]
fn create_under_a_blob_without_children_gives_it_its_first_child() -> Result<()> {
    let outcome = run(graph(), json!([{"create": {"under": path("Notes"), "name": "x"}}])).or_fail()?;

    expect_eq!(find(&outcome, "x").home, Some(4));
    Ok(())
}

#[gtest]
fn add_and_remove_on_a_many_field_and_no_ops_change_nothing() -> Result<()> {
    let edits = json!([
        {"add": path("Purchases/Laptop"), "field": "tags", "value": "a"},
        {"add": path("Purchases/Laptop"), "field": "tags", "value": "b"},
        {"add": path("Purchases/Laptop"), "field": "tags", "value": "a"},
        {"remove": path("Purchases/Laptop"), "field": "tags", "value": "b"},
        {"remove": path("Purchases/Laptop"), "field": "tags", "value": "zzz"},
    ]);

    let outcome = run(graph(), edits).or_fail()?;

    expect_eq!(
        find(&outcome, "Laptop").fields["tags"],
        FieldValue::Many(vec![text("a")])
    );
    let nothing = run(
        graph(),
        json!([
            {"remove": path("Purchases/Laptop"), "field": "tags", "value": "a"},
            {"unset": path("Purchases/Laptop"), "field": "signed"},
            {"identify": path("Notes")},
        ]),
    )
    .or_fail()?;
    // Only `identify` changed something.
    expect_eq!(nothing.changed.len(), 1);
    Ok(())
}

#[gtest]
fn a_no_op_apply_changes_nothing() -> Result<()> {
    let outcome = run(
        graph(),
        json!([{"unset": path("Purchases/Laptop"), "field": "tags"}, {"set": path("Purchases/Laptop"), "field": "count", "value": 1},
               {"set": path("Purchases/Laptop"), "field": "count", "value": 1}]),
    )
    .or_fail()?;

    expect_eq!(outcome.applied.changed.len(), 1);
    expect_eq!(outcome.changed.len(), 1);

    let unchanged = run(graph(), json!([{"unset": path("Purchases/Laptop"), "field": "tags"}])).or_fail()?;
    expect_eq!(unchanged.applied.changed.len(), 0);
    expect_eq!(unchanged.changed.len(), 0);
    expect_eq!(unchanged.deleted.len(), 0);
    Ok(())
}

#[gtest]
fn add_on_a_field_that_is_not_many_is_invalid_value() {
    let result = run(
        graph(),
        json!([{"add": path("Purchases/Laptop"), "field": "signed", "value": "2026-01-01"}]),
    );

    expect_eq!(refusal_code(result), Some("invalid_value"));
}

#[gtest]
fn each_kind_is_converted_and_checked() -> Result<()> {
    let laptop = path("Purchases/Laptop");
    let outcome = run(
        graph(),
        json!([
            {"set": laptop, "field": "signed", "value": "2026-12-01"},
            {"set": laptop, "field": "at", "value": "2026-12-01T09:30:00+01:00"},
            {"set": laptop, "field": "count", "value": 3},
            {"set": laptop, "field": "rank", "value": "b"},
            {"set": laptop, "field": "friend", "value": {"to": path("Notes")}},
            {"set": laptop, "field": "friends", "value": [{"to": {"id": "n1"}, "note": "see"}]},
            {"set": laptop, "field": "publish", "value": {"address": "x", "visible": true}},
        ]),
    )
    .or_fail()?;

    let fields = &find(&outcome, "Laptop").fields;
    expect_eq!(fields["signed"], FieldValue::Date("2026-12-01".into()));
    expect_eq!(fields["at"], FieldValue::Datetime("2026-12-01T09:30:00+01:00".into()));
    expect_eq!(fields["count"], FieldValue::Number(Number::Integer(3)));
    expect_eq!(fields["friend"], text("Notes"));
    let FieldValue::Many(friends) = &fields["friends"] else {
        return fail!("friends is an array");
    };
    let FieldValue::Group(link) = &friends[0] else {
        return fail!("a link with a note is a table");
    };
    expect_eq!(link["to"], text("id:n1"));
    expect_eq!(link["note"], text("see"));
    Ok(())
}

#[gtest]
fn values_that_cannot_be_the_kind_are_refused() {
    let laptop = path("Purchases/Laptop");
    let set = |field: &str, value: Value| {
        refusal_code(run(graph(), json!([{"set": laptop, "field": field, "value": value}])))
    };

    expect_eq!(set("signed", json!("2026-02-30")), Some("invalid_value"));
    expect_eq!(set("at", json!("2026-12-01T09:30:00")), Some("invalid_value"));
    expect_eq!(set("rank", json!("c")), Some("invalid_value"));
    expect_eq!(set("count", json!("3")), Some("invalid_value"));
    expect_eq!(set("friend", json!("Notes")), Some("invalid_value"));
    expect_eq!(set("publish", json!({"address": 3})), Some("invalid_value"));
}

#[gtest]
fn unknown_fields_and_undeclared_group_entries_are_refused() {
    let laptop = path("Purchases/Laptop");

    let unknown = run(graph(), json!([{"set": laptop, "field": "nothing", "value": 1}]));
    let entry = run(
        graph(),
        json!([{"set": laptop, "field": "publish", "value": {"address": "x", "extra": 1}}]),
    );

    expect_eq!(refusal_code(unknown), Some("unknown_field"));
    expect_eq!(refusal_code(entry), Some("unknown_field"));
}

#[gtest]
fn parts_that_are_not_written_yet_are_unsupported() {
    let laptop = path("Purchases/Laptop");
    let edit = |field: &str| refusal_code(run(graph(), json!([{"set": laptop, "field": field, "value": {}}])));

    expect_eq!(edit("view"), Some("unsupported"));
    expect_eq!(edit("trait"), Some("unsupported"));
    expect_eq!(edit("publish.address"), Some("unsupported"));
    expect_eq!(edit("id"), Some("invalid_value"));
    expect_eq!(edit("parent"), Some("invalid_value"));
    let by_name = run(graph(), json!([{"identify": {"name": "Laptop"}}]));
    expect_eq!(refusal_code(by_name), Some("unsupported"));
}

#[gtest]
fn a_source_of_an_undeclared_kind_is_written_and_reported() -> Result<()> {
    let outcome = run(
        graph(),
        json!([{"add": path("Purchases/Laptop"), "field": "sources", "value": {"at": "http://x", "kind": "paper"}}]),
    )
    .or_fail()?;

    expect_eq!(find(&outcome, "Laptop").sources.as_ref().map(Vec::len), Some(1));
    let codes: Vec<&str> = outcome
        .applied
        .problems
        .iter()
        .map(|p| p.problem.code.as_str())
        .collect();
    expect_eq!(codes, vec!["unknown_source_kind"]);
    expect_eq!(outcome.applied.problems[0].record.path, "Purchases/Laptop");
    Ok(())
}

#[gtest]
fn an_unknown_type_is_written_and_reported() -> Result<()> {
    let outcome = run(
        graph(),
        json!([{"set": path("Purchases/Laptop"), "field": "type", "value": "nope"}]),
    )
    .or_fail()?;

    expect_eq!(find(&outcome, "Laptop").r#type.as_deref(), Some("nope"));
    let codes: Vec<&str> = outcome
        .applied
        .problems
        .iter()
        .map(|p| p.problem.code.as_str())
        .collect();
    expect_eq!(codes, vec!["unknown_type"]);
    Ok(())
}

#[gtest]
fn delete_needs_subtree_for_a_record_with_children() -> Result<()> {
    let refused = run(graph(), json!([{"delete": path("Purchases")}]));
    let outcome = run(graph(), json!([{"delete": path("Purchases"), "subtree": true}])).or_fail()?;

    expect_eq!(refusal_code(refused), Some("has_children"));
    expect_eq!(outcome.deleted, vec![1, 2]);
    expect_eq!(outcome.records.len(), 3);
    expect_eq!(outcome.records[1].name, "Locked");
    expect_eq!(outcome.records[1].home, Some(0));
    Ok(())
}

#[gtest]
fn links_to_deleted_records_are_kept_and_listed_as_broken() -> Result<()> {
    let mut records = graph();
    records[4].fields.insert("friend".into(), text("Purchases/Laptop"));

    let outcome = run(records, json!([{"delete": path("Purchases/Laptop")}])).or_fail()?;

    expect_eq!(outcome.applied.broken.len(), 1);
    expect_eq!(outcome.applied.broken[0].from.path, "Notes");
    expect_eq!(outcome.applied.broken[0].field, "friend");
    Ok(())
}

#[gtest]
fn deleting_the_root_is_refused() {
    expect_eq!(
        refusal_code(run(graph(), json!([{"delete": path(""), "subtree": true}]))),
        Some("invalid_value")
    );
}

#[gtest]
fn two_siblings_with_one_key_add_an_error() {
    let edits = json!([
        {"create": {"under": path("Purchases"), "name": "Phone"}},
        {"create": {"under": path("Purchases"), "name": "phone"}},
    ]);

    let refusal = run(graph(), edits).err();

    let refusal = refusal.expect("refused");
    expect_eq!(refusal.code, "adds_error");
    expect_eq!(refusal.edit, Some(0));
    expect_that!(problem_codes(&refusal), contains(eq(&"duplicate_key")));
}

#[gtest]
fn only_the_final_state_is_checked() -> Result<()> {
    let edits = json!([
        {"create": {"under": path("Purchases"), "name": "Phone"}},
        {"create": {"under": path("Purchases"), "name": "phone"}},
        {"delete": path("Purchases/phone")},
    ]);

    let outcome = run(graph(), edits).or_fail()?;

    expect_eq!(outcome.records.len(), 6);
    expect_eq!(outcome.changed.len(), 1);
    expect_eq!(outcome.applied.changed.len(), 1);
    Ok(())
}

#[gtest]
fn a_record_named_like_its_parent_adds_an_error() {
    let edits = json!([{"create": {"under": path("Purchases"), "name": "purchases"}}]);

    let refusal = run(graph(), edits).expect_err("refused");

    expect_eq!(refusal.code, "adds_error");
    expect_that!(problem_codes(&refusal), contains(eq(&"named_like_parent")));
}

#[gtest]
fn a_graph_that_already_has_errors_can_still_be_written() -> Result<()> {
    let mut records = graph();
    records.push(record(0, "notes"));

    let outcome = run(
        records,
        json!([{"set": path("Purchases/Laptop"), "field": "count", "value": 1}]),
    )
    .or_fail()?;

    expect_eq!(outcome.changed.len(), 1);
    Ok(())
}

#[gtest]
fn an_unchangeable_record_refuses_fields_and_delete_but_takes_an_alias() -> Result<()> {
    let locked = path("Locked");
    let field = run(graph(), json!([{"set": locked, "field": "count", "value": 1}]));
    let delete = run(graph(), json!([{"delete": locked}]));
    let content = run(
        graph(),
        json!([{"content": locked, "blob": {"mediaType": "text/plain", "bytes": ""}}]),
    );

    let alias = run(graph(), json!([{"add": locked, "field": "aliases", "value": "Safe"}])).or_fail()?;

    expect_eq!(refusal_code(field), Some("unchangeable"));
    expect_eq!(refusal_code(delete), Some("unchangeable"));
    expect_eq!(refusal_code(content), Some("unchangeable"));
    expect_eq!(find(&alias, "Locked").aliases.clone(), Some(vec!["Safe".to_owned()]));
    Ok(())
}

#[gtest]
fn identify_uses_the_generator_once_and_leaves_an_id_alone() -> Result<()> {
    let mut records = graph();
    records[2].id = Some("kept".into());

    let outcome = run(
        records,
        json!([{"identify": path("Purchases/Laptop")}, {"identify": path("Notes")}, {"identify": path("Notes")}]),
    )
    .or_fail()?;

    expect_eq!(find(&outcome, "Laptop").id.as_deref(), Some("kept"));
    expect_eq!(find(&outcome, "Notes").id.as_deref(), Some("id1"));
    expect_eq!(outcome.changed.len(), 1);
    Ok(())
}

#[gtest]
fn a_current_revision_passes_and_a_stale_one_conflicts() -> Result<()> {
    let graph_now = Graph::load(graph());
    let laptop = graph_now.resolve(&Ref::parse("Purchases/Laptop")).or_fail()?;
    let revision = graph_now.revision(laptop);
    let edits = json!([{"set": path("Purchases/Laptop"), "field": "count", "value": 1}]);
    let options = |revision: &str| ApplyOptions {
        revisions: IndexMap::from([("Purchases/Laptop".to_owned(), revision.to_owned())]),
        dry_run: false,
        ..Default::default()
    };

    let current = run_with(graph(), edits.clone(), &options(&revision));
    let stale = run_with(graph(), edits.clone(), &options("sha256:00"));
    let missing = run_with(
        graph(),
        edits,
        &ApplyOptions {
            revisions: IndexMap::from([("Nothing".to_owned(), "x".to_owned())]),
            dry_run: false,
            ..Default::default()
        },
    );

    expect_that!(current, ok(anything()));
    expect_eq!(refusal_code(stale), Some("conflict"));
    expect_eq!(refusal_code(missing), Some("not_found"));
    Ok(())
}

#[gtest]
fn a_revision_changes_with_its_own_record_only() {
    let before = Graph::load(graph());
    let mut changed = graph();
    changed[4].title = Some("Other".into());

    let after = Graph::load(changed);

    expect_eq!(before.revision(2), after.revision(2));
    expect_ne!(before.revision(4), after.revision(4));
    expect_that!(before.revision(2), starts_with("sha256:"));
}

#[gtest]
fn a_revision_ignores_the_order_of_fields_and_of_unordered_values() {
    let with = |fields: &[(&str, FieldValue)], aliases: &[&str]| {
        let mut records = graph();
        records[2].fields = fields
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.clone()))
            .collect();
        records[2].aliases = Some(aliases.iter().map(|alias| (*alias).to_owned()).collect());
        Graph::load(records).revision(2)
    };
    let tags = |items: &[&str]| FieldValue::Many(items.iter().map(|item| text(item)).collect());
    let count = FieldValue::Number(Number::Integer(1));

    let one = with(&[("tags", tags(&["a", "b"])), ("count", count.clone())], &["x", "y"]);
    let reordered = with(&[("count", count.clone()), ("tags", tags(&["b", "a"]))], &["y", "x"]);
    let other = with(&[("count", count), ("tags", tags(&["b", "c"]))], &["y", "x"]);

    expect_eq!(one, reordered);
    expect_ne!(one, other);
}

#[gtest]
fn a_reference_that_leads_nowhere_refuses_at_its_edit() {
    let edits = json!([{"identify": path("Notes")}, {"identify": path("Missing")}]);

    let refusal = run(graph(), edits).expect_err("refused");

    expect_eq!((refusal.code, refusal.edit), ("not_found", Some(1)));
}

#[gtest]
fn content_replaces_clears_and_refuses_a_file_without_children() -> Result<()> {
    let notes = path("Notes");
    let replaced = run(
        graph(),
        json!([{"content": notes, "blob": {"mediaType": "text/markdown", "extension": "txt", "bytes": "IyBJZGVhCg=="}}]),
    )
    .or_fail()?;
    let cleared = run(graph(), json!([{"content": notes, "blob": null}]));

    let blob = find(&replaced, "Notes").blob.clone().or_fail()?;
    expect_eq!(blob.extension, "txt");
    expect_eq!(find(&replaced, "Notes").text.as_deref(), Some("# Idea\n"));
    expect_eq!(refusal_code(cleared), Some("invalid_value"));
    Ok(())
}

#[gtest]
fn the_answer_lists_each_changed_record_once_in_edit_order() -> Result<()> {
    let edits = json!([
        {"set": path("Notes"), "field": "title", "value": "N"},
        {"set": path("Purchases/Laptop"), "field": "count", "value": 1},
        {"set": path("Notes"), "field": "count", "value": 2},
    ]);

    let outcome = run(graph(), edits).or_fail()?;

    let paths: Vec<&str> = outcome.applied.changed.iter().map(|view| view.path.as_str()).collect();
    expect_eq!(paths, vec!["Notes", "Purchases/Laptop"]);
    expect_eq!(outcome.applied.rewritten.len(), 0);
    let orders: HashMap<usize, Vec<String>> = outcome
        .field_orders
        .iter()
        .map(|(idx, order)| (*idx, order.declared.clone()))
        .collect();
    expect_eq!(orders.len(), 2);
    Ok(())
}

#[gtest]
fn markdown_content_that_starts_with_a_metadata_block_is_refused() {
    let block = "+++\nid = \"x\"\n+++\nhello";
    let encoded = base64_of(block.as_bytes());
    let content = json!([{"content": path("Notes"), "blob": {"mediaType": "text/markdown", "bytes": encoded}}]);
    let create = json!([{"create": {"under": path(""), "name": "N2",
        "content": {"mediaType": "text/markdown", "bytes": encoded}}}]);
    let fine = json!([{"content": path("Notes"), "blob": {"mediaType": "text/markdown", "bytes": base64_of(b"+++ not a block\n")}}]);

    expect_eq!(refusal_code(run(graph(), content)), Some("invalid_value"));
    expect_eq!(refusal_code(run(graph(), create)), Some("invalid_value"));
    expect_that!(run(graph(), fine), ok(anything()));
}

/// Standard base64, for the few bytes the tests send.
fn base64_of(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[gtest]
fn a_usual_extension_is_written_for_common_media_types() -> Result<()> {
    let blob = |media: &str| json!({"mediaType": media, "bytes": ""});
    let edits = json!([
        {"create": {"under": path(""), "name": "a", "content": blob("text/plain")}},
        {"create": {"under": path(""), "name": "b", "content": blob("image/jpeg")}},
        {"create": {"under": path(""), "name": "c", "content": blob("text/markdown")}},
        {"create": {"under": path(""), "name": "d", "content": blob("image/svg+xml")}},
    ]);

    let outcome = run(graph(), edits).or_fail()?;

    let extension = |name: &str| find(&outcome, name).blob.as_ref().map(|blob| blob.extension.clone());
    expect_eq!(extension("a"), Some("txt".to_owned()));
    expect_eq!(extension("b"), Some("jpg".to_owned()));
    expect_eq!(extension("c"), Some("md".to_owned()));
    expect_eq!(extension("d"), Some("svg".to_owned()));
    Ok(())
}

#[gtest]
fn content_without_an_extension_keeps_the_one_that_still_fits() -> Result<()> {
    let mut records = graph();
    records[2].blob = Some(BlobInfo {
        media_type: "image/jpeg".into(),
        extension: "jpeg".into(),
        size: 0,
        hash: String::new(),
    });
    let jpeg = json!({"mediaType": "image/jpeg", "bytes": "AAEC"});
    let png = json!({"mediaType": "image/png", "bytes": "AAEC"});

    let same = run(
        records.clone(),
        json!([{"content": path("Purchases/Laptop"), "blob": jpeg}]),
    )
    .or_fail()?;
    let other = run(records, json!([{"content": path("Purchases/Laptop"), "blob": png}])).or_fail()?;

    expect_eq!(
        find(&same, "Laptop").blob.as_ref().map(|blob| blob.extension.as_str()),
        Some("jpeg")
    );
    expect_eq!(
        find(&other, "Laptop").blob.as_ref().map(|blob| blob.extension.as_str()),
        Some("png")
    );
    Ok(())
}

#[gtest]
fn deleting_a_record_removes_it_from_secondary_parents() -> Result<()> {
    let mut records = graph();
    records[2].id = Some("lp".into());
    records[4].parent = Some(vec![text("Purchases/Laptop"), text("Purchases")]);
    records[3].parent = Some(vec![text("id:lp")]);

    let outcome = run(records, json!([{"delete": path("Purchases/Laptop")}])).or_fail()?;

    expect_eq!(find(&outcome, "Notes").parent.clone(), Some(vec![text("Purchases")]));
    expect_eq!(find(&outcome, "Locked").parent.clone(), None);
    let changed: Vec<&str> = outcome.applied.changed.iter().map(|view| view.path.as_str()).collect();
    expect_eq!(changed.len(), 2);
    expect_that!(changed.contains(&"Notes"), eq(true));
    expect_that!(changed.contains(&"Locked"), eq(true));
    Ok(())
}

#[gtest]
fn many_field_edits_do_not_load_the_graph_again_each_time() -> Result<()> {
    let mut records = graph();
    records.extend((0..3000).map(|n| note(0, &format!("n{n:04}"))));
    let edits: Vec<Value> = (0..200)
        .map(|n| json!({"set": path(&format!("n{n:04}")), "field": "title", "value": "T"}))
        .collect();
    let started = std::time::Instant::now();

    let outcome = run(records, Value::Array(edits)).or_fail()?;

    expect_eq!(outcome.changed.len(), 200);
    expect_that!(started.elapsed().as_secs_f64(), lt(4.0));
    Ok(())
}

#[gtest]
fn a_move_gives_the_record_its_new_place_and_leaves_its_old_path_as_an_alias() -> Result<()> {
    let edits = json!([
        {"move": path("Purchases/Laptop"), "to": path(""), "name": "Phone"},
        {"set": path("Phone"), "field": "count", "value": 3},
        {"set": path("Purchases/Laptop"), "field": "title", "value": "Via the alias"},
    ]);

    let outcome = run(graph(), edits).or_fail()?;

    let moved = find(&outcome, "Phone");
    expect_eq!(moved.home, Some(0));
    expect_eq!(moved.aliases.clone(), Some(vec!["Purchases/Laptop".to_owned()]));
    expect_eq!(moved.title.as_deref(), Some("Via the alias"));
    expect_eq!(outcome.applied.changed.len(), 1);
    expect_eq!(outcome.applied.changed[0].path, "Phone");
    Ok(())
}

#[gtest]
fn moving_back_to_where_it_was_adds_no_alias_twice_and_is_still_a_change() -> Result<()> {
    let edits = json!([
        {"move": path("Purchases/Laptop"), "to": path("")},
        {"move": path("Laptop"), "to": path("Purchases")},
    ]);

    let outcome = run(graph(), edits).or_fail()?;

    expect_eq!(
        find(&outcome, "Laptop").aliases.clone(),
        Some(vec!["Purchases/Laptop".to_owned(), "Laptop".to_owned()])
    );
    expect_eq!(outcome.applied.changed.len(), 1);
    Ok(())
}

#[gtest]
fn moving_to_the_same_home_under_the_same_name_changes_nothing() -> Result<()> {
    let outcome = run(
        graph(),
        json!([{"move": path("Purchases/Laptop"), "to": path("Purchases")}]),
    )
    .or_fail()?;

    expect_eq!(outcome.changed.len(), 0);
    expect_eq!(find(&outcome, "Laptop").aliases.clone(), None);
    Ok(())
}

#[gtest]
fn the_records_below_a_moved_one_come_along_and_are_not_listed_as_changed() -> Result<()> {
    let outcome = run(graph(), json!([{"move": path("Purchases"), "to": path("Locked")}])).or_fail()?;

    expect_eq!(outcome.applied.changed.len(), 1);
    expect_eq!(outcome.applied.changed[0].path, "Locked/Purchases");
    let laptop = outcome.records.iter().position(|r| r.name == "Laptop").or_fail()?;
    let home = outcome.records[laptop].home.or_fail()?;
    expect_eq!(outcome.records[home].name, "Purchases");
    // A home comes before its children.
    expect_that!(home, lt(laptop));
    Ok(())
}

#[gtest]
fn a_move_into_itself_or_below_and_of_the_root_is_refused() {
    let into_itself = run(graph(), json!([{"move": path("Purchases"), "to": path("Purchases")}]));
    let below = run(
        graph(),
        json!([{"move": path("Purchases"), "to": path("Purchases/Laptop")}]),
    );
    let root = run(graph(), json!([{"move": path(""), "to": path("Purchases")}]));

    expect_eq!(refusal_code(into_itself), Some("adds_error"));
    expect_eq!(refusal_code(below), Some("adds_error"));
    expect_eq!(refusal_code(root), Some("invalid_value"));
}

#[gtest]
fn a_move_that_makes_a_clash_is_refused_by_the_final_check() {
    let result = run(
        graph(),
        json!([{"move": path("Purchases/Laptop"), "to": path(""), "name": "notes"}]),
    );

    let refusal = result.expect_err("refused");
    expect_eq!(refusal.code, "adds_error");
    expect_that!(problem_codes(&refusal), contains(eq(&"duplicate_key")));
}

#[gtest]
fn an_error_a_moved_record_already_had_is_not_new() -> Result<()> {
    let mut records = graph();
    records.push(record(1, ".bad"));

    let outcome = run(records, json!([{"move": path("Purchases/.bad"), "to": path("")}])).or_fail()?;

    expect_eq!(find(&outcome, ".bad").home, Some(0));
    Ok(())
}

#[gtest]
fn a_copy_gets_no_id_alias_or_secondary_parent_and_keeps_the_rest() -> Result<()> {
    let mut records = graph();
    records[2].id = Some("laptop-id".into());
    records[2].aliases = Some(vec!["Old".into()]);
    records[2].parent = Some(vec![text("Notes")]);
    records[2].title = Some("Kept".into());
    records[2]
        .fields
        .insert("price".into(), FieldValue::Number(Number::Integer(5)));
    records[1].declares = Some(Declarations::default());

    let outcome = run(
        records,
        json!([{"copy": path("Purchases"), "to": path(""), "name": "Copy"}]),
    )
    .or_fail()?;

    let copy = find(&outcome, "Copy");
    expect_eq!(copy.declares.is_some(), true);
    expect_eq!(copy.r#type.as_deref(), Some("shelf"));
    let laptop = outcome.records.iter().rposition(|r| r.name == "Laptop").or_fail()?;
    let laptop = &outcome.records[laptop];
    expect_eq!(laptop.id, None);
    expect_eq!(laptop.aliases.clone(), None);
    expect_eq!(laptop.parent.clone(), None);
    expect_eq!(laptop.title.as_deref(), Some("Kept"));
    expect_eq!(laptop.fields["price"], FieldValue::Number(Number::Integer(5)));
    expect_eq!(outcome.applied.changed.len(), 2);
    expect_eq!(outcome.origins[outcome.records.len() - 1], None);
    // The record that was copied keeps its own.
    expect_eq!(outcome.records[2].id.as_deref(), Some("laptop-id"));
    Ok(())
}

#[gtest]
fn a_record_can_be_copied_under_itself_and_the_root_cannot_be_copied() -> Result<()> {
    let outcome = run(
        graph(),
        json!([{"copy": path("Purchases"), "to": path("Purchases"), "name": "Again"}]),
    )
    .or_fail()?;
    let refused = run(graph(), json!([{"copy": path(""), "to": path("Purchases")}]));

    expect_eq!(outcome.records.len(), graph().len() + 2);
    let again = outcome.records.iter().position(|r| r.name == "Again").or_fail()?;
    expect_eq!(outcome.records[again].home, Some(1));
    expect_eq!(outcome.records[again + 1].name, "Laptop");
    expect_eq!(outcome.records[again + 1].home, Some(again));
    expect_eq!(refusal_code(refused), Some("invalid_value"));
    Ok(())
}

#[gtest]
fn an_unchangeable_record_may_be_moved() -> Result<()> {
    let outcome = run(graph(), json!([{"move": path("Locked"), "to": path("Purchases")}])).or_fail()?;

    expect_eq!(find(&outcome, "Locked").home, Some(1));
    expect_eq!(
        find(&outcome, "Locked").aliases.clone(),
        Some(vec!["Locked".to_owned()])
    );
    Ok(())
}
