//! Correcting a suggestion in the person's editor, as one TOML text. The page has a form for the same.

use crate::form::{Folder, Form, Link};
use crate::question::Place;
use crate::{Failure, io_error};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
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
    #[serde(skip_serializing_if = "Vec::is_empty")]
    folders: Vec<NamedFolder>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    links: Vec<NamedLink>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedFolder {
    path: String,
    #[serde(default)]
    description: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedLink {
    from: String,
    #[serde(default)]
    note: String,
}

/// The text to correct.
pub fn write(form: &Form, places: &[Place]) -> Result<String, Failure> {
    let correction = Correction {
        place: form.place.clone().unwrap_or_default(),
        r#type: form.r#type.clone().unwrap_or_default(),
        name: form.name.clone(),
        fields: toml::Table::try_from(&form.fields).map_err(|error| Failure::Unusable(error.to_string()))?,
        folders: form
            .folders
            .iter()
            .map(|folder| NamedFolder {
                path: folder.path.clone(),
                description: folder.description.clone().unwrap_or_default(),
            })
            .collect(),
        links: form
            .links
            .iter()
            .map(|link| NamedLink {
                from: link.from.clone(),
                note: link.note.clone().unwrap_or_default(),
            })
            .collect(),
    };
    let body = toml::to_string_pretty(&correction).map_err(|error| Failure::Unusable(error.to_string()))?;
    let places: String = places.iter().map(|place| format!("#   {}\n", place.path)).collect();
    Ok(format!(
        "# Correct what is wrong, save and close. Closed as it is, nothing is written. A place that isn't there is made.\n\
         # A link to it from another record is:\n\
         #   [[links]]\n\
         #   from = \"Crafts/Tote\"\n\
         #   note = \"its handle\"\n\n{body}\n# Places:\n{places}"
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

/// Reads a corrected text. A type or a value the graph can't take is for `grove` to refuse.
pub fn read(text: &str) -> Result<Form, Failure> {
    let correction: Correction = toml::from_str(text).map_err(|error| Failure::Unusable(error.to_string()))?;
    let given = |text: String| (!text.trim().is_empty()).then_some(text);
    let place = given(correction.place).ok_or_else(|| Failure::Unusable("it says no place".to_owned()))?;
    let name = given(correction.name).ok_or_else(|| Failure::Unusable("it says no name".to_owned()))?;
    Ok(Form {
        place: Some(place),
        name,
        r#type: given(correction.r#type),
        fields: correction
            .fields
            .into_iter()
            .map(|(field, value)| (field, to_json(value)))
            .collect(),
        folders: correction
            .folders
            .into_iter()
            .map(|folder| Folder {
                path: folder.path,
                description: given(folder.description),
            })
            .collect(),
        links: correction
            .links
            .into_iter()
            .map(|link| Link {
                from: link.from,
                note: given(link.note),
            })
            .collect(),
    })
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
