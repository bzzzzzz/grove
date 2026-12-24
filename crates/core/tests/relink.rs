//! Links after a move, a copy, a first child and a last child, through `apply`.

use googletest::prelude::*;
use indexmap::IndexMap;
use serde_json::{Value, json};
use typed_graph_core::{
    ApplyOptions, ApplyRefusal, BlobInfo, Declarations, Edit, FieldDecl, FieldKind, FieldValue, Outcome, RecordInput,
    TypeDecl, apply,
};

fn record(home: usize, name: &str) -> RecordInput {
    RecordInput {
        home: Some(home),
        name: name.to_owned(),
        ..Default::default()
    }
}

fn blob(media_type: &str, extension: &str, text: Option<&str>, home: usize, name: &str) -> RecordInput {
    let info = BlobInfo {
        media_type: media_type.into(),
        extension: extension.into(),
        size: 0,
        hash: String::new(),
    };
    RecordInput {
        blob: Some(info),
        text: text.map(str::to_owned),
        ..record(home, name)
    }
}

fn note(home: usize, name: &str, text: &str) -> RecordInput {
    blob("text/markdown", "md", Some(text), home, name)
}

fn text(value: &str) -> FieldValue {
    FieldValue::Text(value.into())
}

fn link_decl(many: bool) -> FieldDecl {
    FieldDecl {
        many,
        ..FieldDecl::of_kind(FieldKind::Link)
    }
}

