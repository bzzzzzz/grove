//! A folder's `.tree.toml`: its disk form, and what it is converted into for the core.
//!
//! The disk form is snake_case with `type` for `types`, and match rules as an array of tables. It is read part by
//! part: a part that doesn't fit is reported and left out, and the rest of the file still holds. So is a key the
//! format doesn't have.

use crate::metadata::{field_value, json};
use indexmap::IndexMap;
use toml::{Table, Value};
use typed_graph_core::{
    BlobTypes, ByShape, ChildTypes, Content, Declarations, FieldDecl, FieldKind, MatchRule, Rules, SourceKind, TypeDecl,
};

/// What was read, and a message for each part that was left out.
pub struct Read {
    pub declarations: Declarations,
    pub left_out: Vec<String>,
}

/// Reads a `.tree.toml` that is valid TOML. It is read from the parsed text, so that a date written as a field's
/// default stays a date.
pub fn read(table: &Table) -> Read {
    let mut reader = Reader { left_out: Vec::new() };
    let declarations = reader.declarations(table);
    Read {
        declarations,
        left_out: reader.left_out,
    }
}

struct Reader {
    left_out: Vec<String>,
}

impl Reader {
    fn left_out(&mut self, part: &str, why: &str) {
        self.left_out.push(format!("{part}: {why}"));
    }

