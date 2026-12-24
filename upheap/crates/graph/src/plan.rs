//! The edits that turn what the graph holds into what the database says.

use std::collections::HashMap;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use crate::GraphError;
use crate::records::{ROOT, Record, Records};

/// The edits for `grove apply` that turn `have` into `want`, matched by id and not by name: creates (parents first),
/// then moves, then field and text changes, then deletes (children first). Both lists come parent first, as `read` and
/// `export` make them. Nothing when they hold the same.
///
/// Records are found by the path they have at that point of the edits. Two records that swap names, or a record
/// made under the name of one that is deleted, are two records of one path for a while, which `grove` refuses as
/// ambiguous.
pub fn plan(have: &Records, want: &Records) -> Result<Vec<Value>, GraphError> {
    let have_by_id: HashMap<&str, &Record> = have.iter().map(|record| (record.id.as_str(), record)).collect();
    let want_by_id: HashMap<&str, &Record> = want.iter().map(|record| (record.id.as_str(), record)).collect();
    let mut paths: HashMap<String, String> = have
        .iter()
        .map(|record| (record.id.clone(), record.path.clone()))
        .collect();
    let mut edits = Vec::new();

    for record in want
        .iter()
        .filter(|record| !have_by_id.contains_key(record.id.as_str()))
    {
        let parent = path_of(&paths, record)?;
        paths.insert(record.id.clone(), join(&parent, &record.name));
        edits.push(create(&parent, record));
    }
    for record in want.iter().filter(|record| record.id != ROOT) {
        let Some(old) = have_by_id.get(record.id.as_str()) else {
            continue;
        };
        if old.parent == record.parent && old.name == record.name {
            continue;
        }
        let parent = path_of(&paths, record)?;
        let from = paths[&record.id].clone();
        let to = join(&parent, &record.name);
        edits.push(json!({"move": {"path": from}, "to": {"path": parent}, "name": record.name}));
        rename_below(&mut paths, &from, &to);
    }
    for record in want {
        let Some(old) = have_by_id.get(record.id.as_str()) else {
            continue;
        };
        edits.extend(changes(&paths[&record.id], old, record));
    }
    for record in have
        .iter()
        .rev()
        .filter(|record| !want_by_id.contains_key(record.id.as_str()))
    {
        edits.push(json!({"delete": {"path": paths[&record.id]}}));
    }
    Ok(edits)
}

fn path_of(paths: &HashMap<String, String>, record: &Record) -> Result<String, GraphError> {
    let parent = record.parent.clone().unwrap_or_default();
    paths.get(&parent).cloned().ok_or(GraphError::ParentMissing {
        id: record.id.clone(),
        parent,
    })
}

fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else {
        format!("{parent}/{name}")
    }
}

/// Moves every path at or below `from` to `to`.
fn rename_below(paths: &mut HashMap<String, String>, from: &str, to: &str) {
    for path in paths.values_mut() {
        if path == from {
            *path = to.to_owned();
        } else if let Some(rest) = path.strip_prefix(from).and_then(|rest| rest.strip_prefix('/')) {
            *path = format!("{to}/{rest}");
        }
    }
}

fn create(parent: &str, record: &Record) -> Value {
    let mut create = json!({"under": {"path": parent}, "name": record.name});
    if let Some(kind) = &record.kind {
        create["type"] = json!(kind);
    }
    if !record.fields.is_empty() {
        create["fields"] = Value::Object(record.fields.clone());
    }
    if let Some(text) = &record.text {
        create["content"] = blob(text);
    }
    if let Some(blob) = &record.blob {
        // The bytes are not here: `write` puts them in from the database, for the images it creates.
        create["content"] = json!({"mediaType": blob.media_type, "extension": blob.extension});
    }
    json!({"create": create})
}

fn blob(text: &str) -> Value {
    json!({"mediaType": "text/markdown", "bytes": STANDARD.encode(text)})
}

/// The edits that bring `old`, at `path`, to what `new` says: its type, its fields, its text. A record's bytes are not
/// compared: an image is keyed by its hash and never changes, so it is written once, when it is created.
fn changes(path: &str, old: &Record, new: &Record) -> Vec<Value> {
    let mut edits = Vec::new();
    if let Some(kind) = new.kind.as_ref().filter(|kind| old.kind.as_ref() != Some(kind)) {
        edits.push(json!({"set": {"path": path}, "field": "type", "value": kind}));
    }
    for (field, value) in &new.fields {
        if !old.fields.get(field).is_some_and(|had| same(had, value)) {
            edits.push(json!({"set": {"path": path}, "field": field, "value": value}));
        }
    }
    for field in old.fields.keys().filter(|field| !new.fields.contains_key(*field)) {
        edits.push(json!({"unset": {"path": path}, "field": field}));
    }
    if let Some(text) = new.text.as_ref().filter(|text| old.text.as_ref() != Some(text)) {
        edits.push(json!({"content": {"path": path}, "blob": blob(text)}));
    }
    edits
}

