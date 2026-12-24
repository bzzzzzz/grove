//! Changing a metadata file that is there already (files-design.md, "Writing files").
//!
//! A person may have laid the file out and commented it, so it is edited, not written anew: the difference between the
//! canonical form of what it says and of what it is to say is made in the parsed file, and the rest stays as it is.

use crate::metadata::{apply_table, field_value};
use crate::read::media_type;
use crate::render::{inline, render_metadata};
use crate::tree_file::{clear_table, close_up_last, edit_text, put};
use std::collections::HashMap;
use toml_edit::{Array, ArrayOfTables, Decor, DocumentMut, InlineTable, Item, Key, RawString, Table, TableLike, Value};
use typed_graph_core::{BlobInfo, FieldOrder, RecordInput, Relinked};

/// The text of a record's metadata with what changed since made in it; what it holds that isn't read stays. `None` when
/// it can't be edited so that it says what the record does, and is to be written anew. `relinked` are the links that
/// were rewritten to follow what they lead to, each as it was and as it is now.
pub fn update(
    text: &str,
    record: &RecordInput,
    order: &FieldOrder,
    format: Option<&str>,
    relinked: &Relinked,
) -> Option<String> {
    let new = render_metadata(record, order, format);
    // First, so that a link in a list is found to be the same one. A text that only looks like the link is put back
    // below, as any other difference.
    let followed = if relinked.is_empty() {
        text.to_owned()
    } else {
        edit_text(text, |document| {
            for (key, item) in document.iter_mut() {
                let is_within = |field: &str| field.split('.').next() == Some(key.get());
                for (_, links) in relinked.iter().filter(|(field, _)| is_within(field)) {
                    follow(item, links);
                }
            }
        })
        .ok()?
    };
    let text = followed.as_str();
    let old = canonical(text, record, order, format)?;
    if old == new {
        return Some(followed);
    }
    let (old_form, new_form) = (old.parse::<DocumentMut>().ok()?, new.parse::<DocumentMut>().ok()?);
    let updated = edit_text(text, |document| {
        let left = edit_table(document.as_table_mut(), old_form.as_table(), new_form.as_table());
        if !left.is_empty() {
            let trailing = document.trailing().as_str().unwrap_or_default().to_owned();
            document.set_trailing(left + &trailing);
        }
    })
    .ok()?;
    let says = canonical(&updated, record, order, format)?;
    let is_right = toml::from_str::<toml::Table>(&says).ok()? == toml::from_str::<toml::Table>(&new).ok()?;
    is_right.then_some(updated)
}

/// Writes each link in an item as it is now.
fn follow(item: &mut Item, links: &HashMap<String, String>) {
    match item {
        Item::Value(value) => follow_value(value, links),
        Item::Table(table) => table.iter_mut().for_each(|(_, item)| follow(item, links)),
        Item::ArrayOfTables(tables) => tables
            .iter_mut()
            .flat_map(|table| table.iter_mut())
            .for_each(|(_, item)| follow(item, links)),
        Item::None => {}
    }
}

fn follow_value(value: &mut Value, links: &HashMap<String, String>) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(|item| follow_value(item, links)),
        Value::InlineTable(table) => table.iter_mut().for_each(|(_, value)| follow_value(value, links)),
        _ => {
            if let Some(new) = value.as_str().and_then(|text| links.get(text)) {
                let decor = value.decor().clone();
                *value = Value::from(new.as_str()).decorated("", "");
                *value.decor_mut() = decor;
            }
        }
    }
}

/// What a metadata text says, in the canonical form, as the metadata of this record's blob.
fn canonical(text: &str, record: &RecordInput, order: &FieldOrder, format: Option<&str>) -> Option<String> {
    let mut table: toml::Table = toml::from_str(text).ok()?;
    let extension = record.blob.as_ref().map_or("", |blob| blob.extension.as_str());
    let mut held = RecordInput {
        blob: Some(BlobInfo {
            media_type: media_type(extension, Some(&table)),
            extension: extension.to_owned(),
            size: 0,
            hash: String::new(),
        }),
        ..Default::default()
    };
    if format.is_some() {
        table.remove("format");
    }
    apply_table(&mut held, table);
    Some(render_metadata(&held, order, format))
}

