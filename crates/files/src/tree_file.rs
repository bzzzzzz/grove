//! Writing a folder's `.tree.toml` (files-design.md, "Declarations").
//!
//! A file that isn't there is written in the canonical form. One that is there is a schema people comment, so it is
//! edited in place: the difference between the canonical form of what it declared and of what it declares now is
//! applied to the parsed file, key by key, and what the difference doesn't name stays byte for byte.

use crate::render::{entry, json_inline, key_text};
use crate::update::edit_array;
use indexmap::IndexMap;
use toml_edit::{Array, ArrayOfTables, DocumentMut, Item, Table, TableLike, Value};
use typed_graph_core::{BlobTypes, ChildTypes, Declarations, FieldDecl, FieldValue, MatchRule, SourceKind, TypeDecl};

/// Why a file can't be updated.
#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("not valid TOML: {}", .0.message())]
    Invalid(#[source] toml_edit::TomlError),
    #[error("rules.match has an entry that can't be read, so its entries can't be matched by position")]
    MatchLeftOut,
}

/// The canonical form of declarations: keys in the order of the model, names in the order stored, `[type.X]` each
/// followed by its fields, and each field or source kind one inline table on a line.
pub fn render(declarations: &Declarations) -> Result<DocumentMut, toml_edit::TomlError> {
    let mut blocks: Vec<String> = Vec::new();
    for import in &declarations.imports {
        let mut block = "[[imports]]\n".to_owned();
        if let Some(entries) = import.as_object() {
            for (key, value) in entries {
                block.push_str(&format!("{} = {}\n", key_text(key), json_inline(value)));
            }
        }
        blocks.push(block);
    }
    if let Some(rules) = &declarations.rules {
        blocks.extend(rules.children.as_ref().map(rules_block));
        blocks.extend(rules.match_rules.iter().map(match_block));
    }
    if !declarations.fields.is_empty() {
        blocks.push(fields_block("fields", &declarations.fields));
    }
    for (name, decl) in &declarations.types {
        let header = format!("type.{}", key_text(name));
        blocks.push(type_block(&header, decl));
        if !decl.fields.is_empty() {
            blocks.push(fields_block(&format!("{header}.fields"), &decl.fields));
        }
    }
    if !declarations.source_kinds.is_empty() {
        blocks.push(source_kinds_block(&declarations.source_kinds));
    }
    let text = blocks.join("\n");
    text.parse()
}

/// The file's text with the change from `old` to `new` made in it. `old` is what the text declares. The parts reading
/// leaves out stay, so the result may hold something even when `new` is empty.
pub fn update(text: &str, old: &Declarations, new: &Declarations) -> Result<String, UpdateError> {
    let old_form = render(old).map_err(UpdateError::Invalid)?;
    let new_form = render(new).map_err(UpdateError::Invalid)?;
    let context = Context {
        old_rules: old.rules.as_ref().map_or(&[], |rules| rules.match_rules.as_slice()),
        new_rules: new.rules.as_ref().map_or(&[], |rules| rules.match_rules.as_slice()),
    };
    let mut edited = Ok(());
    let updated = edit_text(text, |document| {
        if context.old_rules != context.new_rules && match_entries(document) != context.old_rules.len() {
            edited = Err(UpdateError::MatchLeftOut);
            return;
        }
        let target = document.as_table_mut();
        edited = apply(
            Level::Root,
            old_form.as_table(),
            new_form.as_table(),
            target,
            false,
            &context,
        );
    })
    .map_err(UpdateError::Invalid)?;
    edited.map(|()| updated)
}

/// A TOML text with an edit made in it.
pub(crate) fn edit_text(text: &str, edit: impl FnOnce(&mut DocumentMut)) -> Result<String, toml_edit::TomlError> {
    // The parser gives the file's opening comment to what comes first, and it would go with that.
    let (opening, rest) = text.split_at(opening_length(text));
    let mut document: DocumentMut = rest.parse()?;
    edit(&mut document);
    let line_end = if opening.is_empty() || opening.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    let updated = format!("{opening}{line_end}{}", document.to_string().trim_start_matches('\n'));
    // The parser turns every line end into LF.
    Ok(if text.contains("\r\n") {
        updated.replace("\r\n", "\n").replace('\n', "\r\n")
    } else {
        updated
    })
}

