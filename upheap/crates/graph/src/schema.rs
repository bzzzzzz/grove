//! The columns of the mirrored tables, read from the database itself so that a migration's new column is mirrored
//! without code, and the rows in them.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, Statement};
use serde_json::{Map, Number, Value};

use crate::GraphError;

/// A row's values by column name; a NULL is left out.
pub type Row = Map<String, Value>;

/// The model's reserved field names (model-spec.md, Declarations): a column called one is written under the same name
/// with `upheap_` before it.
const RESERVED: &[&str] = &[
    "name",
    "key",
    "path",
    "title",
    "type",
    "id",
    "aliases",
    "parent",
    "children",
    "related",
    "replaces",
    "replaced_by",
    "origin",
    "sources",
    "content",
    "media",
    "extension",
    "declares",
    "trait",
    "view",
    "mount",
    "settings",
];

/// The field that holds a column, which is named as the column unless the model reserves the name. The model won't take
/// a UUID as a record's own `id` either, so the id of a row is the field `upheap_id`.
pub(crate) fn field_name(column: &str) -> String {
    if RESERVED.contains(&column) {
        format!("upheap_{column}")
    } else {
        column.to_owned()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Integer,
    Real,
    Text,
    Boolean,
    /// Bytes, which a row holds as standard base64 text. A blob column is a record's content, never a field.
    Blob,
}

impl Kind {
    /// The kind of field a column of this kind is declared as.
    pub(crate) fn declared(self) -> &'static str {
        match self {
            Kind::Integer | Kind::Real => "number",
            Kind::Text => "text",
            Kind::Boolean => "boolean",
            Kind::Blob => "blob",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Column {
    pub name: String,
    pub field: String,
    pub kind: Kind,
    pub nullable: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Table {
    pub name: String,
    pub columns: Vec<Column>,
    /// The primary key's columns, in order, which the rows are read in.
    pub key: Vec<String>,
}

impl Table {
    pub(crate) fn column(&self, name: &str) -> Option<&Column> {
        self.columns.iter().find(|column| column.name == name)
    }

    pub(crate) fn column_of_field(&self, field: &str) -> Option<&Column> {
        self.columns.iter().find(|column| column.field == field)
    }
}

/// The columns of `table`, from `PRAGMA table_info`.
pub(crate) async fn describe(db: &DatabaseConnection, table: &str) -> Result<Table, GraphError> {
    let rows = db
        .query_all_raw(Statement::from_string(
            DbBackend::Sqlite,
            format!("PRAGMA table_info(\"{table}\")"),
        ))
        .await?;
    let mut columns = Vec::new();
    let mut key = Vec::new();
    for row in rows {
        let name: String = row.try_get("", "name")?;
        let declared: String = row.try_get("", "type")?;
        let not_null: i64 = row.try_get("", "notnull")?;
        let position: i64 = row.try_get("", "pk")?;
        let kind = kind_of(&declared).ok_or_else(|| GraphError::ColumnType {
            table: table.to_owned(),
            column: name.clone(),
            declared,
        })?;
        if position > 0 {
            key.push((position, name.clone()));
        }
        columns.push(Column {
            field: field_name(&name),
            name,
            kind,
            nullable: not_null == 0,
        });
    }
    key.sort();
    Ok(Table {
        name: table.to_owned(),
        columns,
        key: key.into_iter().map(|(_, name)| name).collect(),
    })
}

fn kind_of(declared: &str) -> Option<Kind> {
    let declared = declared.to_ascii_uppercase();
    let has = |part: &str| declared.contains(part);
    if has("BLOB") {
        Some(Kind::Blob)
    } else if has("BOOL") {
        Some(Kind::Boolean)
    } else if has("INT") {
        Some(Kind::Integer)
    } else if has("CHAR") || has("TEXT") || has("CLOB") {
        Some(Kind::Text)
    } else if has("REAL") || has("FLOA") || has("DOUB") {
        Some(Kind::Real)
    } else {
        None
    }
}

/// Every row of `table`, in primary key order. A blob column is read only with `blobs`: the mirror's own reads leave
/// the bytes in the database, and a row then lacks them.
pub(crate) async fn select(db: &DatabaseConnection, table: &Table, blobs: bool) -> Result<Vec<Row>, GraphError> {
    let wanted: Vec<&Column> = table
        .columns
        .iter()
        .filter(|column| blobs || column.kind != Kind::Blob)
        .collect();
    let list = wanted
        .iter()
        .map(|column| format!("\"{}\"", column.name))
        .collect::<Vec<_>>()
        .join(", ");
    let order = table
        .key
        .iter()
        .map(|column| format!("\"{column}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let found = db
        .query_all_raw(Statement::from_string(
            DbBackend::Sqlite,
            format!("SELECT {list} FROM \"{}\" ORDER BY {order}", table.name),
        ))
        .await?;
    let mut rows = Vec::with_capacity(found.len());
    for found in found {
        let mut row = Row::new();
        for column in &wanted {
            let name = column.name.as_str();
            let value = match column.kind {
                Kind::Integer => found.try_get::<Option<i64>>("", name)?.map(Value::from),
                Kind::Real => found
                    .try_get::<Option<f64>>("", name)?
                    .and_then(Number::from_f64)
                    .map(Value::Number),
                Kind::Text => found.try_get::<Option<String>>("", name)?.map(Value::from),
                Kind::Boolean => found.try_get::<Option<bool>>("", name)?.map(Value::from),
                Kind::Blob => found
                    .try_get::<Option<Vec<u8>>>("", name)?
                    .map(|bytes| Value::from(STANDARD.encode(bytes))),
            };
            if let Some(value) = value {
                row.insert(name.to_owned(), value);
            }
        }
        rows.push(row);
    }
    Ok(rows)
}
