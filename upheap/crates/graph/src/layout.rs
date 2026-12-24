//! The database's rows laid out as records: where each goes, and what it is named.

use std::collections::{BTreeMap, HashMap, HashSet};

use sea_orm::DatabaseConnection;
use serde_json::{Map, Value};

use crate::GraphError;
use crate::mirror::{DOCUMENTS, IMAGES, On, PARTS, Part, image_extension, tables};
use crate::names::{key, sanitize, with_suffix};
use crate::records::{Blob, ROOT, Record, Records, folder_id};
use crate::schema::{Kind, Row, Table, describe, select};

/// Every mirrored table: its columns and its rows.
pub(crate) struct Loaded {
    pub tables: BTreeMap<String, Table>,
    pub rows: BTreeMap<String, Vec<Row>>,
}

/// Reads the mirrored tables, the one derived from versions' texts included. An image's bytes are read only with `blobs`.
pub(crate) async fn load(db: &DatabaseConnection, blobs: bool) -> Result<Loaded, GraphError> {
    let mut loaded = Loaded {
        tables: BTreeMap::new(),
        rows: BTreeMap::new(),
    };
    for name in tables() {
        let table = describe(db, name).await?;
        loaded.rows.insert(name.to_owned(), select(db, &table, blobs).await?);
        loaded.tables.insert(name.to_owned(), table);
    }
    Ok(loaded)
}

/// What the database holds, as records. The whole database is read: a person's tasks are hundreds of records, and that
/// is cheap, so nothing is kept between calls. An image's bytes are left in the database: its record says only its
/// type, and `write` fetches the bytes of an image it creates.
pub async fn export(db: &DatabaseConnection) -> Result<Records, GraphError> {
    layout(&load(db, false).await?)
}

/// Every mirrored table's rows, in key order, for comparing two databases. Image bytes included, base64 encoded.
pub async fn rows(db: &DatabaseConnection) -> Result<BTreeMap<String, Vec<Row>>, GraphError> {
    Ok(load(db, true).await?.rows)
}

/// A record before it is named.
struct Node {
    record: Record,
    on: On,
    /// What it is named after, and what is added to it when a sibling has the name.
    title: String,
    suffix: String,
    /// A name that is already its own and clashes with nothing.
    fixed: bool,
    created_at: i64,
}

fn layout(loaded: &Loaded) -> Result<Records, GraphError> {
    let mut nodes = vec![Node {
        record: Record {
            id: ROOT.to_owned(),
            parent: None,
            name: String::new(),
            kind: None,
            fields: Map::new(),
            text: None,
            blob: None,
            path: String::new(),
        },
        on: On::Root,
        title: String::new(),
        suffix: String::new(),
        fixed: true,
        created_at: 0,
    }];
    let mut index = HashMap::from([(ROOT.to_owned(), 0)]);
    for part in PARTS.iter().filter(|part| part.group.is_none()) {
        let table = &loaded.tables[part.table];
        for row in &loaded.rows[part.table] {
            add_record(loaded, part, table, row, &mut nodes, &mut index)?;
        }
    }
    for part in PARTS.iter().filter(|part| part.group.is_some()) {
        add_group(loaded, part, &mut nodes, &index)?;
    }
    name_and_order(nodes, &index)
}

fn add_record(
    loaded: &Loaded,
    part: &Part,
    table: &Table,
    row: &Row,
    nodes: &mut Vec<Node>,
    index: &mut HashMap<String, usize>,
) -> Result<(), GraphError> {
    let text = |column: &str| str_of(row, column);
    let owned = |column: &str| str_of(row, column).map(str::to_owned);
    let id = text("id").unwrap_or_default().to_owned();
    let created_at = row.get("created_at").and_then(Value::as_i64).unwrap_or(0);
    let (parent, title, suffix, kind, fixed) = match part.on {
        On::Team => (
            ROOT.to_owned(),
            owned("slug"),
            owned("slug"),
            "upheap_team".to_owned(),
            false,
        ),
        On::Heap => {
            let parent = text("parent_id").or(text("team_id")).unwrap_or_default();
            (
                parent.to_owned(),
                owned("name"),
                owned("slug"),
                "upheap_heap".to_owned(),
                false,
            )
        }
        On::Item => (
            text("heap_id").unwrap_or_default().to_owned(),
            owned("title"),
            owned("key"),
            format!("upheap_{}", text("kind").unwrap_or_default()),
            false,
        ),
        On::Document => {
            // A document has no name of its own, and one named by its number would be named like its first version.
            let number = format!(
                "Document {}",
                row.get("number").and_then(Value::as_i64).unwrap_or_default()
            );
            let folder = documents_folder(loaded, part.table, row, nodes, index)?;
            (folder, Some(number), None, "upheap_document".to_owned(), true)
        }
        On::Image => {
            let documents = documents_folder(loaded, part.table, row, nodes, index)?;
            let folder = ensure_folder(&documents, IMAGES, nodes, index);
            (folder, owned("sha256"), None, "upheap_document_image".to_owned(), true)
        }
        On::Version => {
            let number = row
                .get("number")
                .and_then(Value::as_i64)
                .unwrap_or_default()
                .to_string();
            (
                text("document_id").unwrap_or_default().to_owned(),
                Some(number),
                None,
                "upheap_document_version".to_owned(),
                true,
            )
        }
        On::Root => return Ok(()),
    };
    let title = title.unwrap_or_default();
    let fields = fields_of(table, row, part.text);
    let (body, blob) = content_of(table, part, row)?;
    index.insert(id.clone(), nodes.len());
    nodes.push(Node {
        record: Record {
            id,
            parent: Some(parent),
            name: String::new(),
            kind: Some(kind),
            fields,
            text: body,
            blob,
            path: String::new(),
        },
        on: part.on,
        title,
        suffix: suffix.unwrap_or_default(),
        fixed,
        created_at,
    });
    Ok(())
}