/// The length of what a file opens with: its first comments and blank lines, up to the last blank one, or all of them
/// when nothing follows. A comment right above a table or a key is that one's.
fn opening_length(text: &str) -> usize {
    let mut read = 0;
    let mut opening = 0;
    for line in text.split_inclusive('\n') {
        let content = line.trim();
        if !content.is_empty() && !content.starts_with('#') {
            return opening;
        }
        read += line.len();
        if content.is_empty() {
            opening = read;
        }
    }
    read
}

/// How many entries the file's `rules.match` has. Entries are told apart by position, so one that reading left out
/// can't be told from the rest.
fn match_entries(document: &DocumentMut) -> usize {
    match document.get("rules").and_then(|rules| rules.get("match")) {
        None => 0,
        Some(Item::ArrayOfTables(tables)) => tables.len(),
        Some(Item::Value(Value::Array(items))) => items.len(),
        // Not a list, so it was left out whole.
        Some(_) => usize::MAX,
    }
}

/// Whether two declarations are the same, field order and all.
pub fn is_same(a: &Declarations, b: &Declarations) -> bool {
    serde_json::to_string(a).ok() == serde_json::to_string(b).ok()
}

fn rules_block(children: &ChildTypes) -> String {
    let mut block = "[rules]\n".to_owned();
    entry(&mut block, "children", &children_value(children), false);
    block
}