/// Makes the difference between two canonical tables in the file's table. A comment on the lines above something that
/// goes stays, above what comes next; the comments that nothing comes after are returned.
fn edit_table(target: &mut Table, old: &dyn TableLike, new: &dyn TableLike) -> String {
    let names: Vec<String> = target.iter().map(|(name, _)| name.to_owned()).collect();
    let mut entries: Vec<(Key, Item)> = Vec::new();
    let mut carried = String::new();
    for name in names {
        let Some((mut key, mut item)) = target.remove_entry(&name) else {
            continue;
        };
        let change = (old.get(&name), new.get(&name));
        if let (Some(_), None) = change {
            carried.push_str(&comments_above(&key, &item));
            continue;
        }
        prepend(&mut key, &mut item, &std::mem::take(&mut carried));
        if let (Some(old), Some(new)) = change
            && old.to_string().trim() != new.to_string().trim()
        {
            carried = edit_item(&mut key, &mut item, old, new);
        }
        entries.push((key, item));
    }

    let mut after = 0;
    for (name, item) in new.iter() {
        if let Some(at) = entries.iter().position(|(key, _)| key.get() == name) {
            after = at + 1;
            continue;
        }
        entries.insert(after, (Key::new(name), without_decor(item)));
        after += 1;
    }
    for (key, item) in entries {
        target.insert_formatted(&key, item);
    }
    carried
}

/// Changes what a key holds, and returns the comments that are left over.
fn edit_item(key: &mut Key, item: &mut Item, old: &Item, new: &Item) -> String {
    if let (Item::Table(table), Some(old), Some(new)) = (&mut *item, old.as_table_like(), new.as_table_like()) {
        let left = edit_table(table, old, new);
        if table.is_empty() {
            // An empty table is printed only as one of its own.
            table.set_implicit(false);
            table.set_dotted(false);
        }
        return left;
    }
    if let (Item::ArrayOfTables(tables), Some(old), Some(new)) = (&mut *item, old.as_array(), new.as_array())
        && let Some((edited, left)) = edit_tables(tables, old, new)
    {
        *tables = edited;
        return left;
    }
    if let (Item::Value(value), Item::Value(old), Item::Value(new)) = (&mut *item, old, new) {
        edit_value(value, old, new);
        return String::new();
    }
    // A table of its own becomes a line.
    let above = comments_above(key, item);
    *item = without_decor(new);
    key.leaf_decor_mut().set_prefix(above);
    String::new()
}

/// Changes a value where it stands. One with no comment in it is replaced by the canonical form.
fn edit_value(value: &mut Value, old: &Value, new: &Value) {
    let decor = value.decor().clone();
    match (&mut *value, old, new) {
        (Value::Array(held), Value::Array(old), Value::Array(new)) => {
            *value = edit_array(held, old, new).unwrap_or_else(|| Value::Array(new.clone()));
        }
        (Value::InlineTable(held), Value::InlineTable(old), Value::InlineTable(new)) if held_comments(held) => {
            edit_inline(held, old, new);
        }
        _ => *value = new.clone(),
    }
    *value.decor_mut() = decor;
}

fn held_comments(table: &InlineTable) -> bool {
    has_comment(&Value::InlineTable(table.clone()))
}

/// Whether there is a comment in a value: a `#` that isn't in its keys and texts.
fn has_comment(value: &Value) -> bool {
    fn within(value: &Value) -> usize {
        match value {
            Value::Array(items) => items.iter().map(within).sum(),
            Value::InlineTable(table) => table
                .iter()
                .map(|(name, value)| name.matches('#').count() + within(value))
                .sum(),
            other => hashes(other),
        }
    }
    fn hashes(value: &Value) -> usize {
        value.clone().decorated("", "").to_string().matches('#').count()
    }
    hashes(value) > within(value)
}

fn edit_inline(target: &mut InlineTable, old: &InlineTable, new: &InlineTable) {
    for (name, _) in old.iter().filter(|(name, _)| !new.contains_key(name)) {
        target.remove(name);
    }
    for (name, value) in new {
        match (target.get_mut(name), old.get(name)) {
            (Some(_), Some(old)) if text_of(old) == text_of(value) => {}
            (Some(held), Some(old)) => edit_value(held, old, value),
            _ => {
                close_up_last(target);
                put(target, name, &Item::Value(value.clone()), true);
            }
        }
    }
}