/// The record's content in its row: a text, or an image's file type and extension (its bytes stay in the database).
fn content_of(table: &Table, part: &Part, row: &Row) -> Result<(Option<String>, Option<Blob>), GraphError> {
    let Some(column) = part.text else {
        return Ok((None, None));
    };
    if table.column(column).map(|column| column.kind) != Some(Kind::Blob) {
        return Ok((Some(str_of(row, column).unwrap_or_default().to_owned()), None));
    }
    let id = str_of(row, "id").unwrap_or_default();
    let media_type = str_of(row, "content_type").unwrap_or_default();
    let extension = image_extension(media_type).ok_or_else(|| GraphError::ImageType {
        id: id.to_owned(),
        content_type: media_type.to_owned(),
    })?;
    Ok((
        None,
        Some(Blob {
            media_type: media_type.to_owned(),
            extension: extension.to_owned(),
        }),
    ))
}

/// The folder `Documents/<item key>` of the item `row`, a row of `table`, belongs to, made when it isn't there yet; its
/// identity.
fn documents_folder(
    loaded: &Loaded,
    table: &str,
    document: &Row,
    nodes: &mut Vec<Node>,
    index: &mut HashMap<String, usize>,
) -> Result<String, GraphError> {
    let item_id = str_of(document, "item_id").unwrap_or_default();
    let orphan = || GraphError::Orphan {
        table: table.to_owned(),
        id: str_of(document, "id").unwrap_or_default().to_owned(),
        owner: item_id.to_owned(),
    };
    let item = loaded.rows["items"]
        .iter()
        .find(|item| str_of(item, "id") == Some(item_id))
        .ok_or_else(orphan)?;
    let heap = str_of(item, "heap_id").ok_or_else(orphan)?;
    let item_key = sanitize(str_of(item, "key").ok_or_else(orphan)?);
    let documents = ensure_folder(heap, DOCUMENTS, nodes, index);
    Ok(ensure_folder(&documents, &item_key, nodes, index))
}

fn ensure_folder(parent: &str, name: &str, nodes: &mut Vec<Node>, index: &mut HashMap<String, usize>) -> String {
    let id = folder_id(parent, name);
    if !index.contains_key(&id) {
        index.insert(id.clone(), nodes.len());
        nodes.push(Node {
            record: Record {
                id: id.clone(),
                parent: Some(parent.to_owned()),
                name: String::new(),
                kind: None,
                fields: Map::new(),
                text: None,
                blob: None,
                path: String::new(),
            },
            on: On::Document,
            title: name.to_owned(),
            suffix: String::new(),
            fixed: true,
            created_at: 0,
        });
    }
    id
}

/// Adds each row of a group's table to its owner's field.
fn add_group(
    loaded: &Loaded,
    part: &Part,
    nodes: &mut [Node],
    index: &HashMap<String, usize>,
) -> Result<(), GraphError> {
    let Some(field) = part.group else { return Ok(()) };
    let table = &loaded.tables[part.table];
    for row in &loaded.rows[part.table] {
        let owner = match part.owner {
            Some(column) => match str_of(row, column) {
                Some(owner) => owner,
                // A tag belongs to a heap or to a team, and is a group of the other part's.
                None => continue,
            },
            None => ROOT,
        };
        let node = index
            .get(owner)
            .map(|&at| &mut nodes[at])
            .filter(|node| node.on == part.on)
            .ok_or_else(|| GraphError::Orphan {
                table: part.table.to_owned(),
                id: table
                    .key
                    .iter()
                    .filter_map(|column| str_of(row, column))
                    .collect::<Vec<_>>()
                    .join("/"),
                owner: owner.to_owned(),
            })?;
        let entries = node
            .record
            .fields
            .entry(field.to_owned())
            .or_insert_with(|| Value::Array(Vec::new()));
        if let Value::Array(entries) = entries {
            entries.push(Value::Object(fields_of(table, row, None)));
        }
    }
    Ok(())
}

