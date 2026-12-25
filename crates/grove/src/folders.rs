//! What a graph holds, in short: its folders at the top and what each says belongs in it. For a program that has to know
//! whether a graph is worth asking, such as an agent when its session starts.

use crate::cli::Command;
use crate::{Failure, read as run};
use serde::Serialize;
use serde_json::Value;
use std::path::Path;
use typed_graph_files::recover;

/// The most that are listed: a graph with more at its top isn't told apart by them.
const MOST: usize = 40;

#[derive(Serialize)]
pub struct Holds {
    /// The root's `description`.
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    folders: Vec<Folder>,
    /// How many aren't listed.
    #[serde(skip_serializing_if = "Option::is_none")]
    more: Option<usize>,
}

#[derive(Serialize)]
struct Folder {
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
}

/// Reads it as `grove tree --depth 1` does, so from the service when that runs.
pub fn read(home: &Path, root: &Path) -> Result<Holds, Failure> {
    recover(root)?;
    let command = Command::Tree {
        reference: None,
        depth: Some(1),
        service: false,
    };
    let mut printed = Vec::new();
    run(home, root, command, &mut printed, &mut std::io::sink())?;
    let tree: Value = serde_json::from_slice(&printed).map_err(|error| Failure::Output(error.into()))?;
    Ok(sum_up(&tree))
}

fn sum_up(tree: &Value) -> Holds {
    let children = tree["children"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut folders: Vec<Folder> = children
        .iter()
        .map(|child| &child["record"])
        .filter(|record| record.get("content").is_none() || has_children(record))
        .map(|record| Folder {
            path: record["path"].as_str().unwrap_or_default().to_owned(),
            description: describe(record),
        })
        .collect();
    let more = folders.len().checked_sub(MOST).filter(|more| *more > 0);
    folders.truncate(MOST);
    Holds {
        description: describe(&tree["record"]),
        folders,
        more,
    }
}

fn has_children(record: &Value) -> bool {
    record["children"]
        .as_array()
        .is_some_and(|children| !children.is_empty())
}

/// Its `description`, also where that isn't declared and is kept with its kind.
fn describe(record: &Value) -> Option<String> {
    let said = &record["fields"]["description"];
    said.as_str().or_else(|| said["value"].as_str()).map(ToOwned::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;
    use serde_json::json;

    #[gtest]
    fn folders_are_listed_with_what_they_say_and_files_are_not() {
        let tree = json!({
            "record": {"path": "", "fields": {"description": "All of it"}},
            "children": [
                {"record": {"path": "Books", "fields": {"description": "Books I own"}, "children": []}},
                {"record": {"path": "Old", "fields": {"description": {"kept": "text", "value": "As found"}}, "children": []}},
                {"record": {"path": "note", "fields": {}, "content": {}, "children": []}},
                {"record": {"path": "Shed", "fields": {}, "content": {}, "children": [{"path": "Shed/roof"}]}},
            ],
        });

        let holds = serde_json::to_value(sum_up(&tree)).expect("JSON");

        expect_eq!(
            holds,
            json!({
                "description": "All of it",
                "folders": [
                    {"path": "Books", "description": "Books I own"},
                    {"path": "Old", "description": "As found"},
                    {"path": "Shed"},
                ],
            })
        );
    }

    #[gtest]
    fn a_long_top_is_cut_and_says_by_how_much() {
        let children: Vec<Value> = (0..MOST + 3)
            .map(|n| json!({"record": {"path": format!("F{n}"), "fields": {}, "children": []}}))
            .collect();

        let holds = sum_up(&json!({"record": {"fields": {}}, "children": children}));

        expect_eq!((holds.folders.len(), holds.more), (MOST, Some(3)));
    }
}
