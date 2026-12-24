//! Correcting an answer in the person's editor, as one TOML text.

use crate::graph::Record;
use crate::on::FIELD;
use crate::question::{Answer, Place};
use crate::{Failure, filing, io_error};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::fs;
use std::process::Command;

/// What the person edits. An empty text is none.
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Correction {
    place: String,
    r#type: String,
    name: String,
    fields: toml::Table,
}

/// The text to correct: the record as it is, or as answered when it isn't filed yet.
pub fn write(record: &Record, answer: Option<&Answer>, places: &[Place]) -> Result<String, Failure> {
    let mut fields = record.fields.clone();
    fields.remove(FIELD);
    if let Some(answer) = answer {
        for (field, value) in &answer.fields {
            fields.entry(field.as_str()).or_insert_with(|| value.clone());
        }
    }
    let correction = Correction {
        place: match answer {
            Some(answer) => answer.place.clone().unwrap_or_default(),
            None => record.home().to_owned(),
        },
        r#type: record
            .r#type
            .clone()
            .or_else(|| answer.and_then(|answer| answer.r#type.clone()))
            .unwrap_or_default(),
        name: answer
            .and_then(|answer| answer.name.clone())
            .unwrap_or_else(|| record.name.clone()),
        fields: toml::Table::try_from(&fields).map_err(|error| Failure::Unusable(error.to_string()))?,
    };
    let body = toml::to_string_pretty(&correction).map_err(|error| Failure::Unusable(error.to_string()))?;
    let places: String = places.iter().map(|place| format!("#   {}\n", place.path)).collect();
    Ok(format!(
        "# Correct what is wrong, save and close. Closed as it is, nothing is written.\n\n{body}\n# Places:\n{places}"
    ))
}

/// Opens the text in the person's editor and returns it as they left it.
pub fn edit(text: &str) -> Result<String, Failure> {
    let editor = ["VISUAL", "EDITOR"]
        .iter()
        .find_map(|variable| std::env::var(variable).ok().filter(|editor| !editor.is_empty()))
        .unwrap_or_else(|| "vi".to_owned());
    let folder = tempfile::tempdir().map_err(io_error(&std::env::temp_dir()))?;
    let file = folder.path().join("correction.toml");
    fs::write(&file, text).map_err(io_error(&file))?;
    // By the shell, as git does, since the variable may hold arguments: `code --wait`.
    let status = Command::new("sh")
        .args(["-c", &format!("{editor} \"$1\""), "sh"])
        .arg(&file)
        .status();
    if !status.is_ok_and(|status| status.success()) {
        return Err(Failure::Editor(editor));
    }
    fs::read_to_string(&file).map_err(io_error(&file))
}

/// Reads a corrected text: where the record goes and under which name, and the edits for the rest, given the path it
/// will have. Only what differs from the record is written. A type or a value the graph can't take is for `grove` to
/// refuse.
pub fn read(text: &str) -> Result<Corrected, Failure> {
    let correction: Correction = toml::from_str(text).map_err(|error| Failure::Unusable(error.to_string()))?;
    if correction.place.is_empty() {
        return Err(Failure::Unusable("it says no place".to_owned()));
    }
    let given = |text: String| (!text.is_empty()).then_some(text);
    Ok(Corrected {
        place: correction.place,
        name: given(correction.name),
        r#type: given(correction.r#type),
        fields: correction
            .fields
            .into_iter()
            .map(|(field, value)| (field, to_json(value)))
            .collect(),
    })
}

/// What the person says a record is.
pub struct Corrected {
    pub place: String,
    pub name: Option<String>,
    r#type: Option<String>,
    fields: Map<String, Value>,
}

impl Corrected {
    /// Only the move, as an answer.
    pub fn filing(&self) -> Answer {
        Answer {
            place: Some(self.place.clone()),
            r#type: None,
            name: self.name.clone(),
            fields: Map::new(),
            why: String::new(),
            sure: true,
        }
    }

    /// The edits that make the record so, the move first.
    pub fn edits(&self, record: &Record, filing: &Answer) -> Vec<Value> {
        let target = json!({"path": filing::filed_path(record, &self.place, filing)});
        let set = |field: &str, value: Value| json!({"set": target, "field": field, "value": value});
        let unset = |field: &str| json!({"unset": target, "field": field});
        let mut edits = filing::edits(record, filing);
        match &self.r#type {
            Some(r#type) if record.r#type.as_ref() != Some(r#type) => edits.push(set("type", json!(r#type))),
            None if record.r#type.is_some() => edits.push(unset("type")),
            _ => {}
        }
        let changed = self
            .fields
            .iter()
            .filter(|(field, value)| record.fields.get(*field) != Some(value));
        edits.extend(changed.map(|(field, value)| set(field, value.clone())));
        let taken_out = record
            .fields
            .keys()
            .filter(|field| *field != FIELD && !self.fields.contains_key(*field));
        edits.extend(taken_out.map(|field| unset(field)));
        edits
    }
}

/// A TOML value as `grove` takes it: a date is its text.
fn to_json(value: toml::Value) -> Value {
    match value {
        toml::Value::String(text) => json!(text),
        toml::Value::Integer(number) => json!(number),
        toml::Value::Float(number) => json!(number),
        toml::Value::Boolean(boolean) => json!(boolean),
        toml::Value::Datetime(date) => json!(date.to_string()),
        toml::Value::Array(values) => values.into_iter().map(to_json).collect(),
        toml::Value::Table(table) => table.into_iter().map(|(key, value)| (key, to_json(value))).collect(),
    }
}
