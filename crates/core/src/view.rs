//! What the commands answer. Absent parts are left out of the JSON.

use crate::decl::{ByShape, Declarations, FieldDecl, MatchRule, SourceKind, TypeDecl};
use crate::input::{BlobInfo, Origin};
use indexmap::IndexMap;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Makes the graph ambiguous.
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub level: Level,
    /// Stable, for tools to branch on.
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RecordRef {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub title: String,
}

impl Problem {
    pub(crate) fn new(level: Level, code: &str, message: String) -> Problem {
        Problem {
            level,
            code: code.to_owned(),
            message,
            field: None,
        }
    }

    pub(crate) fn error(code: &str, message: String) -> Problem {
        Problem::new(Level::Error, code, message)
    }

    pub(crate) fn warning(code: &str, message: String) -> Problem {
        Problem::new(Level::Warning, code, message)
    }

    pub(crate) fn on_field(mut self, field: &str) -> Problem {
        self.field = Some(field.to_owned());
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedType {
    pub name: String,
    /// `named`, `rule`, `parent` or `generic`.
    pub from: &'static str,
    /// The node whose declarations gave the type; none for a generic or built-in type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declared_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordView {
    /// The home first, then the stored secondary parents; empty for the root.
    pub parent: Vec<Value>,
    pub name: String,
    pub key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#type: Option<String>,
    /// The stored title, or the name.
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sources: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub related: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaces: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
    /// Declared fields first, in declaration order, then the rest as found. A valid declared value is plain; any
    /// other is in its kept form.
    pub fields: IndexMap<String, Value>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<BlobInfo>,
    pub path: String,
    pub paths: Vec<String>,
    /// `sha256:` and the digest of the record's stored parts and its home's path, for `revisions` in an `apply`.
    pub revision: String,
    pub resolved: ResolvedType,
    pub children: Vec<RecordRef>,
    /// The declared fields reading their default.
    pub defaulted: Vec<String>,
    // The next two are empty until traits are read.
    pub text_links: Vec<Value>,
    pub inverses: BTreeMap<String, Vec<LinkFrom>>,
    pub from_above: BTreeMap<String, Value>,
    // Empty until traits are read.
    pub traits: BTreeMap<String, Value>,
    /// The fields its type's `complete` asks for and it lacks, then `content` if it lacks its blob.
    pub missing: Vec<String>,
    /// The record's own problems.
    pub problems: Vec<Problem>,
}

/// A link pointing at a record, seen from it.
#[derive(Debug, Clone, Serialize)]
pub struct LinkFrom {
    pub from: RecordRef,
    pub field: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TreeNode {
    pub record: RecordView,
    pub children: Vec<TreeNode>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReportEntry {
    pub record: RecordRef,
    pub problem: Problem,
}

/// The problems of a record and its subtree, in tree order.
#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub problems: Vec<ReportEntry>,
    pub incomplete: Vec<IncompleteEntry>,
}

#[derive(Debug, Clone, Serialize)]
pub struct IncompleteEntry {
    pub record: RecordRef,
    pub missing: Vec<String>,
}

/// What may go under a node, as `describe` answers.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub node: RecordRef,
    /// Every type that holds here, with the node that declares each.
    pub types: IndexMap<String, DeclaredType>,
    /// The fields any record here may have.
    pub fields: IndexMap<String, DeclaredField>,
    pub imports: Vec<Value>,
    pub source_kinds: IndexMap<String, SourceKind>,
    /// The type a new child would get with no type named: by shape, and for a blob by media type.
    pub children: ByShape,
    /// The match rules that hold here, nearest first.
    pub rules: Vec<MatchRule>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeclaredType {
    pub declared_at: String,
    pub r#type: TypeDecl,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeclaredField {
    pub declared_at: String,
    pub field: FieldDecl,
}