/// The fields of a row, each under the name of its column's field, but for the column that is the record's text.
fn fields_of(table: &Table, row: &Row, text: Option<&str>) -> Map<String, Value> {
    table
        .columns
        .iter()
        .filter(|column| Some(column.name.as_str()) != text)
        .filter_map(|column| Some((column.field.clone(), row.get(&column.name)?.clone())))
        .collect()
}

fn str_of<'a>(row: &'a Row, column: &str) -> Option<&'a str> {
    row.get(column).and_then(Value::as_str)
}

/// Names every record, parent first. Siblings are named in the order they were made: the first with a name keeps it, and
/// the later ones get their key added. What isn't in the tree under the root is an error.
fn name_and_order(mut nodes: Vec<Node>, index: &HashMap<String, usize>) -> Result<Records, GraphError> {
    let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
    for (at, node) in nodes.iter().enumerate().skip(1) {
        let parent = node.record.parent.clone().unwrap_or_default();
        let owner = index.get(&parent).ok_or_else(|| GraphError::ParentMissing {
            id: node.record.id.clone(),
            parent,
        })?;
        children.entry(*owner).or_default().push(at);
    }
    let mut ordered = Vec::with_capacity(nodes.len());
    let mut pending = vec![0];
    while let Some(at) = pending.pop() {
        let mut kept = children.remove(&at).unwrap_or_default();
        kept.sort_by(|a, b| {
            (!nodes[*a].fixed, nodes[*a].created_at, &nodes[*a].record.id).cmp(&(
                !nodes[*b].fixed,
                nodes[*b].created_at,
                &nodes[*b].record.id,
            ))
        });
        let mut used = HashSet::new();
        if at != 0 {
            used.insert(key(&nodes[at].record.name));
        }
        if nodes[at].on == On::Heap {
            used.insert(key(DOCUMENTS));
        }
        for child in &kept {
            let node = &mut nodes[*child];
            let name = if node.fixed {
                sanitize(&node.title)
            } else {
                let plain = sanitize(&node.title);
                if used.contains(&key(&plain)) {
                    with_suffix(&node.title, &node.suffix)
                } else {
                    plain
                }
            };
            if !used.insert(key(&name)) && !node.fixed {
                return Err(GraphError::NameClash {
                    parent: nodes[at].record.id.clone(),
                    name,
                });
            }
            node.record.name = name;
        }
        ordered.push(at);
        // Stacked so that the first child is taken first.
        pending.extend(kept.into_iter().rev());
    }
    let mut slots: Vec<Option<Node>> = nodes.into_iter().map(Some).collect();
    Ok(ordered
        .into_iter()
        .filter_map(|at| slots[at].take())
        .map(|node| node.record)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    fn node(id: &str, parent: &str, title: &str, suffix: &str, created_at: i64) -> Node {
        Node {
            record: Record {
                id: id.to_owned(),
                parent: Some(parent.to_owned()),
                name: String::new(),
                kind: Some("upheap_note".to_owned()),
                fields: Map::new(),
                text: None,
                blob: None,
                path: String::new(),
            },
            on: On::Item,
            title: title.to_owned(),
            suffix: suffix.to_owned(),
            fixed: false,
            created_at,
        }
    }

    fn named(nodes: Vec<Node>) -> Vec<(String, String)> {
        let index = nodes
            .iter()
            .enumerate()
            .map(|(at, node)| (node.record.id.clone(), at))
            .collect();
        name_and_order(nodes, &index)
            .map(|records| records.into_iter().map(|record| (record.id, record.name)).collect())
            .unwrap_or_default()
    }

    fn root() -> Node {
        let mut root = node("", "", "", "", 0);
        root.record.parent = None;
        root.on = On::Root;
        root.fixed = true;
        root
    }

    #[gtest]
    fn the_second_of_two_titles_gets_its_key_added() {
        let names = named(vec![
            root(),
            node("b", "", "Same title", "K-2", 2),
            node("a", "", "Same title", "K-1", 1),
            node("c", "", "SAME title", "K-3", 3),
        ]);

        expect_that!(
            names,
            elements_are![
                eq(&("".to_owned(), "".to_owned())),
                eq(&("a".to_owned(), "Same title".to_owned())),
                eq(&("b".to_owned(), "Same title (K-2)".to_owned())),
                eq(&("c".to_owned(), "SAME title (K-3)".to_owned())),
            ]
        );
    }

    #[gtest]
    fn a_child_never_takes_its_parents_name() {
        let mut heap = node("h", "", "Inbox", "inbox", 1);
        heap.on = On::Heap;
        let names = named(vec![
            root(),
            heap,
            node("i", "h", "inbox", "K-1", 2),
            node("d", "h", "Documents", "K-2", 3),
        ]);

        expect_that!(
            names.iter().map(|(_, name)| name.as_str()).collect::<Vec<_>>(),
            elements_are![eq(&""), eq(&"Inbox"), eq(&"inbox (K-1)"), eq(&"Documents (K-2)")]
        );
    }
}
