//! The graph's records turned back into rows, and the database filled with them.

use std::collections::{BTreeMap, HashSet};

use std::path::PathBuf;

use domain::document::split_blocks;
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, Statement, TransactionTrait};
use serde_json::{Map, Number, Value};

use crate::mirror::{BLOCKS, OLD_TEAM, OLD_TEAM_MEMBERS, OLD_TEAM_TAGS, On, PARTS, tables};
use crate::records::{ROOT, Record, read};
use crate::schema::{Column, Kind, Row, Table, describe};
use crate::{GraphError, Grove};

/// Empties the mirrored tables and fills them from the graph, in one transaction, so it also works on a database that
/// is in use. What isn't mirrored (sign-ins, tokens, who is in a team, the audit log and the rest) is left as it is,
/// except the rows that point at a mirrored row the graph no longer has: they are deleted, with the rows that then
/// point at them, so the transaction commits.
pub async fn import(grove: &Grove, db: &DatabaseConnection) -> Result<(), GraphError> {
    let reading = grove.clone();
    let records = tokio::task::spawn_blocking(move || read(&reading)).await??;
    let described = describe_all(db).await?;
    let rows = without_gone_runs(unlayout(&records, &described)?);
    // An image's bytes go from its file into its row, and are held for no longer than that.
    let files: BTreeMap<&str, PathBuf> = records
        .iter()
        .filter_map(|record| {
            let blob = record.blob.as_ref()?;
            let file = match blob.extension.as_str() {
                "" => grove.root().join(&record.path),
                extension => grove.root().join(format!("{}.{extension}", record.path)),
            };
            Some((record.id.as_str(), file))
        })
        .collect();

    let txn = db.begin().await?;
    // Rows point at each other in a circle (a heap at the item that became it, an item at its heap), so a row's
    // parents are checked once all of them are in.
    txn.execute_unprepared("PRAGMA defer_foreign_keys = ON").await?;
    for table in tables() {
        txn.execute_unprepared(&format!("DELETE FROM \"{table}\"")).await?;
    }
    for (table, row) in &rows {
        let bytes = match (
            row.get("id").and_then(Value::as_str),
            blob_column(&described[table], row),
        ) {
            (Some(id), Some(column)) => match files.get(id) {
                Some(file) => {
                    let read = std::fs::read(file).map_err(|source| GraphError::File {
                        path: file.clone(),
                        source,
                    })?;
                    Some((column, read))
                }
                None => None,
            },
            _ => None,
        };
        insert(&txn, &described[table], row, bytes).await?;
    }
    restore_membership(&txn).await?;
    let dropped = drop_dangling(&txn).await?;
    txn.commit().await?;
    tracing::info!(
        rows = rows.len(),
        records = records.len(),
        dropped,
        "database rebuilt from the graph"
    );
    Ok(())
}

/// `rows` without what points at a run that isn't there. A run goes with its item, which may be deleted in the graph,
/// while what it made elsewhere stays: an item or a comment then no longer says which run made it, and a suggestion,
/// which is a run's alone, goes too.
fn without_gone_runs(mut rows: Vec<(String, Row)>) -> Vec<(String, Row)> {
    let runs: HashSet<Value> = rows
        .iter()
        .filter(|(table, _)| table == "item_runs")
        .filter_map(|(_, row)| row.get("id").cloned())
        .collect();
    rows.retain_mut(|(table, row)| {
        for column in ["run_id", "created_run_id", "edited_run_id"] {
            if row.get(column).is_some_and(|run| !run.is_null() && !runs.contains(run)) {
                if table == "heap_suggestions" {
                    return false;
                }
                row.remove(column);
            }
        }
        true
    });
    rows
}

/// The graph doesn't carry who is in a team: with one person in the database, every team that has no member is theirs.
async fn restore_membership(txn: &impl ConnectionTrait) -> Result<(), GraphError> {
    txn.execute_unprepared(
        "INSERT INTO team_members (team_id, user_id, joined_at) \
         SELECT t.id, u.id, t.created_at FROM teams t JOIN users u \
         WHERE (SELECT COUNT(*) FROM users) = 1 \
           AND NOT EXISTS (SELECT 1 FROM team_members m WHERE m.team_id = t.id)",
    )
    .await?;
    Ok(())
}