/// Whether two values are the same, a number being the same whether `grove` wrote it as `1` or `1.0`.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a == b || a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(key, a)| b.get(key).is_some_and(|b| same(a, b)))
        }
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;
    use serde_json::Map;

    fn record(id: &str, parent: &str, name: &str, path: &str) -> Record {
        Record {
            id: id.to_owned(),
            parent: Some(parent.to_owned()),
            name: name.to_owned(),
            kind: Some("upheap_note".to_owned()),
            fields: Map::new(),
            text: Some("text\n".to_owned()),
            blob: None,
            path: path.to_owned(),
        }
    }

    fn root() -> Record {
        Record {
            parent: None,
            kind: None,
            text: None,
            ..record(ROOT, "", "", "")
        }
    }

    fn with_field(mut record: Record, field: &str, value: Value) -> Record {
        record.fields.insert(field.to_owned(), value);
        record
    }

    #[gtest]
    fn a_new_record_is_created_under_its_parent() {
        let want = vec![root(), with_field(record("a", "", "Note", ""), "n", json!(1))];

        let edits = plan(&vec![root()], &want).unwrap();

        expect_that!(
            edits,
            elements_are![eq(&json!({"create": {
                "under": {"path": ""},
                "name": "Note",
                "type": "upheap_note",
                "fields": {"n": 1},
                "content": {"mediaType": "text/markdown", "bytes": "dGV4dAo="},
            }}))]
        );
    }

    #[gtest]
    fn a_new_image_is_created_without_its_bytes_and_one_that_is_there_is_not_written_again() {
        let image = |path: &str| Record {
            kind: Some("upheap_document_image".to_owned()),
            text: None,
            blob: Some(crate::Blob {
                media_type: "image/png".to_owned(),
                extension: "png".to_owned(),
            }),
            ..record("img", "", "abc", path)
        };

        let created = plan(&vec![root()], &vec![root(), image("")]).unwrap();
        let unchanged = plan(&vec![root(), image("abc")], &vec![root(), image("")]).unwrap();

        expect_that!(
            created,
            elements_are![eq(&json!({"create": {
                "under": {"path": ""},
                "name": "abc",
                "type": "upheap_document_image",
                "content": {"mediaType": "image/png", "extension": "png"},
            }}))]
        );
        expect_that!(unchanged, is_empty());
    }

    #[gtest]
    fn a_changed_field_is_set_and_a_field_that_went_is_unset() {
        let have = vec![
            root(),
            with_field(
                with_field(record("a", "", "Note", "Note"), "n", json!(1)),
                "gone",
                json!("x"),
            ),
        ];
        let want = vec![root(), with_field(record("a", "", "Note", ""), "n", json!(2))];

        let edits = plan(&have, &want).unwrap();

        expect_that!(
            edits,
            elements_are![
                eq(&json!({"set": {"path": "Note"}, "field": "n", "value": 2})),
                eq(&json!({"unset": {"path": "Note"}, "field": "gone"})),
            ]
        );
    }

    #[gtest]
    fn a_number_written_as_a_float_is_the_same_number() {
        let have = vec![root(), with_field(record("a", "", "Note", "Note"), "n", json!(1))];
        let want = vec![root(), with_field(record("a", "", "Note", ""), "n", json!(1.0))];

        expect_that!(plan(&have, &want).unwrap(), is_empty());
    }

    #[gtest]
    fn a_changed_text_is_written_as_content() {
        let have = vec![root(), record("a", "", "Note", "Note")];
        let mut changed = record("a", "", "Note", "");
        changed.text = Some("new".to_owned());

        let edits = plan(&have, &vec![root(), changed]).unwrap();

        expect_that!(
            edits,
            elements_are![eq(
                &json!({"content": {"path": "Note"}, "blob": {"mediaType": "text/markdown", "bytes": "bmV3"}})
            )]
        );
    }

    #[gtest]
    fn a_new_title_moves_the_file_and_what_is_below_follows() {
        let have = vec![
            root(),
            record("h", "", "Old", "Old"),
            record("a", "h", "Note", "Old/Note"),
        ];
        let mut after = record("a", "h", "Note", "");
        after.fields.insert("n".to_owned(), json!(1));
        let want = vec![root(), record("h", "", "New", ""), after];

        let edits = plan(&have, &want).unwrap();

        expect_that!(
            edits,
            elements_are![
                eq(&json!({"move": {"path": "Old"}, "to": {"path": ""}, "name": "New"})),
                eq(&json!({"set": {"path": "New/Note"}, "field": "n", "value": 1})),
            ]
        );
    }

    #[gtest]
    fn a_removed_row_is_deleted_below_first() {
        let have = vec![
            root(),
            record("h", "", "Heap", "Heap"),
            record("a", "h", "Note", "Heap/Note"),
        ];

        let edits = plan(&have, &vec![root()]).unwrap();

        expect_that!(
            edits,
            elements_are![
                eq(&json!({"delete": {"path": "Heap/Note"}})),
                eq(&json!({"delete": {"path": "Heap"}})),
            ]
        );
    }

    #[gtest]
    fn the_same_records_need_no_edits() {
        let have = vec![root(), record("a", "", "Note", "Note")];
        let want = vec![root(), record("a", "", "Note", "")];

        expect_that!(plan(&have, &want).unwrap(), is_empty());
    }
}