fn match_block(rule: &MatchRule) -> String {
    let mut block = "[[rules.match]]\n".to_owned();
    entry(&mut block, "pattern", &text(&rule.pattern), false);
    if let Some(media) = &rule.media {
        entry(&mut block, "media", &texts(media), false);
    }
    entry(&mut block, "type", &text(&rule.r#type), false);
    block
}

fn type_block(header: &str, decl: &TypeDecl) -> String {
    let mut block = format!("[{header}]\n");
    if let Some(description) = &decl.description {
        entry(&mut block, "description", &text(description), false);
    }
    if let Some(content) = &decl.content {
        let content = serde_json::to_value(content).ok();
        if let Some(content) = content.as_ref().and_then(serde_json::Value::as_str) {
            entry(&mut block, "content", &text(content), false);
        }
    }
    if let Some(media) = &decl.media {
        entry(&mut block, "media", &texts(media), false);
    }
    if !decl.complete.is_empty() {
        entry(&mut block, "complete", &texts(&decl.complete), false);
    }
    if let Some(under) = &decl.under {
        entry(&mut block, "under", &texts(under), false);
    }
    if let Some(children) = &decl.children {
        entry(&mut block, "children", &children_value(children), false);
    }
    if let Some(order) = &decl.order {
        entry(&mut block, "order", &text(order), false);
    }
    if let Some(unchangeable) = decl.unchangeable {
        entry(&mut block, "unchangeable", &FieldValue::Boolean(unchangeable), false);
    }
    block
}

fn fields_block(header: &str, fields: &IndexMap<String, FieldDecl>) -> String {
    let mut block = format!("[{header}]\n");
    for (name, decl) in fields {
        entry(&mut block, name, &field_value(decl), false);
    }
    block
}

fn source_kinds_block(kinds: &IndexMap<String, SourceKind>) -> String {
    let mut block = "[source_kinds]\n".to_owned();
    for (name, kind) in kinds {
        let description = FieldValue::Group(IndexMap::from([("description".to_owned(), text(&kind.description))]));
        entry(&mut block, name, &description, false);
    }
    block
}

fn text(value: &str) -> FieldValue {
    FieldValue::Text(value.to_owned())
}

fn texts(values: &[String]) -> FieldValue {
    FieldValue::Many(values.iter().map(|value| text(value)).collect())
}

fn children_value(children: &ChildTypes) -> FieldValue {
    match children {
        ChildTypes::Name(name) => text(name),
        ChildTypes::ByShape(shape) => {
            let mut entries = IndexMap::new();
            if let Some(container) = &shape.container {
                entries.insert("container".to_owned(), text(container));
            }
            match &shape.blob {
                Some(BlobTypes::Name(name)) => {
                    entries.insert("blob".to_owned(), text(name));
                }
                Some(BlobTypes::ByMedia(by_media)) => {
                    let by_media = by_media
                        .iter()
                        .map(|(media, name)| (media.clone(), text(name)))
                        .collect();
                    entries.insert("blob".to_owned(), FieldValue::Group(by_media));
                }
                None => {}
            }
            FieldValue::Group(entries)
        }
    }
}

/// A field as the inline table it is written as.
fn field_value(decl: &FieldDecl) -> FieldValue {
    let kind = serde_json::to_value(decl.kind).ok();
    let mut entries = IndexMap::new();
    entries.insert(
        "kind".to_owned(),
        text(kind.as_ref().and_then(serde_json::Value::as_str).unwrap_or_default()),
    );
    if let Some(description) = &decl.description {
        entries.insert("description".to_owned(), text(description));
    }
    for (key, set) in [("many", decl.many), ("ordered", decl.ordered)] {
        if set {
            entries.insert(key.to_owned(), FieldValue::Boolean(true));
        }
    }
    if let Some(default) = &decl.default {
        entries.insert("default".to_owned(), default.clone());
    }
    if let Some(choices) = &decl.choices {
        entries.insert("choices".to_owned(), texts(choices));
    }
    if let Some(to) = &decl.to {
        entries.insert("to".to_owned(), texts(to));
    }
    if let Some(inverse) = &decl.inverse {
        entries.insert("inverse".to_owned(), text(inverse));
    }
    if decl.applies_below {
        entries.insert("applies_below".to_owned(), FieldValue::Boolean(true));
    }
    if decl.internal {
        entries.insert("internal".to_owned(), FieldValue::Boolean(true));
    }
    if !decl.fields.is_empty() {
        let fields = decl
            .fields
            .iter()
            .map(|(name, field)| (name.clone(), field_value(field)));
        entries.insert("fields".to_owned(), FieldValue::Group(fields.collect()));
    }
    FieldValue::Group(entries)
}

/// What a table of the file holds, which says what its keys are.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    Root,
    Rules,
    /// A table whose keys are names the person chose, each holding a `Child`.
    Names(Child),
    Type,
    /// The fields of a type, a group or the declarations, in an order that matters.
    Fields,
    Field,
    /// The types children get, by shape.
    Children,
    /// The types blobs get, by media type.
    Blob,
    /// A value that is replaced whole when it differs.
    Leaf,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Child {
    Type,
    SourceKind,
}

impl Level {
    fn child(self, key: &str) -> Level {
        match (self, key) {
            (Level::Root, "rules") => Level::Rules,
            (Level::Root, "type") => Level::Names(Child::Type),
            (Level::Root, "source_kinds") => Level::Names(Child::SourceKind),
            (Level::Root, "fields") | (Level::Type | Level::Field, "fields") => Level::Fields,
            (Level::Names(Child::Type), _) => Level::Type,
            (Level::Fields, _) => Level::Field,
            (Level::Type | Level::Rules, "children") => Level::Children,
            (Level::Children, "blob") => Level::Blob,
            _ => Level::Leaf,
        }
    }
}

struct Context<'a> {
    old_rules: &'a [MatchRule],
    new_rules: &'a [MatchRule],
}

/// Makes the difference between two canonical tables in the file's table.
fn apply(
    level: Level,
    old: &dyn TableLike,
    new: &dyn TableLike,
    target: &mut dyn TableLike,
    inline: bool,
    context: &Context,
) -> Result<(), UpdateError> {
    let gone: Vec<String> = old
        .iter()
        .map(|(key, _)| key.to_owned())
        .filter(|key| !new.contains_key(key))
        .collect();
    for key in gone {
        let child = level.child(&key);
        if matches!(child, Level::Rules | Level::Names(_) | Level::Fields)
            && let Some(old_like) = old.get(&key).and_then(Item::as_table_like)
            && let Some(inner) = target.get_mut(&key).and_then(Item::as_table_like_mut)
        {
            // Only what was read goes: an entry that reading left out is something a person wrote.
            apply(child, old_like, &Table::new(), inner, false, context)?;
            if !inner.is_empty() {
                continue;
            }
        }
        target.remove(&key);
    }
    for (key, new_item) in new.iter() {
        let Some(old_item) = old.get(key) else {
            if level == Level::Fields && !inline && target.iter().any(|(_, item)| item.is_table()) {
                // TOML has the lines of a table before its sub-tables, so a line would put the new field first.
                put(target, key, &as_header(new_item), inline);
            } else {
                put(target, key, new_item, inline);
            }
            continue;
        };
        if level == Level::Rules && key == "match" {
            rebuild_match(new_item, target, context);
            continue;
        }
        // Imports only ever go; one kept is the one that was.
        if level == Level::Root && key == "imports" {
            continue;
        }
        let child = level.child(key);
        let recurse = child != Level::Leaf
            && !(child == Level::Fields && order_changed(old_item, new_item))
            && old_item.as_table_like().is_some()
            && new_item.as_table_like().is_some();
        let inner = target.get_mut(key).filter(|_| recurse);
        if let Some(inner) = inner {
            let is_inline = matches!(inner, Item::Value(_));
            if let (Some(old_like), Some(new_like), Some(inner_like)) = (
                old_item.as_table_like(),
                new_item.as_table_like(),
                inner.as_table_like_mut(),
            ) {
                apply(child, old_like, new_like, inner_like, is_inline, context)?;
                // A type with nothing in it is still declared, and an empty table is printed only as one of its own.
                match inner {
                    Item::Table(table) if table.is_empty() => {
                        table.set_implicit(false);
                        table.set_dotted(false);
                    }
                    Item::Value(Value::InlineTable(table)) if table.is_empty() => table.set_dotted(false),
                    _ => {}
                }
                continue;
            }
        }
        if item_text(old_item) != item_text(new_item) {
            if let (Some(Item::Value(Value::Array(held))), Some(old), Some(new)) =
                (target.get(key), old_item.as_array(), new_item.as_array())
                && let Some(edited) = edit_array(held, old, new)
            {
                put(target, key, &Item::Value(edited), inline);
                continue;
            }
            put(target, key, new_item, inline);
        }
    }
    Ok(())
}

fn item_text(item: &Item) -> String {
    match item {
        Item::Value(value) => value.to_string().trim().to_owned(),
        Item::Table(table) => {
            let mut text = String::new();
            for (key, item) in table.iter() {
                text.push_str(&format!("{key}={};", item_text(item)));
            }
            text
        }
        Item::ArrayOfTables(tables) => tables
            .iter()
            .map(|table| item_text(&Item::Table(table.clone())))
            .collect::<Vec<_>>()
            .join("|"),
        Item::None => String::new(),
    }
}

/// Whether the fields that stay changed their relative order, or a new one isn't last.
fn order_changed(old: &Item, new: &Item) -> bool {
    let (Some(old), Some(new)) = (old.as_table_like(), new.as_table_like()) else {
        return false;
    };
    let old_keys: Vec<&str> = old.iter().map(|(key, _)| key).collect();
    let new_keys: Vec<&str> = new.iter().map(|(key, _)| key).collect();
    let kept: Vec<&str> = new_keys.iter().copied().filter(|key| old.contains_key(key)).collect();
    let was: Vec<&str> = old_keys.iter().copied().filter(|key| new.contains_key(key)).collect();
    let kept_first = new_keys.iter().take(kept.len()).all(|key| old.contains_key(key));
    kept != was || !kept_first
}

/// An inline table as a table with a header of its own.
fn as_header(item: &Item) -> Item {
    match item.clone().into_table() {
        Ok(mut table) => {
            table.set_implicit(false);
            Item::Table(table)
        }
        Err(item) => item,
    }
}

/// Puts an item in the target, in place of what is there under the key, which keeps its comments.
pub(crate) fn put(target: &mut dyn TableLike, key: &str, item: &Item, inline: bool) {
    let mut item = item.clone();
    clear_positions(&mut item);
    if inline && let Ok(mut value) = item.clone().into_value() {
        value.decor_mut().clear();
        item = Item::Value(value);
    }
    match (target.get(key), &mut item) {
        (Some(Item::Value(old)), Item::Value(new)) => *new.decor_mut() = old.decor().clone(),
        (Some(Item::Table(old)), Item::Table(new)) => *new.decor_mut() = old.decor().clone(),
        (None, Item::Table(table)) => keep_blank_line(table),
        // The last value of an inline table has the space before the closing brace.
        (None, Item::Value(new)) => new.decor_mut().clear(),
        _ => {}
    }
    // The key stays as it is, with the comment above it; only what it holds is replaced.
    if let Some(held) = target.get_mut(key) {
        *held = item;
        return;
    }
    if inline {
        close_up_last(target);
    }
    target.insert(key, item);
}

/// The last entry of an inline table that is to have another after it no longer stands before the closing brace.
pub(crate) fn close_up_last(target: &mut dyn TableLike) {
    let last = target.iter().last().map(|(key, _)| key.to_owned());
    let Some(Item::Value(value)) = last.and_then(|key| target.get_mut(&key).map(|item| &mut *item)) else {
        return;
    };
    let padded = value.decor().suffix().and_then(|suffix| suffix.as_str()) == Some(" ");
    if padded {
        value.decor_mut().set_suffix("");
    }
}

fn keep_blank_line(table: &mut Table) {
    let has_prefix = table
        .decor()
        .prefix()
        .and_then(|prefix| prefix.as_str())
        .is_some_and(|prefix| !prefix.is_empty());
    if !has_prefix && !table.is_implicit() {
        table.decor_mut().set_prefix("\n");
    }
}

/// A table put in another file has no place in it, so that it is printed where it was put.
fn clear_positions(item: &mut Item) {
    match item {
        Item::Table(table) => clear_table(table),
        Item::ArrayOfTables(tables) => tables.iter_mut().for_each(clear_table),
        Item::Value(_) | Item::None => {}
    }
}

pub(crate) fn clear_table(table: &mut Table) {
    table.set_position(None);
    for (_, item) in table.iter_mut() {
        clear_positions(item);
    }
}

/// The rules in the new order: a rule whose content is the same keeps its entry, comments and all; the others are
/// written new.
fn rebuild_match(new: &Item, target: &mut dyn TableLike, context: &Context) {
    if context.old_rules == context.new_rules {
        return;
    }
    let Some(held) = target.get_mut("match") else {
        return;
    };
    let (mut entries, as_array_of_tables) = match held {
        Item::ArrayOfTables(tables) => (tables.iter().cloned().map(Item::Table).collect::<Vec<_>>(), true),
        Item::Value(Value::Array(items)) => (
            items.iter().map(|value| Item::Value(value.clone())).collect::<Vec<_>>(),
            false,
        ),
        _ => return,
    };
    let Item::ArrayOfTables(written) = new else {
        return;
    };
    let mut used = vec![false; entries.len()];
    let mut rebuilt: Vec<Item> = Vec::new();
    for (rule, fresh) in context.new_rules.iter().zip(written.iter()) {
        let same = (0..entries.len()).find(|&at| !used[at] && context.old_rules[at] == *rule);
        match same {
            Some(at) => {
                used[at] = true;
                rebuilt.push(std::mem::take(&mut entries[at]));
            }
            None => {
                let mut item = Item::Table(fresh.clone());
                if let Item::Table(table) = &mut item {
                    keep_blank_line(table);
                }
                rebuilt.push(item);
            }
        }
    }
    if rebuilt.is_empty() {
        target.remove("match");
        return;
    }
    if as_array_of_tables {
        let mut tables = ArrayOfTables::new();
        for mut item in rebuilt {
            clear_positions(&mut item);
            if let Item::Table(table) = item {
                tables.push(table);
            }
        }
        target.insert("match", Item::ArrayOfTables(tables));
    } else {
        let mut items = Array::new();
        for item in rebuilt {
            if let Ok(mut value) = item.into_value() {
                value.decor_mut().clear();
                items.push_formatted(value);
            }
        }
        target.insert("match", Item::Value(Value::Array(items)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;
    use typed_graph_core::{ByShape, FieldKind, Rules};

    fn read(text: &str) -> Declarations {
        let table: toml::Table = toml::from_str(text).unwrap_or_default();
        crate::declarations::read(&table).declarations
    }

    fn fixture() -> Declarations {
        let mut declarations = Declarations {
            rules: Some(Rules {
                children: Some(ChildTypes::Name("purchase".into())),
                match_rules: vec![
                    MatchRule {
                        pattern: "a/*".into(),
                        media: None,
                        r#type: "note".into(),
                    },
                    MatchRule {
                        pattern: "b/**".into(),
                        media: Some(vec!["text/markdown".into(), "image/*".into()]),
                        r#type: "purchase".into(),
                    },
                ],
            }),
            ..Default::default()
        };
        let quotes = FieldDecl {
            to: Some(vec!["passage".into()]),
            many: true,
            ..FieldDecl::of_kind(FieldKind::Link)
        };
        let signed = FieldDecl {
            internal: true,
            ..FieldDecl::of_kind(FieldKind::Date)
        };
        let purchase = TypeDecl {
            content: None,
            complete: vec!["signed".into(), "parties".into()],
            under: Some(vec![]),
            children: Some(ChildTypes::ByShape(ByShape {
                container: Some("note".into()),
                blob: Some(BlobTypes::ByMedia(IndexMap::from([(
                    "text/*".to_owned(),
                    "note".to_owned(),
                )]))),
            })),
            fields: IndexMap::from([("signed".to_owned(), signed), ("quotes".to_owned(), quotes)]),
            ..Default::default()
        };
        declarations.types.insert("purchase".into(), purchase);
        declarations.types.insert("note".into(), TypeDecl::default());
        declarations.source_kinds.insert(
            "web".into(),
            SourceKind {
                description: "a \"page\"".into(),
            },
        );
        declarations
    }

    #[gtest]
    fn a_full_declaration_is_written_canonically_and_reads_back_the_same() -> Result<()> {
        let declarations = fixture();

        let text = render(&declarations).or_fail()?.to_string();

        expect_eq!(
            text,
            "[rules]\nchildren = \"purchase\"\n\n[[rules.match]]\npattern = \"a/*\"\ntype = \"note\"\n\n\
             [[rules.match]]\npattern = \"b/**\"\nmedia = [\n    \"text/markdown\",\n    \"image/*\",\n]\n\
             type = \"purchase\"\n\n[type.purchase]\ncomplete = [\n    \"signed\",\n    \"parties\",\n]\n\
             under = []\nchildren = { container = \"note\", blob = { \"text/*\" = \"note\" } }\n\n\
             [type.purchase.fields]\nsigned = { kind = \"date\", internal = true }\n\
             quotes = { kind = \"link\", many = true, to = [\"passage\"] }\n\n[type.note]\n\n\
             [source_kinds]\nweb = { description = \"a \\\"page\\\"\" }\n"
        );
        expect_that!(is_same(&read(&text), &declarations), eq(true));
        Ok(())
    }

    fn edited(text: &str, change: impl FnOnce(&mut Declarations)) -> String {
        let old = read(text);
        let mut new = old.clone();
        change(&mut new);
        update(text, &old, &new).unwrap_or_else(|e| format!("error: {e}"))
    }

    const HAND_WRITTEN: &str = "# schema\n[type.note] # a note\ncontent = \"blob\" # kept\nunknown = 1\n\n\
        [type.note.fields.due]\n# when\nkind = \"date\"\n\n[type.other]\nunder = [\"note\"]\n\n\
        [type.inline]\nfields = { a = { kind = \"text\" } }\n";

    #[gtest]
    fn an_edit_keeps_comments_layout_and_unknown_keys() {
        let updated = edited(HAND_WRITTEN, |declarations| {
            if let Some(note) = declarations.types.get_mut("note") {
                note.description = Some("x".into());
                note.fields.insert("size".into(), FieldDecl::of_kind(FieldKind::Number));
                note.content = None;
            }
            declarations.types.shift_remove("other");
        });

        expect_eq!(
            updated,
            "# schema\n[type.note] # a note\nunknown = 1\ndescription = \"x\"\n\n\
             [type.note.fields.due]\n# when\nkind = \"date\"\n\n[type.note.fields.size]\nkind = \"number\"\n\n\
             [type.inline]\nfields = { a = { kind = \"text\" } }\n"
        );
    }

    #[gtest]
    fn a_value_put_in_an_inline_table_is_inline() {
        let updated = edited(HAND_WRITTEN, |declarations| {
            if let Some(inline) = declarations.types.get_mut("inline") {
                inline.fields.insert("b".into(), FieldDecl::of_kind(FieldKind::Number));
                inline.fields.insert("c".into(), FieldDecl::of_kind(FieldKind::Date));
            }
        });

        expect_that!(
            updated,
            contains_substring(
                "fields = { a = { kind = \"text\" }, b = { kind = \"number\" }, c = { kind = \"date\" } }"
            )
        );
    }

    #[gtest]
    fn fields_that_change_order_are_written_anew() {
        let text = "[type.t.fields]\n# one\na = { kind = \"text\" }\nb = { kind = \"date\" }\n";
        let swapped = edited(text, |declarations| {
            if let Some(t) = declarations.types.get_mut("t") {
                t.fields.move_index(1, 0);
            }
        });
        let added_last = edited(text, |declarations| {
            if let Some(t) = declarations.types.get_mut("t") {
                t.fields.insert("c".into(), FieldDecl::of_kind(FieldKind::Number));
            }
        });

        expect_eq!(
            swapped,
            "[type.t.fields]\nb = { kind = \"date\" }\na = { kind = \"text\" }\n"
        );
        expect_eq!(
            added_last,
            "[type.t.fields]\n# one\na = { kind = \"text\" }\nb = { kind = \"date\" }\nc = { kind = \"number\" }\n"
        );
    }

    #[gtest]
    fn clearing_a_table_keeps_the_entries_reading_left_out() {
        let text = "[fields]\na = { kind = \"text\" }\nb = { kind = \"txet\" } # a typo\n";

        let updated = edited(text, |declarations| declarations.fields.clear());

        expect_eq!(updated, "[fields]\nb = { kind = \"txet\" } # a typo\n");
    }

    #[gtest]
    fn a_type_left_empty_is_still_declared() {
        for text in [
            "[type.t.fields]\na = { kind = \"date\" }\n",
            "[type.t.fields.a]\nkind = \"date\"\n",
            "type.t.description = \"x\"\n",
            "[type]\nt.description = \"x\"\n",
            "type = { t.description = \"x\", u = {} }\n",
            "[type]\nt = { description = \"x\" }\n",
        ] {
            let updated = edited(text, |declarations| {
                declarations.types.insert("t".into(), TypeDecl::default());
            });

            expect_eq!(read(&updated).types.contains_key("t"), true, "{text} became {updated}");
        }
    }

    #[gtest]
    fn the_opening_comment_stays_when_the_first_table_goes() {
        let text = "# The schema.\n\n# the fields\n[fields]\na = { kind = \"text\" }\n\n# a type\n[type.t]\n";

        let updated = edited(text, |declarations| declarations.fields.clear());

        expect_eq!(updated, "# The schema.\n\n# a type\n[type.t]\n");
    }

    #[gtest]
    fn a_child_type_is_changed_in_place() {
        let text = "[type.t]\n\n# kids\n[type.t.children]\ncontainer = \"t\" # c\n";

        let updated = edited(text, |declarations| {
            if let Some(t) = declarations.types.get_mut("t") {
                t.children = Some(ChildTypes::ByShape(ByShape {
                    container: Some("t".into()),
                    blob: Some(BlobTypes::Name("t".into())),
                }));
            }
        });

        expect_eq!(
            updated,
            "[type.t]\n\n# kids\n[type.t.children]\ncontainer = \"t\" # c\nblob = \"t\"\n"
        );
    }

    #[gtest]
    fn line_ends_stay_as_they_are() {
        let updated = edited("# one\r\n[type.t]\r\n", |declarations| {
            declarations.types.insert("u".into(), TypeDecl::default());
        });

        expect_eq!(updated, "# one\r\n[type.t]\r\n\r\n[type.u]\r\n");
    }

    #[gtest]
    fn a_changed_value_keeps_the_comment_after_it() {
        let text = "[type.t]\n# why\ndescription = \"a\" # note\n";

        let updated = edited(text, |declarations| {
            if let Some(t) = declarations.types.get_mut("t") {
                t.description = Some("b".into());
            }
        });

        expect_eq!(updated, "[type.t]\n# why\ndescription = \"b\" # note\n");
    }

    const WITH_RULES: &str = "[rules]\nchildren = \"a\"\n\n[[rules.match]]\n# first\npattern = \"1/*\"\ntype = \"a\"\n\n\
        [[rules.match]]\n# second\npattern = \"2/*\"\nunknown = true\ntype = \"b\"\n\n[type.a]\n\n[type.b]\n";

    fn rule(pattern: &str, type_name: &str) -> MatchRule {
        MatchRule {
            pattern: pattern.into(),
            media: None,
            r#type: type_name.into(),
        }
    }

    #[gtest]
    fn match_rules_are_rebuilt_reusing_entries_with_their_comments() {
        fn rules(declarations: &mut Declarations) -> Option<&mut Vec<MatchRule>> {
            declarations.rules.as_mut().map(|rules| &mut rules.match_rules)
        }
        let reordered = edited(WITH_RULES, |d| {
            if let Some(list) = rules(d) {
                list.reverse();
            }
        });
        let added = edited(WITH_RULES, |d| {
            if let Some(list) = rules(d) {
                list.insert(1, rule("3/*", "a"));
            }
        });
        let removed = edited(WITH_RULES, |d| {
            if let Some(list) = rules(d) {
                list.remove(0);
            }
        });

        expect_eq!(
            reordered,
            "[rules]\nchildren = \"a\"\n\n[[rules.match]]\n# second\npattern = \"2/*\"\nunknown = true\ntype = \"b\"\n\n\
             [[rules.match]]\n# first\npattern = \"1/*\"\ntype = \"a\"\n\n[type.a]\n\n[type.b]\n"
        );
        expect_eq!(
            added,
            "[rules]\nchildren = \"a\"\n\n[[rules.match]]\n# first\npattern = \"1/*\"\ntype = \"a\"\n\n\
             [[rules.match]]\npattern = \"3/*\"\ntype = \"a\"\n\n\
             [[rules.match]]\n# second\npattern = \"2/*\"\nunknown = true\ntype = \"b\"\n\n[type.a]\n\n[type.b]\n"
        );
        expect_eq!(
            removed,
            "[rules]\nchildren = \"a\"\n\n[[rules.match]]\n# second\npattern = \"2/*\"\nunknown = true\ntype = \"b\"\n\n\
             [type.a]\n\n[type.b]\n"
        );
    }

    #[gtest]
    fn an_entry_reading_leaves_out_stops_a_change_to_match() {
        let text = "[[rules.match]]\npattern = \"1/*\"\ntype = \"a\"\n\n[[rules.match]]\npattern = \"2/*\"\n";

        let updated = edited(text, |declarations| {
            if let Some(rules) = declarations.rules.as_mut() {
                rules.match_rules.push(rule("3/*", "a"));
            }
        });
        let other = edited(&format!("{text}\n[type.t]\n"), |declarations| {
            declarations.types.clear();
        });

        expect_that!(
            updated,
            starts_with("error: rules.match has an entry that can't be read")
        );
        expect_eq!(other, text);
    }
}