/// An array that has comments in it, with the new values: a comment above a value or on its line goes along with it. A
/// comment on the line of a value that goes, goes with it, and those above it stay. `None` when there are no comments,
/// or the result can't be read.
pub(crate) fn edit_array(held: &Array, old: &Array, new: &Array) -> Option<Value> {
    if !has_comment(&Value::Array(held.clone())) {
        return None;
    }
    let values: Vec<&Value> = held.iter().collect();
    let raw = |text: Option<&RawString>| text.and_then(RawString::as_str).unwrap_or_default().to_owned();
    // What stands before the first value, between each two, and after the last.
    let mut gaps = vec![String::new()];
    for (at, value) in values.iter().enumerate() {
        gaps[at].push_str(&raw(value.decor().prefix()));
        gaps.push(raw(value.decor().suffix()));
    }
    gaps[values.len()].push_str(held.trailing().as_str().unwrap_or_default());
    let indent_of = |gap: &str| gap.rsplit_once('\n').map(|(_, indent)| indent.to_owned());
    let indent = indent_of(&gaps[0])
        .filter(|_| !values.is_empty())
        .unwrap_or("    ".to_owned());
    let closing = indent_of(&gaps[values.len()]).unwrap_or_default();
    let gaps: Vec<(String, Vec<String>)> = gaps.iter().map(|gap| split_comments(gap)).collect();

    let slots = arrange(&held.iter().cloned().collect::<Vec<_>>(), old, new);
    let mut above: Vec<Vec<String>> = Vec::new();
    let mut carried = Vec::new();
    for (at, (_, comments)) in gaps.iter().enumerate() {
        carried.extend(comments.iter().cloned());
        let stays = at == values.len() || slots.iter().any(|slot| slot.held == Some(at));
        above.push(if stays {
            std::mem::take(&mut carried)
        } else {
            Vec::new()
        });
    }

    let line = |text: &str, comment: &str| format!("{text}{}{comment}", if comment.is_empty() { "" } else { " " });
    let mut lines = vec![line("[", &gaps[0].0)];
    for slot in &slots {
        let mut same_line = "";
        if let Some(at) = slot.held {
            lines.extend(above[at].iter().map(|comment| format!("{indent}{comment}")));
            same_line = &gaps[at + 1].0;
        }
        let value = match slot.held {
            Some(at) if slot.is_same => values[at].clone(),
            _ => new.get(slot.new)?.clone(),
        };
        let value = value.decorated("", "");
        lines.push(line(&format!("{indent}{value},"), same_line));
    }
    lines.extend(above[values.len()].iter().map(|comment| format!("{indent}{comment}")));
    let text = format!("value = {}\n{closing}]\n", lines.join("\n"));
    let document = text.parse::<DocumentMut>().ok()?;
    document.get("value")?.as_value().cloned()
}

/// What stands between two values as the comment on the line of the first, and those on the lines after it.
fn split_comments(gap: &str) -> (String, Vec<String>) {
    let (same_line, rest) = gap.split_once('\n').unwrap_or((gap, ""));
    let below = rest.lines().map(str::trim).filter(|line| line.starts_with('#'));
    // The comma after a value isn't in what is read, and may stand before its comment or after it.
    (same_line.trim().to_owned(), below.map(str::to_owned).collect())
}

