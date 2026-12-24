//! The mirrored records, as the database holds them (`export`) and as the graph holds them (`read`).

use std::path::Path;

use serde_json::{Map, Value};

use crate::mirror::{DOCUMENTS, IMAGES, On};
use crate::{GraphError, Grove};

/// The identity of the graph's root record.
pub(crate) const ROOT: &str = "";

/// A record the mirror owns. Records come parent first.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    /// What matches a record in the graph to one from the database, whatever its name: the row's id, or for a folder
    /// with no row (an item's documents) its parent's identity and its name, as a path. The root's is empty.
    pub id: String,
    /// The identity of the record it sits in; none for the root.
    pub parent: Option<String>,
    pub name: String,
    /// Its type; none for a folder with no row.
    pub kind: Option<String>,
    pub fields: Map<String, Value>,
    /// The text of a Markdown record: the row's body.
    pub text: Option<String>,
    /// The content of a record that holds bytes, an image.
    pub blob: Option<Blob>,
    /// Where `read` found it; empty for a record `export` made.
    pub path: String,
}

/// The content of a record that isn't a text: an image, how its file is named and typed. Its bytes are not here: an
/// image never changes, so they are read from its file only when imported, and from the database only when written.
#[derive(Clone, Debug, PartialEq)]
pub struct Blob {
    pub media_type: String,
    /// Without the dot.
    pub extension: String,
}

pub type Records = Vec<Record>;

/// The identity of a folder with no row, from its parent's and its name.
pub(crate) fn folder_id(parent: &str, name: &str) -> String {
    format!("{parent}/{name}")
}

/// What the graph holds of the mirror: `grove tree` plus each Markdown text read from disk. Records the owner keeps
/// in the same graph, of other types or in other places, are left out.
pub fn read(grove: &Grove) -> Result<Records, GraphError> {
    let tree = grove.tree()?;
    let mut records = Vec::new();
    let root = &tree["record"];
    let mut fields = fields_of(root);
    fields.retain(|name, _| name.starts_with("upheap_"));
    records.push(Record {
        id: ROOT.to_owned(),
        parent: None,
        name: String::new(),
        kind: None,
        fields,
        text: None,
        blob: None,
        path: String::new(),
    });
    let parent = Place {
        id: ROOT,
        kind: None,
        name: "",
        folder_depth: None,
    };
    walk(grove.root(), &tree["children"], &parent, &mut records)?;
    Ok(records)
}

/// Where a record's children are looked for.
struct Place<'a> {
    id: &'a str,
    kind: Option<&'a str>,
    name: &'a str,
    /// How many folders of an item's documents are above and including it: 1 for `Documents`, 2 for an item's folder, 3
    /// for its `Images`.
    folder_depth: Option<u8>,
}

fn walk(root: &Path, children: &Value, parent: &Place<'_>, out: &mut Records) -> Result<(), GraphError> {
    for child in children.as_array().into_iter().flatten() {
        let record = &child["record"];
        let path = record["path"].as_str().unwrap_or_default();
        let name = record["name"].as_str().unwrap_or_default();
        let kind = record["type"].as_str();
        let (id, folders) = match kind {
            Some(kind) if kind.starts_with("upheap_") => (upheap_id(record, path)?, None),
            Some(_) => continue,
            None => match folders_of(parent, name) {
                Some(folders) => (folder_id(parent.id, name), Some(folders)),
                None => continue,
            },
        };
        let fields = fields_of(record);
        let content = &record["content"];
        let is_image = kind.and_then(On::of_type) == Some(On::Image);
        let (text, blob) = match (content.is_null(), is_image) {
            (true, _) => (None, None),
            (false, true) => (None, Some(blob_of(content))),
            (false, false) => (Some(read_text(root, path, name, content["extension"].as_str())?), None),
        };
        out.push(Record {
            id: id.clone(),
            parent: Some(parent.id.to_owned()),
            name: name.to_owned(),
            kind: kind.map(str::to_owned),
            fields,
            text,
            blob,
            path: path.to_owned(),
        });
        let place = Place {
            id: &id,
            kind,
            name,
            folder_depth: folders,
        };
        walk(root, &child["children"], &place, out)?;
    }
    Ok(())
}

/// How deep in an item's documents a folder with no type named `name` in `parent` is, or none when it isn't the
/// mirror's: only `Documents` of a heap, the folders in it, and the `Images` of each, are.
fn folders_of(parent: &Place<'_>, name: &str) -> Option<u8> {
    match (parent.kind, parent.folder_depth) {
        (Some(kind), None) if On::of_type(kind) == Some(On::Heap) && name == DOCUMENTS => Some(1),
        (None, Some(1)) if parent.name == DOCUMENTS => Some(2),
        (None, Some(2)) if name == IMAGES => Some(3),
        _ => None,
    }
}

fn upheap_id(record: &Value, path: &str) -> Result<String, GraphError> {
    record["fields"]["upheap_id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| GraphError::NoId { path: path.to_owned() })
}

fn fields_of(record: &Value) -> Map<String, Value> {
    record["fields"].as_object().cloned().unwrap_or_default()
}

/// The type and extension of a record with content that isn't a text, as `content` says.
fn blob_of(content: &Value) -> Blob {
    Blob {
        media_type: content["mediaType"].as_str().unwrap_or_default().to_owned(),
        extension: content["extension"].as_str().unwrap_or_default().to_owned(),
    }
}

/// The text of a Markdown record: its file with the block of fields at its top dropped. A folder's file is the one
/// named like it inside it.
fn read_text(root: &Path, path: &str, name: &str, extension: Option<&str>) -> Result<String, GraphError> {
    let file = |relative: String| match extension {
        Some(extension) => root.join(format!("{relative}.{extension}")),
        None => root.join(relative),
    };
    let own = file(path.to_owned());
    let index = file(format!("{path}/{name}"));
    let file = if root.join(path).is_dir() { index } else { own };
    let contents = std::fs::read_to_string(&file).map_err(|source| GraphError::File { path: file, source })?;
    Ok(without_block(&contents).to_owned())
}

/// `contents` after the `+++` block that opens it, which is all of it when it doesn't open with one.
fn without_block(contents: &str) -> &str {
    let Some(rest) = contents.strip_prefix("+++\n") else {
        return contents;
    };
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        offset += line.len();
        if line.trim_end_matches('\n') == "+++" {
            return &rest[offset..];
        }
    }
    contents
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn the_text_is_what_follows_the_block() {
        expect_that!(without_block("+++\ntype = \"x\"\n+++\nbody\n"), eq("body\n"));
        expect_that!(without_block("+++\ntype = \"x\"\n+++\n"), eq(""));
        expect_that!(
            without_block("+++\na = 1\n+++\n\n+++\nnot a block\n"),
            eq("\n+++\nnot a block\n")
        );
        expect_that!(without_block("no block\n"), eq("no block\n"));
    }
}