/// Deletes the rows of tables that aren't mirrored whose foreign keys lead nowhere, found as the database finds them,
/// until there are none: a row deleted may be what another points at. Returns how many. A mirrored table's row that
/// leads nowhere is left, and the commit refuses it.
async fn drop_dangling(txn: &impl ConnectionTrait) -> Result<usize, GraphError> {
    let mirrored = tables();
    let mut dropped = 0;
    loop {
        let violations = txn
            .query_all_raw(Statement::from_string(DbBackend::Sqlite, "PRAGMA foreign_key_check"))
            .await?;
        let mut orphans = Vec::new();
        for violation in violations {
            let table: String = violation.try_get("", "table")?;
            if !mirrored.contains(&table.as_str()) {
                orphans.push((table, violation.try_get::<i64>("", "rowid")?));
            }
        }
        if orphans.is_empty() {
            return Ok(dropped);
        }
        for (table, rowid) in &orphans {
            txn.execute_unprepared(&format!("DELETE FROM \"{table}\" WHERE rowid = {rowid}"))
                .await?;
        }
        dropped += orphans.len();
    }
}

pub(crate) async fn describe_all(db: &DatabaseConnection) -> Result<BTreeMap<String, Table>, GraphError> {
    let mut described = BTreeMap::new();
    for name in tables() {
        described.insert(name.to_owned(), describe(db, name).await?);
    }
    Ok(described)
}

/// The blob column `row` lacks, which its record's file holds.
fn blob_column<'a>(table: &'a Table, row: &Row) -> Option<&'a str> {
    table
        .columns
        .iter()
        .find(|column| column.kind == Kind::Blob && !row.contains_key(&column.name))
        .map(|column| column.name.as_str())
}

/// Inserts `row`, and `bytes` into the blob column it names.
async fn insert(
    db: &impl ConnectionTrait,
    table: &Table,
    row: &Row,
    bytes: Option<(&str, Vec<u8>)>,
) -> Result<(), GraphError> {
    let columns: Vec<&Column> = table
        .columns
        .iter()
        .filter(|column| row.contains_key(&column.name) || bytes.as_ref().is_some_and(|(name, _)| *name == column.name))
        .collect();
    let names = columns
        .iter()
        .map(|column| format!("\"{}\"", column.name))
        .collect::<Vec<_>>()
        .join(", ");
    let marks = vec!["?"; columns.len()].join(", ");
    let values = columns
        .iter()
        .map(|column| match &bytes {
            Some((name, bytes)) if *name == column.name => bytes.clone().into(),
            _ => bind(&row[&column.name], column.kind),
        })
        .collect::<Vec<sea_orm::Value>>();
    let sql = format!("INSERT INTO \"{}\" ({names}) VALUES ({marks})", table.name);
    db.execute_raw(Statement::from_sql_and_values(DbBackend::Sqlite, sql, values))
        .await?;
    Ok(())
}

/// A value already checked against its column's kind, bound as that kind.
fn bind(value: &Value, kind: Kind) -> sea_orm::Value {
    match (kind, value) {
        (Kind::Integer, Value::Number(number)) => number.as_i64().into(),
        (Kind::Real, Value::Number(number)) => number.as_f64().into(),
        (Kind::Text, Value::String(text)) => text.clone().into(),
        (Kind::Boolean, Value::Bool(flag)) => (*flag).into(),
        _ => sea_orm::Value::Int(None),
    }
}