    /// The table's known keys, each with its place and value; the others are noted.
    fn known_keys<'t>(&mut self, part: &str, table: &'t Table, known: &[&str]) -> Vec<(&'t str, String, &'t Value)> {
        self.unknown_keys(part, table, known);
        table
            .iter()
            .filter(|(key, _)| known.contains(&key.as_str()))
            .map(|(key, value)| (key.as_str(), join(part, key), value))
            .collect()
    }

    fn unknown_keys(&mut self, part: &str, table: &Table, known: &[&str]) {
        for key in table.keys().filter(|key| !known.contains(&key.as_str())) {
            self.left_out(&join(part, key), "an unknown key");
        }
    }

    fn table<'a>(&mut self, part: &str, value: &'a Value) -> Option<&'a Table> {
        let table = value.as_table();
        if table.is_none() {
            self.left_out(part, "not a table");
        }
        table
    }

    fn string(&mut self, part: &str, value: &Value) -> Option<String> {
        let text = value.as_str().map(str::to_owned);
        if text.is_none() {
            self.left_out(part, "not a string");
        }
        text
    }

    fn required_string(&mut self, part: &str, table: &Table, key: &str) -> Option<String> {
        match table.get(key) {
            Some(value) => self.string(&join(part, key), value),
            None => {
                self.left_out(&join(part, key), "missing");
                None
            }
        }
    }

    fn boolean(&mut self, part: &str, value: &Value) -> Option<bool> {
        let flag = value.as_bool();
        if flag.is_none() {
            self.left_out(part, "not a boolean");
        }
        flag
    }

    fn strings(&mut self, part: &str, value: &Value) -> Option<Vec<String>> {
        let list = value
            .as_array()
            .and_then(|items| items.iter().map(|item| item.as_str().map(str::to_owned)).collect());
        if list.is_none() {
            self.left_out(part, "not a list of strings");
        }
        list
    }

    fn declarations(&mut self, table: &Table) -> Declarations {
        self.unknown_keys("", table, &["imports", "type", "fields", "rules", "source_kinds"]);
        let mut declarations = Declarations::default();
        if let Some(value) = table.get("imports") {
            declarations.imports = self.imports(value);
        }
        if let Some(types) = table.get("type").and_then(|value| self.table("type", value)) {
            for (name, value) in types {
                let part = join("type", name);
                if let Some(decl) = self.table(&part, value).map(|table| self.type_decl(&part, table)) {
                    declarations.types.insert(name.clone(), decl);
                }
            }
        }
        if let Some(value) = table.get("fields") {
            declarations.fields = self.fields("fields", value);
        }
        if let Some(value) = table.get("rules") {
            declarations.rules = self.rules(value);
        }
        if let Some(kinds) = table
            .get("source_kinds")
            .and_then(|value| self.table("source_kinds", value))
        {
            for (name, value) in kinds {
                let part = join("source_kinds", name);
                let kind = self.table(&part, value).and_then(|table| {
                    self.unknown_keys(&part, table, &["description"]);
                    self.required_string(&part, table, "description")
                });
                if let Some(description) = kind {
                    declarations
                        .source_kinds
                        .insert(name.clone(), SourceKind { description });
                }
            }
        }
        declarations
    }

    /// Imports are kept as found, and do nothing yet. One needs a `from`.
    fn imports(&mut self, value: &Value) -> Vec<serde_json::Value> {
        let Some(items) = value.as_array() else {
            self.left_out("imports", "not an array of tables");
            return Vec::new();
        };
        let mut imports = Vec::new();
        for (position, item) in items.iter().enumerate() {
            let part = format!("imports[{position}]");
            let Some(table) = self.table(&part, item) else {
                continue;
            };
            self.unknown_keys(&part, table, &["from", "maps"]);
            if table
                .get("from")
                .and_then(|from| self.string(&join(&part, "from"), from))
                .is_some()
            {
                imports.push(json(item));
            }
        }
        imports
    }

    fn type_decl(&mut self, part: &str, table: &Table) -> TypeDecl {
        const KNOWN: [&str; 9] = [
            "description",
            "content",
            "media",
            "fields",
            "complete",
            "under",
            "children",
            "order",
            "unchangeable",
        ];
        let mut decl = TypeDecl::default();
        for (key, here, value) in self.known_keys(part, table, &KNOWN) {
            match key {
                "description" => decl.description = self.string(&here, value),
                "content" => decl.content = self.content(&here, value),
                "media" => decl.media = self.strings(&here, value),
                "fields" => decl.fields = self.fields(&here, value),
                "complete" => decl.complete = self.strings(&here, value).unwrap_or_default(),
                "under" => decl.under = self.strings(&here, value),
                "children" => decl.children = self.children(&here, value),
                "order" => decl.order = self.string(&here, value),
                _ => decl.unchangeable = self.boolean(&here, value),
            }
        }
        decl
    }

    fn content(&mut self, part: &str, value: &Value) -> Option<Content> {
        match value.as_str() {
            Some("blob") => Some(Content::Blob),
            Some("none") => Some(Content::None),
            _ => {
                self.left_out(part, "not \"blob\" or \"none\"");
                None
            }
        }
    }

    /// A type name, or a table of `container` and `blob`, where `blob` is a type name or a table by media type.
    fn children(&mut self, part: &str, value: &Value) -> Option<ChildTypes> {
        if let Some(name) = value.as_str() {
            return Some(ChildTypes::Name(name.to_owned()));
        }
        let table = self.table(part, value)?;
        self.unknown_keys(part, table, &["container", "blob"]);
        let container = table
            .get("container")
            .and_then(|v| self.string(&join(part, "container"), v));
        let blob = table.get("blob").and_then(|v| self.blob_types(&join(part, "blob"), v));
        (container.is_some() || blob.is_some()).then_some(ChildTypes::ByShape(ByShape { container, blob }))
    }

    fn blob_types(&mut self, part: &str, value: &Value) -> Option<BlobTypes> {
        if let Some(name) = value.as_str() {
            return Some(BlobTypes::Name(name.to_owned()));
        }
        let table = self.table(part, value)?;
        let by_media: IndexMap<String, String> = table
            .iter()
            .filter_map(|(media, name)| self.string(&join(part, media), name).map(|name| (media.clone(), name)))
            .collect();
        (!by_media.is_empty()).then_some(BlobTypes::ByMedia(by_media))
    }

    fn fields(&mut self, part: &str, value: &Value) -> IndexMap<String, FieldDecl> {
        let mut fields = IndexMap::new();
        let Some(table) = self.table(part, value) else {
            return fields;
        };
        for (name, value) in table {
            let here = join(part, name);
            if let Some(decl) = self.table(&here, value).and_then(|table| self.field_decl(&here, table)) {
                fields.insert(name.clone(), decl);
            }
        }
        fields
    }

    /// A field with no valid `kind` is left out whole; any other bad part only leaves out that part.
    fn field_decl(&mut self, part: &str, table: &Table) -> Option<FieldDecl> {
        const KNOWN: [&str; 11] = [
            "kind",
            "description",
            "many",
            "ordered",
            "default",
            "choices",
            "to",
            "inverse",
            "applies_below",
            "internal",
            "fields",
        ];
        let known = self.known_keys(part, table, &KNOWN);
        let kind = self.kind(&join(part, "kind"), table.get("kind"))?;
        let mut decl = FieldDecl::of_kind(kind);
        for (key, here, value) in known {
            match key {
                "description" => decl.description = self.string(&here, value),
                "many" => decl.many = self.boolean(&here, value).unwrap_or(false),
                "ordered" => decl.ordered = self.boolean(&here, value).unwrap_or(false),
                "default" => decl.default = Some(field_value(value)),
                "choices" => decl.choices = self.strings(&here, value),
                "to" => decl.to = self.strings(&here, value),
                "inverse" => decl.inverse = self.string(&here, value),
                "applies_below" => decl.applies_below = self.boolean(&here, value).unwrap_or(false),
                "internal" => decl.internal = self.boolean(&here, value).unwrap_or(false),
                "fields" => decl.fields = self.fields(&here, value),
                _ => {}
            }
        }
        Some(decl)
    }

    fn kind(&mut self, part: &str, value: Option<&Value>) -> Option<FieldKind> {
        let kind = match value.and_then(Value::as_str) {
            Some("text") => FieldKind::Text,
            Some("number") => FieldKind::Number,
            Some("boolean") => FieldKind::Boolean,
            Some("date") => FieldKind::Date,
            Some("datetime") => FieldKind::Datetime,
            Some("choice") => FieldKind::Choice,
            Some("url") => FieldKind::Url,
            Some("link") => FieldKind::Link,
            Some("source") => FieldKind::Source,
            Some("group") => FieldKind::Group,
            _ => {
                self.left_out(part, "not a field kind, so the field is left out");
                return None;
            }
        };
        Some(kind)
    }

    fn rules(&mut self, value: &Value) -> Option<Rules> {
        let table = self.table("rules", value)?;
        self.unknown_keys("rules", table, &["children", "match"]);
        let children = table.get("children").and_then(|v| self.children("rules.children", v));
        let mut match_rules = Vec::new();
        if let Some(value) = table.get("match") {
            match value.as_array() {
                Some(items) => {
                    for (position, item) in items.iter().enumerate() {
                        match_rules.extend(self.match_rule(&format!("rules.match[{position}]"), item));
                    }
                }
                None => self.left_out("rules.match", "not an array of tables"),
            }
        }
        Some(Rules { children, match_rules })
    }

    /// A match rule needs a `pattern` and a `type`.
    fn match_rule(&mut self, part: &str, value: &Value) -> Option<MatchRule> {
        let table = self.table(part, value)?;
        self.unknown_keys(part, table, &["pattern", "media", "type"]);
        let pattern = self.required_string(part, table, "pattern");
        let type_name = self.required_string(part, table, "type");
        let media = table.get("media").and_then(|v| self.strings(&join(part, "media"), v));
        Some(MatchRule {
            pattern: pattern?,
            media,
            r#type: type_name?,
        })
    }
}

fn join(part: &str, key: &str) -> String {
    if part.is_empty() {
        key.to_owned()
    } else {
        format!("{part}.{key}")
    }
}
