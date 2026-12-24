//! Reading stored values against the declarations that hold at a record.

use crate::decl::{FieldDecl, FieldKind, SourceKind};
use crate::input::FieldValue;
use crate::key::key_of;
use crate::scope::Declared;
use crate::view::Problem;
use indexmap::IndexMap;
use serde_json::{Map, Value, json};

/// The keys reserved as field names: the built-in parts of a record, and the other keys a record view has.
pub const RESERVED_KEYS: [&str; 22] = [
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

/// Whether a name is a reserved one, compared by key as a link and a query would read it.
pub fn is_reserved(name: &str) -> bool {
    RESERVED_KEYS.contains(&key_of(name).as_str())
}

/// The inverse of `replaces`, by which a replaced record shows what replaced it.
pub const REPLACED_BY: &str = "replaced by";

/// Reads values against declarations, noting what is invalid or unknown.
pub struct Reader<'a> {
    pub source_kinds: &'a IndexMap<String, Declared<SourceKind>>,
    pub problems: Vec<Problem>,
}

impl Reader<'_> {
    /// The plain value of a valid one, and `None` for a value invalid for its declaration. A group's entries that
    /// are invalid or unknown stay in the group in their kept form, with a problem of their own.
    pub fn read(&mut self, decl: &FieldDecl, value: &FieldValue, field: &str) -> Option<Value> {
        if !decl.many {
            return self.read_one(decl, value, field);
        }
        let FieldValue::Many(items) = value else {
            return None;
        };
        items
            .iter()
            .map(|item| self.read_one(decl, item, field))
            .collect::<Option<Vec<_>>>()
            .map(Value::Array)
    }

    fn read_one(&mut self, decl: &FieldDecl, value: &FieldValue, field: &str) -> Option<Value> {
        match (decl.kind, value) {
            (FieldKind::Text | FieldKind::Url, FieldValue::Text(_)) => Some(value.to_plain()),
            (FieldKind::Choice, FieldValue::Text(text)) => {
                decl.choices.as_ref()?.contains(text).then(|| value.to_plain())
            }
            (FieldKind::Number, FieldValue::Number(_))
            | (FieldKind::Boolean, FieldValue::Boolean(_))
            | (FieldKind::Date, FieldValue::Date(_))
            | (FieldKind::Datetime, FieldValue::Datetime(_)) => Some(value.to_plain()),
            (FieldKind::Link, _) => link(value),
            (FieldKind::Source, _) => self.source(value, field),
            (FieldKind::Group, FieldValue::Group(entries)) => Some(self.group(decl, entries, field)),
            _ => None,
        }
    }

    fn group(&mut self, decl: &FieldDecl, entries: &IndexMap<String, FieldValue>, field: &str) -> Value {
        let mut object = Map::new();
        for (name, value) in entries {
            let path = format!("{field}.{name}");
            let plain = match decl.fields.get(name) {
                Some(entry_decl) => self.read(entry_decl, value, &path).or_else(|| {
                    self.problems
                        .push(Problem::warning("invalid_value", format!("{path} is invalid")).on_field(&path));
                    None
                }),
                None if decl.open => Some(value.to_plain()),
                None => {
                    self.problems
                        .push(Problem::warning("unknown_field", format!("{path} is not declared")).on_field(&path));
                    None
                }
            };
            object.insert(name.clone(), plain.unwrap_or_else(|| kept(value)));
        }
        Value::Object(object)
    }

    /// A source: a group with `at` and `kind`, and optional `what` and `when`.
    fn source(&mut self, value: &FieldValue, field: &str) -> Option<Value> {
        let FieldValue::Group(entries) = value else {
            return None;
        };
        let object = text_entries(entries, &["at", "kind"], &["what", "when"])?;
        let kind = object.get("kind").and_then(Value::as_str)?;
        if !self.source_kinds.contains_key(kind) {
            let message = format!("the source kind {kind:?} is declared nowhere above");
            self.problems
                .push(Problem::warning("unknown_source_kind", message).on_field(field));
        }
        Some(Value::Object(object))
    }
}

