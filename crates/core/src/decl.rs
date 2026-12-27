//! Declarations: what a folder says holds below it. The files crate converts its disk form into these.

use crate::convert::{convert, infer};
use crate::input::FieldValue;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;

/// Serialised and read back as the specification's canonical JSON, which is what `declares` shows.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct Declarations {
    /// Parsed and kept, and does nothing yet.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub imports: Vec<Value>,
    #[serde(skip_serializing_if = "IndexMap::is_empty")]
    pub types: IndexMap<String, TypeDecl>,
    /// Fields usable by any record below, whatever its type.
    #[serde(skip_serializing_if = "IndexMap::is_empty")]
    pub fields: IndexMap<String, FieldDecl>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rules: Option<Rules>,
    #[serde(skip_serializing_if = "IndexMap::is_empty")]
    pub source_kinds: IndexMap<String, SourceKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Content {
    Blob,
    None,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct TypeDecl {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<Content>,
    /// The media types a blob may have: `type/sub`, `type/*` or `*/*`. Any, when `None`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media: Option<Vec<String>>,
    #[serde(skip_serializing_if = "IndexMap::is_empty")]
    pub fields: IndexMap<String, FieldDecl>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub complete: Vec<String>,
    /// The types it may sit under. Any, when `None`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub under: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub children: Option<ChildTypes>,
    /// Its children are ordered by this field of theirs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unchangeable: Option<bool>,
}

/// The type of the children that name none: one for every shape, or one per shape.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ChildTypes {
    Name(String),
    ByShape(ByShape),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ByShape {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blob: Option<BlobTypes>,
}

/// One type for every blob, or one by media type.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BlobTypes {
    Name(String),
    ByMedia(IndexMap<String, String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldKind {
    Text,
    Number,
    Boolean,
    Date,
    Datetime,
    Choice,
    Url,
    Link,
    Source,
    Group,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", try_from = "RawFieldDecl")]
pub struct FieldDecl {
    pub kind: FieldKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub many: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ordered: bool,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_default")]
    pub default: Option<FieldValue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub choices: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inverse: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub applies_below: bool,
    /// A program keeps the field for itself. What shows a record to a person sets it apart and doesn't offer it for
    /// editing.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub internal: bool,
    #[serde(skip_serializing_if = "IndexMap::is_empty")]
    pub fields: IndexMap<String, FieldDecl>,
    /// A group that takes any entries, with no warning for those it doesn't declare. Only built-in fields set it.
    #[serde(skip)]
    pub open: bool,
}

impl FieldDecl {
    /// A field of a kind with nothing else declared.
    pub fn of_kind(kind: FieldKind) -> FieldDecl {
        FieldDecl {
            kind,
            description: None,
            many: false,
            ordered: false,
            default: None,
            choices: None,
            to: None,
            inverse: None,
            applies_below: false,
            internal: false,
            fields: IndexMap::new(),
            open: false,
        }
    }
}

/// A field as JSON gives it. The `default` is plain there, and is stored by the field's kind once that is known.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawFieldDecl {
    kind: FieldKind,
    description: Option<String>,
    #[serde(default)]
    many: bool,
    #[serde(default)]
    ordered: bool,
    default: Option<Value>,
    choices: Option<Vec<String>>,
    to: Option<Vec<String>>,
    inverse: Option<String>,
    #[serde(default)]
    applies_below: bool,
    #[serde(default)]
    internal: bool,
    #[serde(default)]
    fields: IndexMap<String, FieldDecl>,
}

impl TryFrom<RawFieldDecl> for FieldDecl {
    type Error = String;

    fn try_from(raw: RawFieldDecl) -> Result<FieldDecl, String> {
        let mut decl = FieldDecl {
            description: raw.description,
            many: raw.many,
            ordered: raw.ordered,
            choices: raw.choices,
            to: raw.to,
            inverse: raw.inverse,
            applies_below: raw.applies_below,
            internal: raw.internal,
            fields: raw.fields,
            ..FieldDecl::of_kind(raw.kind)
        };
        // A default that doesn't fit its kind is kept as it is given: what a file holds already may be invalid, and
        // reading the declaration back reports it.
        decl.default = match raw.default {
            Some(json) => Some(
                convert(&decl, &json, "default")
                    .or_else(|_| infer(&json, "default"))
                    .map_err(|e| e.message)?,
            ),
            None => None,
        };
        Ok(decl)
    }
}

fn serialize_default<S: Serializer>(default: &Option<FieldValue>, serializer: S) -> Result<S::Ok, S::Error> {
    match default {
        Some(value) => value.to_plain().serialize(serializer),
        None => serializer.serialize_none(),
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Rules {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub children: Option<ChildTypes>,
    /// In order; the first that matches wins.
    #[serde(rename = "match", skip_serializing_if = "Vec::is_empty")]
    pub match_rules: Vec<MatchRule>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatchRule {
    /// Over paths from the declaring node, compared by key; `*` stays within one level, `**` crosses levels.
    pub pattern: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<Vec<String>>,
    pub r#type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceKind {
    pub description: String,
}
