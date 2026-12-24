//! A record's metadata in the canonical form (files-design.md, "Writing files").
//!
//! It is how a file that isn't there yet is written; one that is there is edited (see `update.rs`).
//! The `toml` crate's serializer doesn't give the layout, so this is a small emitter over the kept values.

use crate::read::media_type_of_extension;
use serde_json::Value;
use typed_graph_core::{FieldOrder, FieldValue, Number, RecordInput};

/// The metadata of a record as a TOML table, or an empty string when it has none to write.
///
/// `format` is the graph's format version, which the root's table starts with.
pub fn render_metadata(record: &RecordInput, order: &FieldOrder, format: Option<&str>) -> String {
    let mut out = String::new();
    if let Some(format) = format {
        entry(&mut out, "format", &FieldValue::Text(format.to_owned()), false);
    }
    let text = |value: &Option<String>| value.clone().map(FieldValue::Text);
    let aliases = record
        .aliases
        .as_ref()
        .map(|aliases| FieldValue::Many(aliases.iter().cloned().map(FieldValue::Text).collect()));
    let many = |items: &Option<Vec<FieldValue>>| items.clone().map(FieldValue::Many);
    let built_in = [
        ("id", text(&record.id), false),
        ("type", text(&record.r#type), false),
        ("title", text(&record.title), false),
        ("aliases", aliases, true),
        ("sources", many(&record.sources), true),
        ("related", many(&record.related), true),
        ("replaces", many(&record.replaces), true),
        ("parent", many(&record.parent), true),
        ("media_type", written_media_type(record).map(FieldValue::Text), false),
    ];
    for (key, value, sorted) in built_in {
        if let Some(value) = value {
            entry(&mut out, key, &value, sorted);
        }
    }
    let declared = order.declared.iter().filter(|name| record.fields.contains_key(*name));
    let others = record.fields.keys().filter(|name| !order.declared.contains(name));
    for name in declared.chain(others) {
        let sorted = order.unordered_many.contains(name);
        entry(&mut out, name, &record.fields[name], sorted);
    }
    for (key, part) in [
        ("trait", &record.r#trait),
        ("view", &record.view),
        ("mount", &record.mount),
        ("settings", &record.settings),
    ] {
        if let Some(part) = part {
            out.push_str(&format!("{} = {}\n", key_text(key), json_inline(part)));
        }
    }
    if let Some(origin) = record.origin.as_ref().filter(|origin| !origin.is_empty()) {
        // An origin is plain data, so it always serialises.
        let origin = serde_json::to_value(origin).unwrap_or_default();
        out.push_str(&format!("origin = {}\n", json_inline(&origin)));
    }
    out
}

/// The blob's media type, when its extension doesn't give it.
fn written_media_type(record: &RecordInput) -> Option<String> {
    let blob = record.blob.as_ref()?;
    (blob.media_type != media_type_of_extension(&blob.extension)).then(|| blob.media_type.clone())
}

/// One `key = value` line, or the lines of an array of more than one value. A sorted array is in byte order of
/// the text of its values.
pub(crate) fn entry(out: &mut String, key: &str, value: &FieldValue, sorted: bool) {
    let key = key_text(key);
    let FieldValue::Many(items) = value else {
        out.push_str(&format!("{key} = {}\n", inline(value)));
        return;
    };
    let mut items: Vec<String> = items.iter().map(inline).collect();
    if sorted {
        items.sort();
    }
    if items.len() < 2 {
        out.push_str(&format!("{key} = [{}]\n", items.join("")));
        return;
    }
    out.push_str(&format!("{key} = [\n"));
    for item in items {
        out.push_str(&format!("    {item},\n"));
    }
    out.push_str("]\n");
}

/// A value on one line, as an array's element or an inline table's.
pub(crate) fn inline(value: &FieldValue) -> String {
    match value {
        FieldValue::Text(text) => quoted(text),
        FieldValue::Number(Number::Integer(number)) => number.to_string(),
        FieldValue::Number(Number::Float(number)) => float(*number),
        FieldValue::Boolean(flag) => flag.to_string(),
        FieldValue::Date(text)
        | FieldValue::Datetime(text)
        | FieldValue::LocalDatetime(text)
        | FieldValue::Time(text) => text.clone(),
        FieldValue::Many(items) => {
            let items: Vec<String> = items.iter().map(inline).collect();
            format!("[{}]", items.join(", "))
        }
        FieldValue::Group(entries) if entries.is_empty() => "{}".to_owned(),
        FieldValue::Group(entries) => {
            let entries: Vec<String> = entries
                .iter()
                .map(|(key, value)| format!("{} = {}", key_text(key), inline(value)))
                .collect();
            format!("{{ {} }}", entries.join(", "))
        }
    }
}

/// A built-in table part, which the core keeps as JSON: dates in it are text.
pub(crate) fn json_inline(value: &Value) -> String {
    match value {
        Value::Null => quoted(""),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.as_i64().map_or_else(
            || float(number.as_f64().unwrap_or_default()),
            |integer| integer.to_string(),
        ),
        Value::String(text) => quoted(text),
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(json_inline).collect();
            format!("[{}]", items.join(", "))
        }
        Value::Object(entries) if entries.is_empty() => "{}".to_owned(),
        Value::Object(entries) => {
            let entries: Vec<String> = entries
                .iter()
                .map(|(key, value)| format!("{} = {}", key_text(key), json_inline(value)))
                .collect();
            format!("{{ {} }}", entries.join(", "))
        }
    }
}

fn float(number: f64) -> String {
    if number.is_nan() {
        "nan".to_owned()
    } else if number.is_infinite() {
        if number > 0.0 { "inf" } else { "-inf" }.to_owned()
    } else {
        format!("{number:?}")
    }
}

/// A key bare when it can be, else a basic string.
pub(crate) fn key_text(key: &str) -> String {
    let bare = !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if bare { key.to_owned() } else { quoted(key) }
}

/// A TOML basic string.
pub(crate) fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;
    use indexmap::IndexMap;

    fn text(value: &str) -> FieldValue {
        FieldValue::Text(value.into())
    }

    #[gtest]
    fn strings_are_escaped_as_toml_requires() {
        expect_eq!(quoted("a\"b\\c\nd\u{1}"), "\"a\\\"b\\\\c\\nd\\u0001\"");
        expect_eq!(quoted("é ✓"), "\"é ✓\"");
    }

    #[gtest]
    fn keys_are_bare_when_they_can_be() {
        expect_eq!(key_text("price-eur_2"), "price-eur_2");
        expect_eq!(key_text("a b"), "\"a b\"");
        expect_eq!(key_text(""), "\"\"");
    }

    #[gtest]
    fn floats_keep_a_point_or_an_exponent() {
        expect_eq!(float(1.0), "1.0");
        expect_eq!(float(-0.5), "-0.5");
        expect_eq!(float(f64::INFINITY), "inf");
        expect_eq!(float(f64::NAN), "nan");
    }

    #[gtest]
    fn values_nest_as_inline_tables() {
        let group = FieldValue::Group(IndexMap::from([
            ("a".to_owned(), FieldValue::Number(Number::Integer(1))),
            ("b".to_owned(), FieldValue::Many(vec![text("x"), text("y")])),
        ]));

        expect_eq!(inline(&group), "{ a = 1, b = [\"x\", \"y\"] }");
        expect_eq!(inline(&FieldValue::Group(IndexMap::new())), "{}");
    }
}
