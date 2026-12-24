//! What a storage hands to the core: one [`RecordInput`] per record.

use crate::decl::Declarations;
use crate::view::Problem;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

/// A blob's description: its media type and extension, and the size and hash derived from its bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlobInfo {
    pub media_type: String,
    /// Without the dot; empty for none.
    pub extension: String,
    /// In bytes.
    pub size: u64,
    /// `sha256:` and the digest in lowercase hex.
    pub hash: String,
}

/// A number as TOML wrote it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Number {
    Integer(i64),
    Float(f64),
}

/// A field's value in its kept form: the kind it was stored as, with the value as JSON.
///
/// Dates and times are the strings TOML writes. Serialised, a value is `{"kept": "<kind>", "value": ...}`, with
/// arrays and tables holding kept values in turn.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kept", content = "value", rename_all = "camelCase")]
pub enum FieldValue {
    Text(String),
    Number(Number),
    Boolean(bool),
    Date(String),
    Datetime(String),
    LocalDatetime(String),
    Time(String),
    Many(Vec<FieldValue>),
    Group(IndexMap<String, FieldValue>),
}

impl FieldValue {
    /// The value as plain JSON, with no kind: dates and times are their strings.
    pub fn to_plain(&self) -> Value {
        match self {
            FieldValue::Text(text) | FieldValue::Date(text) | FieldValue::Datetime(text) => Value::from(text.as_str()),
            FieldValue::LocalDatetime(text) | FieldValue::Time(text) => Value::from(text.as_str()),
            FieldValue::Number(Number::Integer(number)) => Value::from(*number),
            FieldValue::Number(Number::Float(number)) => Value::from(*number),
            FieldValue::Boolean(flag) => Value::Bool(*flag),
            FieldValue::Many(items) => Value::Array(items.iter().map(FieldValue::to_plain).collect()),
            FieldValue::Group(entries) => Value::Object(
                entries
                    .iter()
                    .map(|(key, value)| (key.clone(), value.to_plain()))
                    .collect(),
            ),
        }
    }
}

/// Who wrote a record or a part of it: a kind of writer, not a name (that is `author`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Writer {
    Person,
    Agent,
    /// Brought in from outside the graph by a tool. Read, never written by `apply`.
    Import,
}

/// The stored `origin` of a record: who created it, and the parts an agent wrote that no person has written or
/// confirmed since, as field paths, or `content`, `type`, `title`, `aliases`, `sources`, `related`, `replaces`,
/// `parent`.
///
/// A set, so what is stored in another order reads sorted. A storage keeps one with no `by` and nothing
/// unconfirmed out, and the core leaves it out of what it serialises.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Origin {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<Writer>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub unconfirmed: BTreeSet<String>,
}

impl Origin {
    pub fn is_empty(&self) -> bool {
        self.by.is_none() && self.unconfirmed.is_empty()
    }

    /// Lists a part as unconfirmed; whether it wasn't listed. What is below it is left as it is.
    pub(crate) fn add(&mut self, part: &str) -> bool {
        self.unconfirmed.insert(part.to_owned())
    }

    /// Takes a part and what is below it by path out of the list (`declares.types` takes out
    /// `declares.types.agreement.title`); whether anything was listed.
    pub(crate) fn clear(&mut self, part: &str) -> bool {
        let below = format!("{part}.");
        let before = self.unconfirmed.len();
        self.unconfirmed
            .retain(|held| held != part && !held.starts_with(&below));
        self.unconfirmed.len() != before
    }
}

fn has_no_origin(origin: &Option<Origin>) -> bool {
    origin.as_ref().is_none_or(Origin::is_empty)
}

/// One record as a storage found it.
///
/// A built-in key with the wrong shape (a non-string `id`, say) is not in the built-in parts: the storage keeps it
/// in `fields` as found, and the core reports it.
///
/// Serialised, a record is its stored parts: what a revision hashes. The home, which is a place in a list, the
/// text, which the blob's hash stands for, and what is only of the storage are left out.
#[derive(Debug, Clone, Default, Serialize)]
pub struct RecordInput {
    /// The index of the home parent in the list the graph is loaded from, which must come before this record;
    /// `None` for the root.
    #[serde(skip)]
    pub home: Option<usize>,
    pub name: String,
    /// `None` for a container.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blob: Option<BlobInfo>,
    /// The text of a `text/*` blob, for a markdown blob after any front matter; `None` for other blobs and for text
    /// that isn't UTF-8.
    #[serde(skip)]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<String>>,
    /// The raw elements of the array; the core reads each as a source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sources: Option<Vec<FieldValue>>,
    /// The raw elements of the array; the core reads each as a link.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub related: Option<Vec<FieldValue>>,
    /// The raw elements of the array; the core reads each as a link to a record this one replaces.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaces: Option<Vec<FieldValue>>,
    #[serde(skip_serializing_if = "has_no_origin")]
    pub origin: Option<Origin>,
    /// The stored secondary parents, raw; the core reads each as a link.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<Vec<FieldValue>>,
    /// In file order.
    pub fields: IndexMap<String, FieldValue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declares: Option<Declarations>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#trait: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mount: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<Value>,
    /// Whether the storage keeps it in a folder of its own even with no record below it. Its text's relative links are
    /// read from there.
    #[serde(skip)]
    pub own_folder: bool,
    /// The problems the storage found, such as `files.metadata_twice`.
    #[serde(skip)]
    pub problems: Vec<Problem>,
}

/// `sha256:` and the digest of the bytes in lowercase hex.
pub(crate) fn digest(bytes: &[u8]) -> String {
    let hex: String = Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect();
    format!("sha256:{hex}")
}
