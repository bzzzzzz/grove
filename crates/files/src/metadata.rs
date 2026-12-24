//! Metadata: TOML tables, the front matter of markdown, and how their keys fill a record.

use indexmap::IndexMap;
use serde_json::{Map, Value as Json};
use toml::Value;
use typed_graph_core::{FieldValue, Level, Number, Origin, Problem, RecordInput};

/// The block between a first line of `+++` and the next line of `+++`. Lines end in LF or CRLF.
pub fn front_matter(text: &str) -> Option<&str> {
    typed_graph_core::split_front_matter(text).map(|(block, _)| block)
}

/// The text after the front matter, or all of it when there is none.
pub fn body(text: &str) -> &str {
    typed_graph_core::split_front_matter(text).map_or(text, |(_, body)| body)
}

/// Parses a metadata file or block, or says in a `files.invalid_metadata` warning why it can't be read.
/// `shown` is the file's path relative to the root.
pub fn parse_table(shown: &str, bytes: &[u8]) -> Result<toml::Table, Problem> {
    let text = std::str::from_utf8(bytes).map_err(|_| invalid_metadata(shown, "not UTF-8"))?;
    toml::from_str(text).map_err(|e: toml::de::Error| invalid_metadata(shown, e.message()))
}

pub fn invalid_metadata(shown: &str, why: &str) -> Problem {
    Problem {
        level: Level::Warning,
        code: "files.invalid_metadata".to_owned(),
        message: format!("{shown} is read as if it weren't there: {why}"),
        field: None,
    }
}

/// Fills a record from a metadata table. A built-in key with the wrong shape stays a field, as found.
pub fn apply_table(input: &mut RecordInput, table: toml::Table) {
    for (key, value) in table {
        if !place_built_in(input, &key, &value) {
            input.fields.insert(key, field_value(&value));
        }
    }
}

/// Whether the key was a built-in one of the right shape, and is placed.
fn place_built_in(input: &mut RecordInput, key: &str, value: &Value) -> bool {
    match (key, value) {
        ("id", Value::String(text)) => input.id = Some(text.clone()),
        ("type", Value::String(text)) => input.r#type = Some(text.clone()),
        ("title", Value::String(text)) => input.title = Some(text.clone()),
        ("aliases", Value::Array(items)) => match items.iter().map(|v| v.as_str().map(str::to_owned)).collect() {
            Some(aliases) => input.aliases = Some(aliases),
            None => return false,
        },
        ("sources", Value::Array(items)) => input.sources = Some(items.iter().map(field_value).collect()),
        ("related", Value::Array(items)) => input.related = Some(items.iter().map(field_value).collect()),
        ("replaces", Value::Array(items)) => input.replaces = Some(items.iter().map(field_value).collect()),
        ("parent", Value::Array(items)) => input.parent = Some(items.iter().map(field_value).collect()),
        ("origin", Value::Table(_)) => match value.clone().try_into::<Origin>() {
            Ok(origin) => input.origin = Some(origin),
            Err(_) => return false,
        },
        // Used for the media type, and not a field.
        ("media_type", _) => {}
        ("trait", Value::Table(_)) => input.r#trait = Some(json(value)),
        ("view", Value::Table(_)) => input.view = Some(json(value)),
        ("mount", Value::Table(_)) => input.mount = Some(json(value)),
        ("settings", Value::Table(_)) => input.settings = Some(json(value)),
        _ => return false,
    }
    true
}

/// A TOML value as a field's kept form.
pub fn field_value(value: &Value) -> FieldValue {
    match value {
        Value::String(text) => FieldValue::Text(text.clone()),
        Value::Integer(number) => FieldValue::Number(Number::Integer(*number)),
        Value::Float(number) => FieldValue::Number(Number::Float(*number)),
        Value::Boolean(flag) => FieldValue::Boolean(*flag),
        Value::Datetime(datetime) => {
            let text = datetime.to_string();
            match (&datetime.date, &datetime.time, &datetime.offset) {
                (Some(_), None, _) => FieldValue::Date(text),
                (Some(_), Some(_), Some(_)) => FieldValue::Datetime(text),
                (Some(_), Some(_), None) => FieldValue::LocalDatetime(text),
                (None, _, _) => FieldValue::Time(text),
            }
        }
        Value::Array(items) => FieldValue::Many(items.iter().map(field_value).collect()),
        Value::Table(table) => FieldValue::Group(
            table
                .iter()
                .map(|(key, value)| (key.clone(), field_value(value)))
                .collect::<IndexMap<_, _>>(),
        ),
    }
}

/// A TOML value as plain JSON, as found. Dates and times become the strings TOML writes.
pub fn json(value: &Value) -> Json {
    match value {
        Value::String(text) => Json::String(text.clone()),
        Value::Integer(number) => Json::from(*number),
        Value::Float(number) => Json::from(*number),
        Value::Boolean(flag) => Json::Bool(*flag),
        Value::Datetime(datetime) => Json::String(datetime.to_string()),
        Value::Array(items) => Json::Array(items.iter().map(json).collect()),
        Value::Table(table) => Json::Object(
            table
                .iter()
                .map(|(key, value)| (key.clone(), json(value)))
                .collect::<Map<_, _>>(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn front_matter_is_the_block_between_the_marks() {
        expect_eq!(front_matter("+++\na = 1\n+++\nbody\n"), Some("a = 1\n"));
        expect_eq!(front_matter("+++\r\na = 1\r\n+++\r\nbody"), Some("a = 1\r\n"));
        expect_eq!(front_matter("+++\n+++\n"), Some(""));
        expect_eq!(front_matter("+++\na = 1\nbody\n"), None);
        expect_eq!(front_matter("\n+++\na = 1\n+++\n"), None);
        expect_eq!(front_matter("++++\na = 1\n+++\n"), None);
    }

    #[gtest]
    fn every_toml_kind_maps_to_a_kept_kind() {
        let table = parse_table(
            "x.toml",
            b"s = \"a\"\ni = 1\nf = 1.5\nb = true\nd = 2026-01-02\ndt = 2026-01-02T03:04:05Z\n\
              ldt = 2026-01-02T03:04:05\nt = 03:04:05\na = [1, \"x\"]\n[g]\nk = 2\n",
        )
        .unwrap_or_default();

        let kinds: Vec<String> = table
            .values()
            .map(|v| {
                serde_json::to_value(field_value(v))
                    .map(|j| j["kept"].to_string())
                    .unwrap_or_default()
            })
            .collect();

        expect_eq!(
            kinds,
            [
                "text",
                "number",
                "number",
                "boolean",
                "date",
                "datetime",
                "localDatetime",
                "time",
                "many",
                "group"
            ]
            .map(|k| format!("\"{k}\""))
        );
    }

    #[gtest]
    fn invalid_toml_becomes_a_warning() {
        let problem = parse_table("a/b.toml", b"x = ").err();

        expect_eq!(
            problem.as_ref().map(|p| p.code.as_str()),
            Some("files.invalid_metadata")
        );
        expect_eq!(problem.map(|p| p.message.starts_with("a/b.toml ")), Some(true));
    }
}
