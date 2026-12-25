//! Upheap's database mirrored to a typed graph, and rebuilt from it.
//!
//! The graph is the truth and the database an index of it (docs/dev/work/upheap-design.md says why). The mirror
//! reads the tables generically, from the columns the database says it has, so that a migration's new column is
//! mirrored without code; only where each table goes in the graph is written by hand, in `mirror.rs`.
//!
//! Everything is read and written whole: the database is exported and the graph read each time, and the edits that
//! turn one into the other are worked out between them. A write works out its edits from what the graph held when the
//! database last matched it, not from the graph as it is, so it never undoes a change made to the graph meanwhile. A person's tasks are hundreds of records and that is
//! cheap; thousands would want the changed rows only. An image's bytes are the exception: a record says only an
//! image's type, as it never changes, so images cost only when one is created (its bytes are fetched from the database
//! for that edit) and when the graph is imported (each file is read once, straight into its row).
//!
//! The tables of sign-in, tokens, the audit log and the rest aren't mirrored, and are lost on a rebuild by
//! design. Importing into a database in use keeps them, except the rows that point at a mirrored row the graph no
//! longer has. A row of a mirrored table that points at one of them is a defect: the import is refused for it.
#![forbid(unsafe_code)]

mod error;
mod grove;
mod import;
mod layout;
mod mirror;
mod names;
mod plan;
mod records;
mod schema;

use sea_orm::{ConnectionTrait, DatabaseConnection};
use serde_json::Value;

pub use error::GraphError;
pub use grove::Grove;
pub use import::import;
pub use layout::{export, rows};
pub use names::is_name;
pub use plan::plan;
pub use records::{Blob, Record, Records, read};
pub use schema::Row;

/// Whether `records` are laid out as Grove 0.2.0 did, with the heaps in a folder named after the person. They are read
/// as they are, and the next `write` lays them out as now.
pub fn is_old_layout(records: &Records) -> bool {
    records
        .iter()
        .any(|record| record.kind.as_deref() == Some(mirror::OLD_TEAM))
}

/// Declares the types and fields the mirror writes, if the graph lacks them or they differ.
pub async fn declare(grove: &Grove, db: &DatabaseConnection) -> Result<(), GraphError> {
    let described = import::describe_all(db).await?;
    let (types, fields) = mirror::declarations(&described);
    let grove = grove.clone();
    tokio::task::spawn_blocking(move || {
        let declared = grove.get("")?["declares"].clone();
        let mut edits = Vec::new();
        for (place, wanted) in [("types", types), ("fields", fields)] {
            for (name, declaration) in wanted {
                if declared[place][&name] != declaration {
                    edits.push(serde_json::json!({
                        "set": {"path": ""},
                        "field": format!("declares.{place}.{name}"),
                        "value": declaration,
                    }));
                }
            }
        }
        apply(&grove, &edits)
    })
    .await?
}

/// Writes the database to the graph: declares, works out the edits that turn `base` into the database and applies them to
/// the graph as it is now, none when there are none. Returns how many edits it applied.
///
/// `base` is what the graph held when the database was last made to match it: read, or written. So only what the
/// database changed since is written, and a change made to the graph by someone else in the meantime is left as it is,
/// unless the same record was changed by both, which `grove` refuses if the edits no longer fit it.
pub async fn write(grove: &Grove, db: &DatabaseConnection, base: &Records) -> Result<usize, GraphError> {
    declare(grove, db).await?;
    let want = export(db).await?;
    let mut edits = plan(base, &want)?;
    put_image_bytes(db, &mut edits).await?;
    let grove = grove.clone();
    let applied = tokio::task::spawn_blocking(move || {
        apply(&grove, &edits)?;
        Ok::<_, GraphError>(edits.len())
    })
    .await??;
    tracing::info!(edits = applied, "database written to the graph");
    Ok(applied)
}

/// Puts the bytes of each image `edits` creates into its content, from the database: `plan` leaves them out.
async fn put_image_bytes(db: &DatabaseConnection, edits: &mut [Value]) -> Result<(), GraphError> {
    let table = mirror::IMAGE_TABLE;
    for edit in edits {
        let Some(create) = edit.get_mut("create") else {
            continue;
        };
        if create
            .get("content")
            .is_none_or(|content| content.get("bytes").is_some())
        {
            continue;
        }
        let id = create["fields"]["upheap_id"].as_str().unwrap_or_default().to_owned();
        let found = db
            .query_one_raw(sea_orm::Statement::from_sql_and_values(
                sea_orm::DbBackend::Sqlite,
                format!("SELECT bytes FROM \"{table}\" WHERE id = ?"),
                [id.clone().into()],
            ))
            .await?;
        let bytes: Vec<u8> = match found {
            Some(found) => found.try_get("", "bytes")?,
            None => {
                return Err(GraphError::BlobBytes {
                    table: table.to_owned(),
                    id,
                });
            }
        };
        create["content"]["bytes"] = Value::from(base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            bytes,
        ));
    }
    Ok(())
}

fn apply(grove: &Grove, edits: &[Value]) -> Result<(), GraphError> {
    if edits.is_empty() {
        return Ok(());
    }
    grove.apply(edits)
}