/// A list written as `[[tables]]`, with the new values, and the comments that are left over. `None` when it can't stay
/// one.
fn edit_tables(held: &ArrayOfTables, old: &Array, new: &Array) -> Option<(ArrayOfTables, String)> {
    if new.is_empty() {
        return None;
    }
    let as_value = |table: &Table| Value::InlineTable(table.clone().into_inline_table());
    let held_values: Vec<Value> = held.iter().map(as_value).collect();
    let slots = arrange(&held_values, old, new);
    let mut carried = String::new();
    let mut tables: Vec<Table> = held.iter().cloned().collect();
    for (at, table) in tables.iter_mut().enumerate() {
        if slots.iter().any(|slot| slot.held == Some(at)) {
            prepend_to(table.decor_mut(), &std::mem::take(&mut carried));
        } else {
            carried.push_str(&commented(table.decor().prefix()));
        }
    }
    // Tables are printed by the place they had in the file. Without one, they follow the first, in their new order.
    let first = held.get(0)?.position();
    let mut edited = ArrayOfTables::new();
    let mut left = String::new();
    for slot in slots {
        let value = new.get(slot.new)?;
        let mut table = match slot.held {
            Some(at) => {
                let mut table = tables[at].clone();
                prepend_to(table.decor_mut(), &std::mem::take(&mut left));
                if !slot.is_same {
                    let was = canonical_of(&held_values[at])?;
                    left = edit_table(&mut table, was.as_inline_table()?, value.as_inline_table()?);
                }
                table
            }
            None => {
                let mut table = Table::new();
                for (name, value) in value.as_inline_table()? {
                    table.insert(name, without_decor(&Item::Value(value.clone())));
                }
                table.decor_mut().set_prefix("\n");
                table
            }
        };
        clear_table(&mut table);
        if edited.is_empty() {
            table.set_position(first);
        }
        edited.push(table);
    }
    Some((edited, left + &carried))
}

/// A value of the new list, and the one of the file's list whose place and comments it has.
struct Slot {
    held: Option<usize>,
    new: usize,
    is_same: bool,
}

/// The new list in the order it is written in. `held` is the file's list, `old` the same in the canonical order.
///
/// A link that isn't in the new list is the one there that leads to the same, with another note. Another group has
/// become the one that it shares the most entries with, or that stands where it stood. A text or a number that isn't there has gone: nothing tells that another one is about the same.
fn arrange(held: &[Value], old: &Array, new: &Array) -> Vec<Slot> {
    let held_texts: Vec<String> = held.iter().map(text_of).collect();
    let (held_values, held, old, new_values) = (held, held_texts, texts(old), new);
    let new = texts(new);
    let mut slots: Vec<Slot> = (0..new.len())
        .map(|at| Slot {
            held: (held.get(at) == Some(&new[at])).then_some(at),
            new: at,
            is_same: held.get(at) == Some(&new[at]),
        })
        .collect();
    for at in 0..slots.len() {
        if slots[at].held.is_none() {
            let is_free = |i: usize| slots.iter().all(|slot| slot.held != Some(i));
            let same = (0..held.len()).find(|&i| held[i] == new[at] && is_free(i));
            slots[at].is_same = same.is_some();
            slots[at].held = same;
        }
    }
    let kept: Vec<&String> = slots
        .iter()
        .filter(|slot| slot.is_same)
        .map(|slot| &new[slot.new])
        .collect();
    let mut rest = kept.clone();
    let mut was: Vec<&String> = Vec::new();
    for text in &old {
        if let Some(at) = rest.iter().position(|kept| *kept == text) {
            rest.remove(at);
            was.push(text);
        }
    }

    let mut alike: Vec<(usize, bool, usize, usize)> = Vec::new();
    for (from, value) in held_values.iter().enumerate() {
        for slot in slots.iter().filter(|slot| slot.held.is_none()) {
            let is_gone = slots.iter().all(|slot| slot.held != Some(from));
            let Some(fresh) = new_values.get(slot.new).filter(|_| is_gone) else {
                continue;
            };
            if let (Some(link), Some(other)) = (link_of(value), link_of(fresh)) {
                if link == other {
                    alike.push((usize::MAX, false, from, slot.new));
                }
            } else if let (Some(value), Some(fresh)) = (value.as_inline_table(), fresh.as_inline_table()) {
                let shared = shared_entries(value, fresh);
                let is_in_place = from == slot.new && held.len() == new.len();
                if shared > 0 || is_in_place {
                    alike.push((shared, is_in_place, from, slot.new));
                }
            }
        }
    }
    alike.sort_by_key(|&(shared, is_in_place, from, to)| (std::cmp::Reverse((shared, is_in_place)), from, to));
    for (_, _, from, to) in alike {
        if slots[to].held.is_none() && slots.iter().all(|slot| slot.held != Some(from)) {
            slots[to].held = Some(from);
        }
    }

    // A set the person wrote in an order of their own stays in it.
    if held == old || kept != was {
        return slots;
    }
    let (mut arranged, added): (Vec<Slot>, Vec<Slot>) = slots.into_iter().partition(|slot| slot.held.is_some());
    arranged.sort_by_key(|slot| slot.held);
    for slot in added {
        let before = arranged.iter().position(|other| other.new + 1 == slot.new);
        arranged.insert(before.map_or(0, |at| at + 1), slot);
    }
    arranged
}