/// The root declares the link fields `friend`, `friends` and the group `ties` with a link `to` in it.
fn root() -> RecordInput {
    let ties = FieldDecl {
        many: true,
        fields: [("who".to_owned(), link_decl(false))].into_iter().collect(),
        ..FieldDecl::of_kind(FieldKind::Group)
    };
    let fields: IndexMap<String, FieldDecl> = [
        ("friend".to_owned(), link_decl(false)),
        ("friends".to_owned(), link_decl(true)),
        ("ties".to_owned(), ties),
    ]
    .into_iter()
    .collect();
    let locked = TypeDecl {
        unchangeable: Some(true),
        ..Default::default()
    };
    RecordInput {
        name: "root".into(),
        declares: Some(Declarations {
            fields,
            types: [("locked".to_owned(), locked)].into_iter().collect(),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn run(records: Vec<RecordInput>, edits: Value) -> std::result::Result<Outcome, ApplyRefusal> {
    let edits: Vec<Edit> = serde_json::from_value(edits).expect("valid edits");
    let mut new_id = || "id".to_owned();
    apply(records, &edits, &ApplyOptions::default(), &mut new_id)
}

fn path(p: &str) -> Value {
    json!({"path": p})
}

fn find<'a>(outcome: &'a Outcome, name: &str) -> &'a RecordInput {
    outcome
        .records
        .iter()
        .find(|record| record.name == name)
        .expect("a record with the name")
}

/// `Docs/Doc.md` with the text, next to `Docs/Sub` that holds `My Target.md`, `Café.md`, `Pic.jpg` and the note
/// `Task` with a child `Part`; and the empty folder `Archive`. `Sub` is moved into `Archive`, and the text of `Doc`
/// answered.
fn after_moving_sub(doc: &str) -> String {
    let records = vec![
        root(),
        record(0, "Docs"),
        note(1, "Doc", doc),
        record(1, "Sub"),
        note(3, "My Target", ""),
        note(3, "Café", ""),
        blob("image/jpeg", "jpg", None, 3, "Pic"),
        note(3, "Task", ""),
        note(7, "Part", ""),
        record(0, "Archive"),
    ];
    let outcome = run(records, json!([{"move": path("Docs/Sub"), "to": path("Archive")}])).expect("moved");
    find(&outcome, "Doc").text.clone().expect("a text")
}

#[gtest]
fn each_form_of_a_link_is_written_in_the_form_it_had() {
    let cases = [
        ("[a](Sub/My%20Target.md)", "[a](../Archive/Sub/My%20Target.md)"),
        ("[a](Sub/My%20Target)", "[a](../Archive/Sub/My%20Target)"),
        ("[a](sub/my-target)", "[a](../Archive/Sub/My%20Target)"),
        ("[a](/Docs/Sub/My%20Target.md)", "[a](/Archive/Sub/My%20Target.md)"),
        ("[a](Docs/Sub/My%20Target.md)", "[a](Archive/Sub/My%20Target.md)"),
        (
            "[a](Sub/My%20Target.md#part \"a title\")",
            "[a](../Archive/Sub/My%20Target.md#part \"a title\")",
        ),
        ("[a](<Sub/My Target.md>)", "[a](<../Archive/Sub/My%20Target.md>)"),
        ("[a](Sub/Task/Task.md)", "[a](../Archive/Sub/Task/Task.md)"),
        ("[a](Sub/Task/Part.md)", "[a](../Archive/Sub/Task/Part.md)"),
        ("[a](Sub/Caf%C3%A9.md)", "[a](../Archive/Sub/Caf%C3%A9.md)"),
        ("[a](Sub/Café.md)", "[a](../Archive/Sub/Café.md)"),
        ("[a](Sub)", "[a](../Archive/Sub)"),
        ("![a](Sub/Pic.jpg)", "![a](../Archive/Sub/Pic.jpg)"),
        (
            "[a][r]\n\n[r]: Sub/My%20Target.md \"t\"\n",
            "[a][r]\n\n[r]: ../Archive/Sub/My%20Target.md \"t\"\n",
        ),
        ("[r]\n\n[r]: <Sub/Pic.jpg>\n", "[r]\n\n[r]: <../Archive/Sub/Pic.jpg>\n"),
        ("[a](Sub/Gone.md)", "[a](Sub/Gone.md)"),
        (
            "[a](https://example.org/Sub) [b](#top) [c](Other.md)",
            "[a](https://example.org/Sub) [b](#top) [c](Other.md)",
        ),
    ];

    for (before, expected) in cases {
        expect_eq!(after_moving_sub(before), expected, "for {before:?}");
    }
}

#[gtest]
fn a_wikilink_by_path_is_rewritten_and_one_by_name_stays_when_the_name_does() -> Result<()> {
    let records = vec![
        root(),
        record(0, "Docs"),
        note(1, "Doc", "[[Docs/Sub/Target#h|words]] [[Target]]"),
        record(1, "Sub"),
        note(3, "Target", ""),
        record(0, "Archive"),
        record(0, ".service"),
        RecordInput {
            fields: [(
                "links".to_owned(),
                FieldValue::Many(vec![text("markdown"), text("wikilink")]),
            )]
            .into_iter()
            .collect(),
            ..record(6, "settings")
        },
    ];

    let outcome = run(records, json!([{"move": path("Docs/Sub"), "to": path("Archive")}])).or_fail()?;

    expect_eq!(
        find(&outcome, "Doc").text.as_deref(),
        Some("[[Archive/Sub/Target#h|words]] [[Target]]")
    );
    Ok(())
}

/// `Doc` with a stored link and the text, `Parts/clip.3mf`, `Parts/other.stl`, and the settings with wikilinks on.
fn parts(text_of_doc: &str) -> Vec<RecordInput> {
    let mut doc = note(0, "Doc", text_of_doc);
    doc.fields.insert("friend".into(), text("Parts/clip"));
    vec![
        root(),
        doc,
        record(0, "Parts"),
        blob("model/3mf", "3mf", None, 2, "clip"),
        blob("model/stl", "stl", None, 2, "other"),
        record(0, ".service"),
        RecordInput {
            fields: [(
                "links".to_owned(),
                FieldValue::Many(vec![text("markdown"), text("wikilink")]),
            )]
            .into_iter()
            .collect(),
            ..record(5, "settings")
        },
    ]
}

#[gtest]
fn a_second_file_of_the_name_puts_the_extension_in_the_links_to_the_first() -> Result<()> {
    let content = json!({"mediaType": "model/stl", "extension": "stl", "bytes": ""});

    let outcome = run(
        parts("[a](Parts/clip) [b](Parts/clip.3mf) [[Parts/clip]] [[clip]]"),
        json!([{"create": {"under": path("Parts"), "name": "clip", "content": content}}]),
    )
    .or_fail()?;

    expect_eq!(
        find(&outcome, "Doc").text.as_deref(),
        Some("[a](Parts/clip.3mf) [b](Parts/clip.3mf) [[Parts/clip.3mf]] [[clip.3mf]]")
    );
    expect_eq!(find(&outcome, "Doc").fields["friend"], text("Parts/clip.3mf"));
    let created = outcome.applied.changed.iter().find(|view| view.name == "clip");
    expect_eq!(created.map(|view| view.path.as_str()), Some("Parts/clip.stl"));
    Ok(())
}

#[gtest]
fn a_new_file_takes_over_no_link_to_the_one_named_like_it() -> Result<()> {
    let mut records = parts("[a](Parts/IMG.CR2)");
    records[1].fields["friend"] = text("Parts/IMG.CR2");
    records.push(blob("application/xml", "xmp", None, 2, "IMG.CR2"));
    let content = json!({"mediaType": "image/x-canon-cr2", "extension": "CR2", "bytes": ""});

    let outcome = run(
        records,
        json!([{"create": {"under": path("Parts"), "name": "IMG", "content": content}}]),
    )
    .or_fail()?;

    expect_eq!(find(&outcome, "Doc").text.as_deref(), Some("[a](Parts/IMG.CR2.xmp)"));
    expect_eq!(find(&outcome, "Doc").fields["friend"], text("Parts/IMG.CR2.xmp"));
    Ok(())
}

#[gtest]
fn a_new_record_named_like_the_file_of_a_folder_takes_over_no_link_to_it() -> Result<()> {
    // The photo has a record below it, so its path is `Parts/IMG`.
    let mut records = parts("[a](Parts/IMG.CR2)");
    records[1].fields["friend"] = text("Parts/IMG.CR2");
    records.push(blob("image/x-canon-cr2", "CR2", None, 2, "IMG"));
    records.push(record(7, "kid"));
    let content = json!({"mediaType": "application/xml", "extension": "xmp", "bytes": ""});

    let outcome = run(
        records,
        json!([{"create": {"under": path("Parts"), "name": "IMG.CR2", "content": content}}]),
    )
    .or_fail()?;

    expect_eq!(find(&outcome, "Doc").text.as_deref(), Some("[a](Parts/IMG)"));
    expect_eq!(find(&outcome, "Doc").fields["friend"], text("Parts/IMG"));
    Ok(())
}

#[gtest]
fn a_link_with_the_extension_drops_it_when_it_would_lead_to_a_sibling() -> Result<()> {
    let mut records = parts("[a](Parts/clip.3mf) [[Parts/clip.3mf]]");
    records[1].fields["friend"] = text("Parts/clip.3mf");
    records.push(blob("application/xml", "xmp", None, 2, "clip.3mf"));

    // With a record below it, the file is a folder at the path `Parts/clip`.
    let outcome = run(
        records,
        json!([{"create": {"under": path("Parts/clip.3mf"), "name": "kid"}}]),
    )
    .or_fail()?;

    expect_eq!(
        find(&outcome, "Doc").text.as_deref(),
        Some("[a](Parts/clip) [[Parts/clip]]")
    );
    expect_eq!(find(&outcome, "Doc").fields["friend"], text("Parts/clip"));
    Ok(())
}

#[gtest]
fn a_new_format_puts_the_new_extension_in_the_links() -> Result<()> {
    let mut records = parts("[a](Parts/clip.stl) [b](Parts/clip.3mf) [[clip.stl]]");
    records[1].fields["friend"] = text("Parts/clip.stl");
    records.push(blob("model/stl", "stl", None, 2, "clip"));
    let blob = json!({"mediaType": "model/step", "extension": "step", "bytes": ""});

    let outcome = run(records, json!([{"content": path("Parts/clip.stl"), "blob": blob}])).or_fail()?;

    expect_eq!(
        find(&outcome, "Doc").text.as_deref(),
        Some("[a](Parts/clip.step) [b](Parts/clip.3mf) [[clip.step]]")
    );
    expect_eq!(find(&outcome, "Doc").fields["friend"], text("Parts/clip.step"));
    Ok(())
}

#[gtest]
fn a_new_format_of_a_file_on_its_own_is_followed_by_links_with_the_extension() -> Result<()> {
    let blob = json!({"mediaType": "model/step", "extension": "step", "bytes": ""});

    let outcome = run(
        parts("[a](Parts/other.stl) [[other.stl]] [[other]]"),
        json!([{"content": path("Parts/other"), "blob": blob}]),
    )
    .or_fail()?;

    expect_eq!(
        find(&outcome, "Doc").text.as_deref(),
        Some("[a](Parts/other.step) [[other.step]] [[other]]")
    );
    Ok(())
}

#[gtest]
fn a_file_renamed_to_the_name_of_another_has_its_links_by_name_hold_the_extension() -> Result<()> {
    let mut records = parts("[[other]] [[other.stl]]");
    let by_name = |name: &str| FieldValue::Group([("name".to_owned(), text(name))].into_iter().collect());
    records[1].fields["friend"] = by_name("other");

    let outcome = run(
        records,
        json!([{"move": path("Parts/other"), "to": path("Parts"), "name": "clip"}]),
    )
    .or_fail()?;

    expect_eq!(find(&outcome, "Doc").text.as_deref(), Some("[[clip.stl]] [[clip.stl]]"));
    expect_eq!(find(&outcome, "Doc").fields["friend"], by_name("clip.stl"));
    Ok(())
}

#[gtest]
fn a_link_by_name_is_rewritten_when_its_record_is_renamed() -> Result<()> {
    let records = vec![
        root(),
        note(0, "Doc", "[[Old Name]] [[Old Name.md]] [[Other]]"),
        note(0, "Old Name", ""),
        note(0, "Other", ""),
        record(0, ".service"),
        RecordInput {
            fields: [("links".to_owned(), FieldValue::Many(vec![text("wikilink")]))]
                .into_iter()
                .collect(),
            ..record(4, "settings")
        },
    ];
    let mut with_name = records;
    with_name[1].fields.insert(
        "friend".into(),
        FieldValue::Group(
            [("name".to_owned(), text("Old Name")), ("note".to_owned(), text("why"))]
                .into_iter()
                .collect(),
        ),
    );

    let outcome = run(
        with_name,
        json!([{"move": path("Old Name"), "to": path(""), "name": "New Name"}]),
    )
    .or_fail()?;

    expect_eq!(
        find(&outcome, "Doc").text.as_deref(),
        Some("[[New Name]] [[New Name.md]] [[Other]]")
    );
    expect_eq!(
        find(&outcome, "Doc").fields["friend"],
        FieldValue::Group(
            [("name".to_owned(), text("New Name")), ("note".to_owned(), text("why"))]
                .into_iter()
                .collect()
        )
    );
    let rewritten: Vec<(&str, &str, Option<&str>)> = outcome
        .applied
        .rewritten
        .iter()
        .map(|link| (link.from.path.as_str(), link.field.as_str(), link.note.as_deref()))
        .collect();
    expect_eq!(
        rewritten,
        vec![
            ("Doc", "friend", Some("why")),
            ("Doc", "content", None),
            ("Doc", "content", None)
        ]
    );
    Ok(())
}

#[gtest]
fn stored_links_in_every_place_are_rewritten_with_their_notes() -> Result<()> {
    let mut holder = record(0, "Holder");
    let with_note = |to: &str, note: &str| {
        FieldValue::Group(
            [("to".to_owned(), text(to)), ("note".to_owned(), text(note))]
                .into_iter()
                .collect(),
        )
    };
    holder.fields.insert("friend".into(), text("/A/Thing.pdf"));
    holder.fields.insert(
        "friends".into(),
        FieldValue::Many(vec![text("A/Thing"), text("id:x"), text("Gone")]),
    );
    holder.fields.insert(
        "ties".into(),
        FieldValue::Many(vec![FieldValue::Group(
            [("who".to_owned(), with_note("A/Thing", "friend of a friend"))]
                .into_iter()
                .collect(),
        )]),
    );
    holder.related = Some(vec![with_note("A/Thing", "see")]);
    holder.parent = Some(vec![text("A")]);
    let records = vec![
        root(),
        record(0, "A"),
        blob("application/pdf", "pdf", None, 1, "Thing"),
        record(0, "B"),
        holder,
    ];

    let outcome = run(records, json!([{"move": path("A"), "to": path("B"), "name": "C"}])).or_fail()?;

    let holder = find(&outcome, "Holder");
    expect_eq!(holder.fields["friend"], text("/B/C/Thing.pdf"));
    expect_eq!(
        holder.fields["friends"],
        FieldValue::Many(vec![text("B/C/Thing"), text("id:x"), text("Gone")])
    );
    expect_eq!(
        holder.fields["ties"],
        FieldValue::Many(vec![FieldValue::Group(
            [("who".to_owned(), with_note("B/C/Thing", "friend of a friend"))]
                .into_iter()
                .collect()
        )])
    );
    expect_eq!(holder.related, Some(vec![with_note("B/C/Thing", "see")]));
    expect_eq!(holder.parent, Some(vec![text("B/C")]));
    let fields: Vec<&str> = outcome
        .applied
        .rewritten
        .iter()
        .map(|link| link.field.as_str())
        .collect();
    expect_eq!(fields, vec!["friend", "friends", "ties.who", "related", "parent"]);
    Ok(())
}

/// `Docs/Doc.md` and `Docs/Other.md`, with `Docs/Sub/Target.md`, and `Archive`.
fn docs(doc: &str) -> Vec<RecordInput> {
    vec![
        root(),
        record(0, "Docs"),
        note(1, "Doc", doc),
        note(1, "Other", ""),
        record(1, "Sub"),
        note(4, "Target", ""),
        record(0, "Archive"),
    ]
}

#[gtest]
fn the_moved_text_keeps_its_own_relative_links_leading_where_they_did() -> Result<()> {
    let records = docs("[a](Other.md) [b](Sub/Target.md) [c](/Docs/Other.md)");

    let outcome = run(records, json!([{"move": path("Docs/Doc"), "to": path("Archive")}])).or_fail()?;

    expect_eq!(
        find(&outcome, "Doc").text.as_deref(),
        Some("[a](../Docs/Other.md) [b](../Docs/Sub/Target.md) [c](/Docs/Other.md)")
    );
    expect_eq!(find(&outcome, "Doc").aliases, Some(vec!["Docs/Doc".to_owned()]));
    expect_eq!(outcome.applied.rewritten.len(), 2);
    expect_eq!(outcome.applied.rewritten[0].from.path, "Archive/Doc");
    Ok(())
}

#[gtest]
fn text_around_the_links_is_not_changed_by_a_byte() -> Result<()> {
    let doc = "# T\r\n\r\n*a* [one](Sub/Target.md)\r\n\tcode `[x](Sub/Target.md)`\r\n\r\n    [y](Sub/Target.md)\r\n";
    let records = docs(doc);

    let outcome = run(records, json!([{"move": path("Docs/Sub"), "to": path("Archive")}])).or_fail()?;

    expect_eq!(
        find(&outcome, "Doc").text.as_deref(),
        Some(
            "# T\r\n\r\n*a* [one](../Archive/Sub/Target.md)\r\n\tcode `[x](Sub/Target.md)`\r\n\r\n    [y](Sub/Target.md)\r\n"
        )
    );
    Ok(())
}

#[gtest]
fn an_unchangeable_record_keeps_its_links_and_still_finds_them_by_the_alias() -> Result<()> {
    let mut records = docs("");
    let mut locked = note(1, "Locked", "[a](Sub/Target.md)");
    locked.r#type = Some("locked".into());
    locked.fields.clear();
    records.push(locked);

    let outcome = run(records, json!([{"move": path("Docs/Sub"), "to": path("Archive")}])).or_fail()?;

    expect_eq!(find(&outcome, "Locked").text.as_deref(), Some("[a](Sub/Target.md)"));
    expect_eq!(outcome.applied.rewritten.len(), 0);
    expect_eq!(outcome.applied.broken.len(), 0);
    let graph = typed_graph_core::Graph::load(outcome.records);
    let locked = graph.resolve(&typed_graph_core::Ref::parse("Docs/Locked")).or_fail()?;
    expect_eq!(graph.view(locked, true).problems.len(), 0);
    Ok(())
}

#[gtest]
fn a_record_that_gains_its_first_child_reads_its_links_from_itself_and_back() -> Result<()> {
    let records = docs("[a](Other.md) [b](/Docs/Other.md)");

    let gained = run(
        records,
        json!([{"create": {"under": path("Docs/Doc"), "name": "Child", "content": {"mediaType": "text/plain", "bytes": ""}}}]),
    )
    .or_fail()?;
    let lost = run(gained.records, json!([{"delete": path("Docs/Doc/Child")}])).or_fail()?;

    expect_eq!(
        find(&lost, "Doc").text.as_deref(),
        Some("[a](Other.md) [b](/Docs/Other.md)")
    );
    Ok(())
}

#[gtest]
fn a_first_child_rebases_the_relative_links_of_its_home() -> Result<()> {
    let records = docs("[a](Other.md) [b](/Docs/Other.md)");
    let edits = json!([{"create": {"under": path("Docs/Doc"), "name": "Child"}}]);

    let gained = run(records, edits).or_fail()?;

    expect_eq!(
        find(&gained, "Doc").text.as_deref(),
        Some("[a](../Other.md) [b](/Docs/Other.md)")
    );
    expect_eq!(gained.applied.rewritten.len(), 1);
    Ok(())
}

#[gtest]
fn a_copy_rewrites_the_links_between_copied_records_and_leaves_the_others() -> Result<()> {
    let mut records = docs("");
    records.push(note(
        4,
        "Task",
        "[in](/Docs/Sub/Target.md) [out](/Docs/Other.md) [rel](Target.md) [gone](Nowhere.md)",
    ));
    records[5].fields.insert("friend".into(), text("Docs/Sub/Task"));
    records[5]
        .fields
        .insert("friends".into(), FieldValue::Many(vec![text("Docs/Other")]));
    let edits = json!([{"copy": path("Docs/Sub"), "to": path("Archive")}]);

    let outcome = run(records, edits).or_fail()?;

    let copies: Vec<&RecordInput> = outcome.records.iter().filter(|r| r.home == Some(8)).collect();
    expect_eq!(copies.len(), 2);
    let task = copies
        .iter()
        .find(|record| record.name == "Task")
        .expect("a copied Task");
    expect_eq!(
        task.text.as_deref(),
        Some("[in](/Archive/Sub/Target.md) [out](/Docs/Other.md) [rel](Target.md) [gone](Nowhere.md)")
    );
    let target = copies
        .iter()
        .find(|record| record.name == "Target")
        .expect("a copied Target");
    expect_eq!(target.fields["friend"], text("Archive/Sub/Task"));
    expect_eq!(target.fields["friends"], FieldValue::Many(vec![text("Docs/Other")]));
    // The originals are as they were.
    expect_eq!(
        find(&outcome, "Task")
            .text
            .as_deref()
            .map(|text| text.starts_with("[in](/Docs/Sub")),
        Some(true)
    );
    Ok(())
}

#[gtest]
fn a_link_to_the_record_itself_survives_its_first_child() -> Result<()> {
    let edits = json!([{"create": {"under": path("Docs/Doc"), "name": "Child"}}]);

    let gained = run(docs("[me](Doc) [file](../Docs/Doc.md#top)"), edits).or_fail()?;

    expect_eq!(
        find(&gained, "Doc").text.as_deref(),
        Some("[me](../Doc) [file](../Doc.md#top)")
    );
    Ok(())
}

#[gtest]
fn a_link_from_the_root_gets_a_slash_when_a_nearer_record_takes_its_path() -> Result<()> {
    let records = vec![
        root(),
        record(0, "Plan"),
        record(0, "Docs"),
        note(2, "Doc", "[plan](Plan)"),
        record(0, "Other"),
        record(4, "Plan"),
    ];

    let moved = run(records, json!([{"move": path("Other/Plan"), "to": path("Docs")}])).or_fail()?;

    expect_eq!(find(&moved, "Doc").text.as_deref(), Some("[plan](/Plan)"));
    Ok(())
}

#[gtest]
fn links_keep_their_records_when_two_share_a_path_for_a_while() -> Result<()> {
    let mut records = vec![
        root(),
        record(0, "Plan"),
        record(0, "Draft"),
        note(0, "Doc", "[plan](Plan) [draft](Draft)"),
    ];
    records[1].id = Some("plan".into());
    let edits = json!([
        {"move": path("Draft"), "to": path(""), "name": "Plan"},
        {"move": {"id": "plan"}, "to": path(""), "name": "Old"},
    ]);

    let outcome = run(records, edits).or_fail()?;

    expect_eq!(find(&outcome, "Doc").text.as_deref(), Some("[plan](Old) [draft](Plan)"));
    Ok(())
}

#[gtest]
fn a_record_written_between_two_moves_keeps_its_old_and_its_new_links() -> Result<()> {
    let mut doc = note(0, "Doc", "");
    doc.related = Some(vec![text("A")]);
    let records = vec![root(), record(0, "A"), record(0, "B"), doc];
    let edits = json!([
        {"move": path("A"), "to": path(""), "name": "A2"},
        {"add": path("Doc"), "field": "related", "value": {"to": path("B")}},
        {"move": path("B"), "to": path("A2")},
    ]);

    let outcome = run(records, edits).or_fail()?;

    expect_eq!(find(&outcome, "Doc").related, Some(vec![text("A2"), text("A2/B")]));
    Ok(())
}

#[gtest]
fn a_copy_takes_its_declarations_from_the_original_even_when_the_text_changed_in_the_same_apply() -> Result<()> {
    let records = vec![
        root(),
        record(0, "T"),
        note(1, "a", ""),
        note(1, "Tpl", "[a](a.md)"),
        note(1, "P", "old"),
        record(0, "Out"),
    ];
    let linked = json!([{"move": path("T/a"), "to": path("Out")}, {"copy": path("T/Tpl"), "to": path("Out")}]);
    let edited = json!([
        {"content": path("T/P"), "blob": {"mediaType": "text/markdown", "bytes": "bmV3"}},
        {"copy": path("T/P"), "to": path("Out")},
        {"delete": path("T/P")},
    ]);

    for (edits, original) in [(linked, 3), (edited, 4)] {
        let outcome = run(records.clone(), edits).or_fail()?;

        let copies: Vec<_> = outcome.copied.iter().collect();
        expect_eq!(copies.len(), 1);
        expect_eq!(*copies[0].1, original);
        expect_that!(outcome.content.contains_key(copies[0].0), eq(true));
    }
    Ok(())
}

#[gtest]
fn a_path_in_a_moved_note_and_below_the_root_is_read_the_way_it_was_and_stays_relative() -> Result<()> {
    let records = vec![
        root(),
        note(0, "Doc", "[o](Other.md) ![p](Pic.jpg)"),
        note(0, "Other", ""),
        blob("image/jpeg", "jpg", None, 0, "Pic"),
        record(0, "Archive"),
    ];

    let moved = run(records.clone(), json!([{"move": path("Doc"), "to": path("Archive")}])).or_fail()?;
    let gained = run(records, json!([{"create": {"under": path("Doc"), "name": "Child"}}])).or_fail()?;

    expect_eq!(
        find(&moved, "Doc").text.as_deref(),
        Some("[o](../Other.md) ![p](../Pic.jpg)")
    );
    expect_eq!(
        find(&gained, "Doc").text.as_deref(),
        Some("[o](../Other.md) ![p](../Pic.jpg)")
    );
    Ok(())
}

#[gtest]
fn the_copy_of_an_unchangeable_record_has_its_links_to_the_copies() -> Result<()> {
    let mut records = docs("");
    let mut locked = note(1, "Locked", "[a](/Docs/Sub/Target.md)");
    locked.r#type = Some("locked".into());
    records.push(locked);

    let outcome = run(records, json!([{"copy": path("Docs"), "to": path("Archive")}])).or_fail()?;

    let texts: Vec<_> = outcome
        .records
        .iter()
        .filter(|record| record.name == "Locked")
        .map(|record| record.text.clone())
        .collect();
    expect_eq!(
        texts,
        vec![
            Some("[a](/Docs/Sub/Target.md)".to_owned()),
            Some("[a](/Archive/Docs/Sub/Target.md)".to_owned())
        ]
    );
    Ok(())
}

#[gtest]
fn a_new_record_that_a_root_link_now_finds_nearer_takes_the_link_and_it_is_kept() -> Result<()> {
    let records = vec![root(), record(0, "Foo"), record(0, "Docs"), note(2, "n", "[x](Foo)")];

    let outcome = run(records, json!([{"create": {"under": path("Docs"), "name": "Foo"}}])).or_fail()?;

    expect_eq!(find(&outcome, "n").text.as_deref(), Some("[x](/Foo)"));
    Ok(())
}

#[gtest]
fn a_new_record_deeper_down_does_not_take_a_root_link() -> Result<()> {
    let records = vec![
        root(),
        record(0, "Purchases"),
        record(1, "Sofa"),
        record(0, "Docs"),
        record(3, "Purchases"),
        note(3, "n", "[x](Purchases/Sofa)"),
    ];
    let edits = json!([{"create": {"under": path("Docs/Purchases"), "name": "Sofa"}}]);

    let outcome = run(records, edits).or_fail()?;

    expect_eq!(find(&outcome, "n").text.as_deref(), Some("[x](/Purchases/Sofa)"));
    Ok(())
}

#[gtest]
fn a_parent_link_is_settled_before_a_delete_reads_it() -> Result<()> {
    let mut r = record(0, "r");
    r.parent = Some(vec![text("T/A")]);
    let records = vec![
        root(),
        record(0, "T"),
        record(1, "A"),
        record(1, "B"),
        record(1, "Arch"),
        r,
    ];
    let edits = json!([
        {"move": path("T/A"), "to": path("T/Arch")},
        {"move": path("T/B"), "to": path("T"), "name": "A"},
        {"delete": path("T/A")},
    ]);

    let outcome = run(records, edits).or_fail()?;

    expect_eq!(find(&outcome, "r").parent, Some(vec![text("T/Arch/A")]));
    Ok(())
}
