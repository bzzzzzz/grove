//! What the classifier said before it made suggestions. It filed what it was sure of and wrote the rest on the record
//! itself, under the field `classify`, until the person had gone over it. A run turns each into a suggestion.

use crate::Failure;
use crate::filing;
use crate::form::{Form, path_of};
use crate::graph::{Record, Tg, Tree};
use crate::on::FIELD;
use crate::question::Answer;
use crate::run::{draft, pass_over};
use serde_json::{Value, json};

/// Whether something is still said on a record of the graph.
pub fn is_said(tree: &Tree) -> bool {
    tree.record.fields.contains_key(FIELD) || tree.children.iter().any(is_said)
}

/// Takes what is said off each record, and suggests it where it is of use. What failed is tried again as if new.
pub fn take_over(grove: &Tg, tree: &Tree) -> Result<(), Failure> {
    let mut records = Vec::new();
    collect(tree, &mut records);
    for record in records {
        pass_over(take_one(grove, tree, record))?;
    }
    Ok(())
}

fn collect<'a>(tree: &'a Tree, records: &mut Vec<&'a Record>) {
    if tree.record.fields.contains_key(FIELD) {
        records.push(&tree.record);
    }
    tree.children.iter().for_each(|child| collect(child, records));
}

fn take_one(grove: &Tg, tree: &Tree, record: &Record) -> Result<(), Failure> {
    let said = &record.fields[FIELD];
    let path = path_of(record);
    let revision = format!("--revision={path}={}", record.revision);
    let unsaid = json!({"unset": {"path": path}, "field": FIELD});
    // First, as a suggestion is about the record as it is when it is made.
    grove.apply(&[unsaid], &["--as", "agent", &revision])?;
    let why = said["why"].as_str().unwrap_or_default();
    let form = match said["state"].as_str() {
        // It is in its place, for the person to say yes to.
        Some("filed") => Form::of(record),
        Some("unsure") => {
            let answer = said["answer"]
                .as_str()
                .and_then(|answer| serde_json::from_str(answer).ok());
            let Some(mut answer): Option<Answer> = answer else {
                return Ok(());
            };
            if !record.is_in_inbox() {
                answer.place = Some(record.home().to_owned());
            }
            match filing::judge(grove, record, tree, &answer) {
                Ok(form) => form,
                // The graph has changed since: a capture is asked about again.
                Err(Failure::Unusable(_)) => return Ok(()),
                Err(other) => return Err(other),
            }
        }
        _ => return Ok(()),
    };
    let edits: Vec<Value> = form.edits(record);
    grove
        .suggest(&draft(record, &form.name, why, &edits, false, "open"))
        .map(|_| ())
}
