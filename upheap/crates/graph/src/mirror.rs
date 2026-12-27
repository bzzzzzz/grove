//! Where each mirrored table goes in the graph: the only hand-written part of the mapping. A table's columns come
//! from the database (schema.rs), so this names tables, not columns.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::schema::Table;

/// The kind of record a table's rows are, or sit in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum On {
    /// The graph's root record.
    Root,
    Heap,
    Item,
    Document,
    Version,
    /// An image of an item's documents: a record whose content is the image's bytes.
    Image,
}

impl On {
    /// The types its records take.
    pub(crate) fn types(self) -> &'static [&'static str] {
        match self {
            On::Root => &[],
            On::Heap => &["upheap_heap"],
            On::Item => &["upheap_note", "upheap_task", "upheap_reminder"],
            On::Document => &["upheap_document"],
            On::Version => &["upheap_document_version"],
            On::Image => &["upheap_document_image"],
        }
    }

    pub(crate) fn of_type(kind: &str) -> Option<Self> {
        [On::Heap, On::Item, On::Document, On::Version, On::Image]
            .into_iter()
            .find(|on| on.types().contains(&kind))
    }

    /// Whether its records hold content: a text in a Markdown file, or an image's bytes.
    fn has_content(self) -> bool {
        matches!(self, On::Heap | On::Item | On::Version | On::Image)
    }
}

/// One table's place in the graph.
pub(crate) struct Part {
    pub table: &'static str,
    pub on: On,
    /// `None`: each row is a record. `Some(field)`: each row is an entry of that group field of its owner's record.
    pub group: Option<&'static str>,
    /// For a group: the column that holds its owner's id; none when the owner is the root.
    pub owner: Option<&'static str>,
    /// For a group of the root: the column a row has set when it is this group's, of a table that has another.
    pub only: Option<&'static str>,
    /// The column that is the record's content, a text or bytes, not a field.
    pub text: Option<&'static str>,
}

const fn record(table: &'static str, on: On, text: Option<&'static str>) -> Part {
    Part {
        table,
        on,
        group: None,
        owner: None,
        only: None,
        text,
    }
}

const fn group(table: &'static str, on: On, field: &'static str, owner: Option<&'static str>) -> Part {
    Part {
        table,
        on,
        group: Some(field),
        owner,
        only: None,
        text: None,
    }
}

/// Every table that is mirrored, records before the groups on them.
pub(crate) const PARTS: &[Part] = &[
    record("heaps", On::Heap, Some("context")),
    record("items", On::Item, Some("description")),
    record("item_documents", On::Document, None),
    record("document_versions", On::Version, Some("source")),
    record(IMAGE_TABLE, On::Image, Some("bytes")),
    group("users", On::Root, "upheap_users", None),
    // The one team is nothing the person made, so it has no folder: the heaps begin at the graph's root.
    group("teams", On::Root, "upheap_teams", None),
    Part {
        only: Some("team_id"),
        ..group("tags", On::Root, "upheap_team_tags", None)
    },
    group("agents", On::Root, "upheap_agents", None),
    group("agent_heaps", On::Root, "upheap_agent_heaps", None),
    group("agent_own_heaps", On::Root, "upheap_agent_own_heaps", None),
    group("heap_priorities", On::Heap, "priorities", Some("heap_id")),
    group("heap_suggestions", On::Heap, "suggestions", Some("heap_id")),
    group("tags", On::Heap, "tags", Some("heap_id")),
    group("item_steps", On::Item, "steps", Some("item_id")),
    group("item_questions", On::Item, "questions", Some("item_id")),
    group("item_comments", On::Item, "comments", Some("item_id")),
    group("item_turns", On::Item, "turns", Some("item_id")),
    group("item_runs", On::Item, "runs", Some("item_id")),
    group("item_tags", On::Item, "tags", Some("item_id")),
    group("item_former_handles", On::Item, "former_handles", Some("item_id")),
    group("document_comments", On::Version, "comments", Some("version_id")),
];

/// The type of the folder that Grove 0.2.0 kept the team in, with the heaps below it. It is read, and the next write
/// moves its heaps to the graph's root and deletes it.
pub(crate) const OLD_TEAM: &str = "upheap_team";

/// The groups that folder had: its tags, and its members, which nothing is mirrored under now.
pub(crate) const OLD_TEAM_TAGS: &str = "tags";
pub(crate) const OLD_TEAM_MEMBERS: &str = "members";

/// The table rebuilt from a version's text on import, as the service fills it, rather than mirrored.
pub(crate) const BLOCKS: &str = "document_blocks";

/// The folder of an item's documents, in its heap's folder.
pub(crate) const DOCUMENTS: &str = "Documents";

/// The table of the images, whose bytes are a record's file.
pub(crate) const IMAGE_TABLE: &str = "document_images";

/// The folder of an item's images, in the folder of its documents.
pub(crate) const IMAGES: &str = "Images";

/// The extension an image's file has, by its content type; none for a type a document doesn't take.
pub(crate) fn image_extension(content_type: &str) -> Option<&'static str> {
    match content_type {
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpg"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        _ => None,
    }
}

/// Every table the mirror reads or fills, once each.
pub(crate) fn tables() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = PARTS.iter().map(|part| part.table).collect();
    names.sort_unstable();
    names.dedup();
    names.push(BLOCKS);
    names
}

/// The declarations the mirror writes, from the columns: `(types, fields)`, each by name, for `declares.types` and
/// `declares.fields` of the graph's root.
/// Every field is internal, as Upheap keeps it.
pub(crate) fn declarations(tables: &BTreeMap<String, Table>) -> (Map<String, Value>, Map<String, Value>) {
    let mut types = Map::new();
    let mut fields = Map::new();
    for part in PARTS.iter().filter(|part| part.group.is_some() && part.on == On::Root) {
        if let Some(name) = part.group {
            fields.insert(name.to_owned(), group_declaration(&tables[part.table]));
        }
    }
    for on in [On::Heap, On::Item, On::Document, On::Version, On::Image] {
        let mut declared = Map::new();
        for part in PARTS.iter().filter(|part| part.on == on) {
            let table = &tables[part.table];
            match part.group {
                Some(name) => declared.insert(name.to_owned(), group_declaration(table)),
                None => {
                    for column in table
                        .columns
                        .iter()
                        .filter(|column| Some(column.name.as_str()) != part.text)
                    {
                        let field = json!({"kind": column.kind.declared(), "internal": true});
                        declared.insert(column.field.clone(), field);
                    }
                    None
                }
            };
        }
        let mut declaration = Map::new();
        if on.has_content() {
            declaration.insert("content".to_owned(), json!("blob"));
        }
        declaration.insert("fields".to_owned(), Value::Object(declared));
        for kind in on.types() {
            types.insert((*kind).to_owned(), Value::Object(declaration.clone()));
        }
    }
    (types, fields)
}

/// A group `many`, kept in the order the rows are written in (the table's key), whose entries have a table's columns.
fn group_declaration(table: &Table) -> Value {
    let entry: Map<String, Value> = table
        .columns
        .iter()
        .map(|column| (column.field.clone(), json!({"kind": column.kind.declared()})))
        .collect();
    json!({"kind": "group", "many": true, "ordered": true, "internal": true, "fields": entry})
}
