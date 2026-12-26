//! Records held in memory, and what the tests do with them.

// Each test file uses a part of it.
#![allow(dead_code)]

use serde_json::{Value, json};
use std::sync::Arc;
use typed_graph_core::{
    ApplyOptions, ApplyRefusal, BlobInfo, Edit, FieldDecl, FieldKind, FieldValue, Graph, Outcome, RecordInput,
    SearchOptions, Words, apply,
};

pub fn record(home: usize, name: &str) -> RecordInput {
    RecordInput {
        home: Some(home),
        name: name.to_owned(),
        ..Default::default()
    }
}

pub fn blob(home: usize, name: &str, extension: &str, media_type: &str, text: Option<&str>) -> RecordInput {
    RecordInput {
        blob: Some(BlobInfo {
            media_type: media_type.into(),
            extension: extension.into(),
            size: 0,
            hash: String::new(),
        }),
        text: text.map(str::to_owned),
        ..record(home, name)
    }
}

/// A Markdown file.
pub fn note(home: usize, name: &str, text: &str) -> RecordInput {
    blob(home, name, "md", "text/markdown", Some(text))
}

pub fn typed(mut input: RecordInput, type_name: &str) -> RecordInput {
    input.r#type = Some(type_name.to_owned());
    input
}

pub fn with_field(mut input: RecordInput, name: &str, value: FieldValue) -> RecordInput {
    input.fields.insert(name.to_owned(), value);
    input
}

pub fn text(value: &str) -> FieldValue {
    FieldValue::Text(value.into())
}

pub fn field(kind: FieldKind) -> FieldDecl {
    FieldDecl::of_kind(kind)
}

/// The records under a root that declares nothing.
pub fn graph_of(records: Vec<RecordInput>) -> Graph {
    let root = RecordInput {
        name: "root".into(),
        ..Default::default()
    };
    Graph::load(std::iter::once(root).chain(records).collect())
}

pub fn path(p: &str) -> Value {
    json!({"path": p})
}

pub fn run(records: Vec<RecordInput>, edits: Value) -> Result<Outcome, ApplyRefusal> {
    let edits: Vec<Edit> = serde_json::from_value(edits).expect("valid edits");
    apply(records, &edits, &ApplyOptions::default(), &mut || "id".to_owned())
}

pub fn find<'a>(outcome: &'a Outcome, name: &str) -> &'a RecordInput {
    outcome
        .records
        .iter()
        .find(|record| record.name == name)
        .expect("a record with the name")
}

/// The records found, with an index of the texts that the graph itself holds.
pub fn search(graph: &Graph, words: &str, options: &SearchOptions) -> Vec<usize> {
    let index = graph.index_words(|idx| Some(Arc::new(Words::of([graph.text(idx)?]))));
    let found = graph.search_in(&index, words, options);
    found.into_iter().map(|hit| hit.record).collect()
}