/// The rows the records say, by table: a record is a row, a group's entry is a row of its own table, and a version
/// has the blocks of its text.
pub(crate) fn unlayout(records: &[Record], tables: &BTreeMap<String, Table>) -> Result<Vec<(String, Row)>, GraphError> {
    let mut rows = Vec::new();
    for record in records {
        if record.kind.as_deref() == Some(OLD_TEAM) {
            let mut team = record.fields.clone();
            team.remove(OLD_TEAM_MEMBERS);
            team.remove(OLD_TEAM_TAGS);
            rows.push(("teams".to_owned(), row_of(record, &tables["teams"], &team, None)?));
            for tag in entries(record, OLD_TEAM_TAGS)? {
                rows.push(("tags".to_owned(), row_of(record, &tables["tags"], tag, None)?));
            }
            continue;
        }
        let on = match (&record.kind, record.id.as_str()) {
            (None, ROOT) => On::Root,
            // A folder with no row.
            (None, _) => continue,
            (Some(kind), _) => On::of_type(kind).ok_or_else(|| GraphError::UnknownType {
                path: record.path.clone(),
                kind: kind.clone(),
            })?,
        };
        for part in PARTS.iter().filter(|part| part.on == on) {
            let table = &tables[part.table];
            match part.group {
                Some(field) => {
                    for entry in entries(record, field)? {
                        rows.push((part.table.to_owned(), row_of(record, table, entry, None)?));
                    }
                }
                None => {
                    let own: Map<String, Value> = record
                        .fields
                        .iter()
                        .filter(|(field, _)| !PARTS.iter().any(|group| group.on == on && group.group == Some(field)))
                        .map(|(field, value)| (field.clone(), value.clone()))
                        .collect();
                    let text = part.text.zip(record.text.as_deref());
                    let row = row_of(record, table, &own, text)?;
                    rows.push((part.table.to_owned(), row));
                }
            }
        }
        if on == On::Version {
            rows.extend(blocks_of(record)?);
        }
    }
    Ok(rows)
}

fn entries<'a>(record: &'a Record, field: &str) -> Result<Vec<&'a Map<String, Value>>, GraphError> {
    let bad = || GraphError::BadField {
        path: record.path.clone(),
        field: field.to_owned(),
        expected: "list of groups",
    };
    match record.fields.get(field) {
        None => Ok(Vec::new()),
        Some(Value::Array(entries)) => entries.iter().map(|entry| entry.as_object().ok_or_else(bad)).collect(),
        Some(_) => Err(bad()),
    }
}

/// A row from `fields`, each in the column its name says, and the record's `text` in its column: left out, so NULL,
/// when it is empty and the column may be NULL.
fn row_of(
    record: &Record,
    table: &Table,
    fields: &Map<String, Value>,
    text: Option<(&str, &str)>,
) -> Result<Row, GraphError> {
    let mut row = Row::new();
    for (field, value) in fields {
        let column = table.column_of_field(field).ok_or_else(|| GraphError::UnknownField {
            path: record.path.clone(),
            table: table.name.clone(),
            field: field.clone(),
        })?;
        let value = typed(column.kind, value).ok_or_else(|| GraphError::BadField {
            path: record.path.clone(),
            field: field.clone(),
            expected: "value of the column's kind",
        })?;
        row.insert(column.name.clone(), value);
    }
    if let Some((name, text)) = text
        && let Some(column) = table.column(name)
        && !(text.is_empty() && column.nullable)
    {
        row.insert(name.to_owned(), Value::from(text));
    }
    Ok(row)
}

/// `value` as a column of `kind` holds it, if it can: a whole number may be written as a float, and a float column's
/// number may be written as a whole one.
fn typed(kind: Kind, value: &Value) -> Option<Value> {
    match (kind, value) {
        (Kind::Integer, Value::Number(number)) => number
            .as_i64()
            .or_else(|| {
                number
                    .as_f64()
                    .filter(|float| float.fract() == 0.0)
                    .map(|float| float as i64)
            })
            .map(Value::from),
        (Kind::Real, Value::Number(number)) => number.as_f64().and_then(Number::from_f64).map(Value::Number),
        (Kind::Text, Value::String(_)) | (Kind::Boolean, Value::Bool(_)) => Some(value.clone()),
        _ => None,
    }
}

/// The rows of `document_blocks` for a version: derived from its text, as the service does when it publishes it.
fn blocks_of(record: &Record) -> Result<Vec<(String, Row)>, GraphError> {
    let id = record
        .fields
        .get("upheap_id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let blocks = split_blocks(record.text.as_deref().unwrap_or_default()).map_err(|source| GraphError::Blocks {
        id: id.to_owned(),
        source,
    })?;
    Ok(blocks
        .into_iter()
        .map(|block| {
            let mut row = Row::new();
            row.insert("version_id".to_owned(), Value::from(id));
            row.insert("place".to_owned(), Value::from(block.place));
            row.insert("kind".to_owned(), Value::from(block.kind.code()));
            row.insert("start_offset".to_owned(), Value::from(block.start));
            row.insert("end_offset".to_owned(), Value::from(block.end));
            row.insert("key".to_owned(), Value::from(block.key.as_str()));
            (BLOCKS.to_owned(), row)
        })
        .collect())
}