/// The kept form of a value, as JSON.
pub fn kept(value: &FieldValue) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// A link: a path or `id:<id>` as text, or a group with `to` or `name`, and optional `note` and `graph`.
pub fn link(value: &FieldValue) -> Option<Value> {
    let entries = match value {
        FieldValue::Text(text) => return Some(json!({"to": path_or_id(text)})),
        FieldValue::Group(entries) => entries,
        _ => return None,
    };
    let object = text_entries(entries, &[], &["to", "name", "note", "graph"])?;
    let target = match (
        object.get("to").and_then(Value::as_str),
        object.get("name").and_then(Value::as_str),
    ) {
        (Some(to), None) => path_or_id(to),
        (None, Some(name)) => json!({"name": name}),
        _ => return None,
    };
    let to = match object.get("graph") {
        Some(graph) => json!({"graph": graph, "ref": target}),
        None => target,
    };
    let mut link = Map::new();
    link.insert("to".to_owned(), to);
    if let Some(note) = object.get("note") {
        link.insert("note".to_owned(), note.clone());
    }
    Some(Value::Object(link))
}

fn path_or_id(text: &str) -> Value {
    match text.strip_prefix("id:") {
        Some(id) => json!({"id": id}),
        None => json!({"path": text}),
    }
}

/// A group of text entries, with every required key and no key beyond the required and optional ones.
fn text_entries(
    entries: &IndexMap<String, FieldValue>,
    required: &[&str],
    optional: &[&str],
) -> Option<Map<String, Value>> {
    if !required.iter().all(|key| entries.contains_key(*key)) {
        return None;
    }
    let mut object = Map::new();
    for (key, value) in entries {
        if !required.contains(&key.as_str()) && !optional.contains(&key.as_str()) {
            return None;
        }
        let FieldValue::Text(text) = value else {
            return None;
        };
        object.insert(key.clone(), Value::from(text.as_str()));
    }
    Some(object)
}

/// What a stored link names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkTarget {
    Path(String),
    Id(String),
    Name(String),
    /// A record of another graph, which isn't resolved.
    Graph,
}

/// A link a record stores, as read from a valid value.
#[derive(Debug, Clone)]
pub struct StoredLink {
    /// The field it is in; a group's entry as `group.entry`.
    pub field: String,
    pub target: LinkTarget,
    pub note: Option<String>,
    /// The types its field lets it point to.
    pub to: Option<Vec<String>>,
    /// The name the target shows the link by.
    pub inverse: Option<String>,
}

/// The links in the plain value of a field: the field's own if it is a link, and those of a group's link entries.
pub fn collect_links(decl: &FieldDecl, plain: &Value, field: &str, out: &mut Vec<StoredLink>) {
    match (decl.many, plain) {
        (true, Value::Array(items)) => items.iter().for_each(|item| collect_one(decl, item, field, out)),
        (true, _) => {}
        (false, _) => collect_one(decl, plain, field, out),
    }
}

fn collect_one(decl: &FieldDecl, plain: &Value, field: &str, out: &mut Vec<StoredLink>) {
    match (decl.kind, plain) {
        (FieldKind::Link, _) => out.extend(plain_link(plain, field, decl.to.clone(), decl.inverse.clone())),
        (FieldKind::Group, Value::Object(entries)) => {
            for (name, value) in entries {
                if let Some(entry_decl) = decl.fields.get(name) {
                    collect_links(entry_decl, value, &format!("{field}.{name}"), out);
                }
            }
        }
        _ => {}
    }
}

/// A link from its plain form, `{"to": <Ref>, "note"?}`.
pub fn plain_link(plain: &Value, field: &str, to: Option<Vec<String>>, inverse: Option<String>) -> Option<StoredLink> {
    let target = plain.get("to")?;
    let text = |key: &str| target.get(key).and_then(Value::as_str).map(str::to_owned);
    let target = if target.get("graph").is_some() {
        LinkTarget::Graph
    } else if let Some(path) = text("path") {
        LinkTarget::Path(path)
    } else if let Some(id) = text("id") {
        LinkTarget::Id(id)
    } else {
        LinkTarget::Name(text("name")?)
    };
    let note = plain.get("note").and_then(Value::as_str).map(str::to_owned);
    Some(StoredLink {
        field: field.to_owned(),
        target,
        note,
        to,
        inverse,
    })
}