/// What a link leads to, as it is written: a text, or a group's `to` or `name`. `None` for another value.
fn link_of(value: &Value) -> Option<String> {
    let Some(group) = value.as_inline_table() else {
        return value.as_str().map(|_| text_of(value));
    };
    if group
        .iter()
        .any(|(name, _)| !["to", "name", "graph", "note"].contains(&name))
    {
        return None;
    }
    let target = text_of(group.get("to").or_else(|| group.get("name"))?);
    let graph = group.get("graph").map(text_of).unwrap_or_default();
    Some(target + &graph)
}

/// How many entries two groups have in common.
fn shared_entries(a: &InlineTable, b: &InlineTable) -> usize {
    a.iter()
        .filter(|(name, value)| b.get(name).is_some_and(|other| text_of(other) == text_of(value)))
        .count()
}

fn texts(array: &Array) -> Vec<String> {
    array.iter().map(text_of).collect()
}

/// A value in the canonical form.
fn canonical_of(value: &Value) -> Option<Value> {
    text_of(value).parse().ok()
}

/// The canonical form's text, to compare by.
fn text_of(value: &Value) -> String {
    let text = format!("value = {}", value.clone().decorated("", ""));
    let table: toml::Table = toml::from_str(&text).unwrap_or_default();
    table
        .get("value")
        .map(|value| inline(&field_value(value)))
        .unwrap_or_default()
}

fn without_decor(item: &Item) -> Item {
    let mut item = item.clone();
    if let Item::Value(value) = &mut item {
        value.decor_mut().clear();
    }
    item
}

/// What is printed above an item, if there is a comment in it.
fn comments_above(key: &Key, item: &Item) -> String {
    match item {
        Item::Table(table) if table.is_dotted() || table.is_implicit() => table
            .iter()
            .next()
            .and_then(|(name, item)| table.key(name).map(|key| comments_above(key, item)))
            .unwrap_or_default(),
        Item::Table(table) => commented(table.decor().prefix()),
        Item::ArrayOfTables(tables) => tables
            .get(0)
            .map(|table| commented(table.decor().prefix()))
            .unwrap_or_default(),
        Item::Value(_) | Item::None => commented(key.leaf_decor().prefix()),
    }
}

fn commented(prefix: Option<&RawString>) -> String {
    let prefix = prefix.and_then(RawString::as_str).unwrap_or_default();
    if prefix.contains('#') {
        prefix.to_owned()
    } else {
        String::new()
    }
}

/// Puts comments above an item, before those it has.
fn prepend(key: &mut Key, item: &mut Item, comments: &str) {
    if comments.is_empty() {
        return;
    }
    match item {
        Item::Table(table) if table.is_dotted() || table.is_implicit() => {
            let first = table.iter().next().map(|(name, _)| name.to_owned());
            if let Some((mut key, mut item)) = first.and_then(|name| table.remove_entry(&name)) {
                prepend(&mut key, &mut item, comments);
                let names: Vec<String> = table.iter().map(|(name, _)| name.to_owned()).collect();
                let rest: Vec<(Key, Item)> = names.iter().filter_map(|name| table.remove_entry(name)).collect();
                for (key, item) in std::iter::once((key, item)).chain(rest) {
                    table.insert_formatted(&key, item);
                }
            }
        }
        Item::Table(table) => prepend_to(table.decor_mut(), comments),
        Item::ArrayOfTables(tables) => {
            if let Some(table) = tables.get_mut(0) {
                prepend_to(table.decor_mut(), comments);
            }
        }
        Item::Value(_) | Item::None => prepend_to(key.leaf_decor_mut(), comments),
    }
}

fn prepend_to(decor: &mut Decor, comments: &str) {
    if comments.is_empty() {
        return;
    }
    let held = decor
        .prefix()
        .and_then(RawString::as_str)
        .unwrap_or_default()
        .to_owned();
    decor.set_prefix(format!("{comments}{held}"));
}
