//! What can go wrong mirroring the database to a graph, and rebuilding it.

use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum GraphError {
    #[error("can't run grove at {}", binary.display())]
    Spawn {
        binary: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// `output` is what `grove` printed, which says what it refused.
    #[error("grove {command} failed ({status}): {output}")]
    Grove {
        command: String,
        status: String,
        output: String,
    },
    #[error("grove printed something that isn't JSON")]
    Json(#[source] serde_json::Error),
    #[error("can't read {}", path.display())]
    File {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error(transparent)]
    Database(#[from] sea_orm::DbErr),
    #[error("column {table}.{column} is declared {declared:?}, which the mirror doesn't map")]
    ColumnType {
        table: String,
        column: String,
        declared: String,
    },
    #[error("image {id} has the content type {content_type:?}, which a document doesn't take")]
    ImageType { id: String, content_type: String },
    /// A blob column the database holds isn't what the mirror encoded it as.
    #[error("{table} row {id} holds bytes the mirror can't read")]
    BlobBytes { table: String, id: String },
    #[error("{table} row {id} belongs to {owner}, which isn't in the database's mirrored rows")]
    Orphan { table: String, id: String, owner: String },
    #[error("the record {path:?} has no `upheap_id`")]
    NoId { path: String },
    #[error("the record {path:?} has the type {kind}, which the mirror doesn't know")]
    UnknownType { path: String, kind: String },
    #[error("the field {field} of {path:?} is no column of {table}")]
    UnknownField { path: String, table: String, field: String },
    #[error("the field {field} of {path:?} isn't a {expected}")]
    BadField {
        path: String,
        field: String,
        expected: &'static str,
    },
    #[error("{name:?} is used twice under {parent:?}, even with its key added")]
    NameClash { parent: String, name: String },
    #[error("the record {id:?} comes before its parent {parent:?}")]
    ParentMissing { id: String, parent: String },
    #[error("the version {id} holds no blocks")]
    Blocks {
        id: String,
        #[source]
        source: domain::ValidationError,
    },
    #[error(transparent)]
    Task(#[from] tokio::task::JoinError),
}
