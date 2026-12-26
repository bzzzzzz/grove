//! A filing as a form: what a record becomes, in the words the person sees and edits. A suggestion holds edits; the form
//! is read from them and written back, so the edits stay the only truth.

use crate::graph::{Record, Tree};
use crate::on::FIELD;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// Where a record goes and what it is once the suggestion is accepted.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Form {
    /// The path of its place, new folders included; `/` is the root. `None` when none fits.
    pub place: Option<String>,
    /// The folders of `place` to make, from the top down.
    pub folders: Vec<Folder>,
    pub name: String,
    pub r#type: Option<String>,
    pub fields: Map<String, Value>,
    /// Links to it, on other records.
    pub links: Vec<Link>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Folder {
    pub path: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    /// The record that gets the link.
    pub from: String,
    #[serde(default)]
    pub note: Option<String>,
}

/// A path that finds the record under a place, whatever is beside it: a file's has the extension.
pub fn path_in(place: &str, name: &str, record: &Record) -> String {
    let path = join(place, name);
    match &record.content {
        Some(content) if record.children.is_empty() && !content.extension.is_empty() => {
            format!("{path}.{}", content.extension)
        }
        _ => path,
    }
}

/// The same for the record where it is.
pub fn path_of(record: &Record) -> String {
    path_in(record.home(), &record.name, record)
}

/// A name under a place, whose path is `/` for the root.
pub fn join(place: &str, name: &str) -> String {
    match place.trim_matches('/') {
        "" => name.to_owned(),
        place => format!("{place}/{name}"),
    }
}

/// The place a path is in, and its name.
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("/", path))
}

impl Form {
    /// The record as it is. One in the inbox has no place yet.
    pub fn of(record: &Record) -> Form {
        let mut fields = record.fields.clone();
        fields.remove(FIELD);
        Form {
            place: (!record.is_in_inbox()).then(|| record.home().to_owned()),
            folders: Vec::new(),
            name: record.name.clone(),
            r#type: record.r#type.clone(),
            fields,
            links: Vec::new(),
        }
    }

    /// Where the record is once this is accepted.
    pub fn path(&self, record: &Record) -> Option<String> {
        let place = self.place.as_deref()?;
        Some(path_in(place, &self.name, record))
    }

    /// The edits that make the record so: the new folders first, then the move, then the rest. Of a capture without a
    /// place only the description, as its type and fields depend on where it goes.
    pub fn edits(&self, record: &Record) -> Vec<Value> {
        let before = Form::of(record);
        let mut edits = Vec::new();
        let target = json!({"path": self.path(record).unwrap_or_else(|| path_of(record))});
        let mut set = Vec::new();
        for (field, value) in &self.fields {
            if before.fields.get(field) != Some(value) {
                set.push(json!({"set": target, "field": field, "value": value}));
            }
        }
        let Some(place) = &self.place else {
            set.retain(|edit| edit["field"] == "description");
            return set;
        };
        for folder in &self.folders {
            let (home, name) = split(&folder.path);
            let mut create = json!({"under": {"path": home.trim_matches('/')}, "name": name});
            if let Some(description) = &folder.description {
                create["fields"] = json!({"description": description});
            }
            edits.push(json!({"create": create}));
        }
        if before.place.as_ref() != Some(place) || before.name != self.name {
            let mut moved = json!({"move": {"path": path_of(record)}, "to": {"path": place.trim_matches('/')}});
            if before.name != self.name {
                moved["name"] = json!(self.name);
            }
            edits.push(moved);
        }
        match &self.r#type {
            Some(r#type) if before.r#type.as_ref() != Some(r#type) => {
                edits.push(json!({"set": target, "field": "type", "value": r#type}));
            }
            None if before.r#type.is_some() => edits.push(json!({"unset": target, "field": "type"})),
            _ => {}
        }
        edits.extend(set);
        let gone = before.fields.keys().filter(|field| !self.fields.contains_key(*field));
        edits.extend(gone.map(|field| json!({"unset": target, "field": field})));
        for link in &self.links {
            let mut value = json!({"to": target});
            if let Some(note) = &link.note {
                value["note"] = json!(note);
            }
            edits.push(json!({"add": {"path": link.from}, "field": "related", "value": value}));
        }
        // What is already there may be an agent's; what is moved or set is the person's by accepting.
        if !record.is_in_inbox() {
            edits.push(json!({"confirm": target}));
        }
        edits
    }

    /// The form of a suggestion's edits, or `None` when they do more or other than a form says.
    pub fn read(record: &Record, edits: &[Value]) -> Option<Form> {
        let mut form = Form::of(record);
        for edit in edits {
            let field = edit["field"].as_str();
            let is = |kind: &str| !edit[kind].is_null();
            match () {
                () if is("create") => {
                    let create = &edit["create"];
                    form.folders.push(Folder {
                        path: join(create["under"]["path"].as_str()?, create["name"].as_str()?),
                        description: create["fields"]["description"].as_str().map(str::to_owned),
                    });
                }
                () if is("move") => {
                    let place = edit["to"]["path"].as_str()?;
                    form.place = Some(if place.is_empty() { "/" } else { place }.to_owned());
                    if let Some(name) = edit["name"].as_str() {
                        form.name = name.to_owned();
                    }
                }
                () if is("set") && field == Some("type") => {
                    form.r#type = Some(edit["value"].as_str()?.to_owned());
                }
                () if is("set") => {
                    form.fields.insert(field?.to_owned(), edit["value"].clone());
                }
                () if is("unset") && field == Some("type") => form.r#type = None,
                () if is("unset") => {
                    form.fields.remove(field?);
                }
                () if is("add") => form.links.push(Link {
                    from: edit["add"]["path"].as_str()?.to_owned(),
                    note: edit["value"]["note"].as_str().map(str::to_owned),
                }),
                () if is("confirm") => {}
                () => return None,
            }
        }
        // Whatever the reading above passed over shows here.
        (sorted(&form.edits(record)) == sorted(edits)).then_some(form)
    }

    /// Finds which folders of the place are to be made, given the graph as it is. Each keeps the description it had.
    pub fn find_new_folders(&mut self, tree: &Tree) {
        let given = std::mem::take(&mut self.folders);
        let place = self.place.clone().unwrap_or_default();
        let place = place.trim_matches('/');
        if place.is_empty() {
            return;
        }
        let mut path = String::new();
        for name in place.split('/') {
            path = join(&path, name);
            if tree.find(&path).is_none() {
                let described = given.iter().find(|folder| folder.path == path);
                self.folders.push(Folder {
                    path: path.clone(),
                    description: described.and_then(|folder| folder.description.clone()),
                });
            }
        }
    }
}

/// The edits in one order, without `confirm`, which changes nothing to see.
fn sorted(edits: &[Value]) -> Vec<String> {
    let shown = edits.iter().filter(|edit| edit["confirm"].is_null());
    let mut shown: Vec<String> = shown.map(Value::to_string).collect();
    shown.sort();
    shown
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    fn record(more: &Value) -> Record {
        let mut record = json!({
            "path": "Inbox/scan", "name": "scan", "title": "scan", "revision": "r", "children": [],
            "content": {"extension": "pdf", "mediaType": "application/pdf", "hash": "h"},
            "resolved": {"name": "file"}, "fields": {"description": "for the tote"},
        });
        for (key, value) in more.as_object().into_iter().flatten() {
            record[key] = value.clone();
        }
        serde_json::from_value(record).expect("a record")
    }

    fn filing() -> Form {
        Form {
            place: Some("Crafts/Bags/Handles".to_owned()),
            folders: vec![Folder {
                path: "Crafts/Bags/Handles".to_owned(),
                description: Some("Handles".to_owned()),
            }],
            name: "Handle v4".to_owned(),
            r#type: Some("template".to_owned()),
            fields: Map::from_iter([("description".to_owned(), json!("Handle, 3 mm"))]),
            links: vec![Link {
                from: "Crafts/Bags/Tote".to_owned(),
                note: Some("its handle".to_owned()),
            }],
        }
    }

    #[gtest]
    fn a_filing_is_written_as_edits_and_read_back() {
        let capture = record(&json!({}));

        let edits = filing().edits(&capture);

        expect_eq!(
            edits[0],
            json!({"create": {"under": {"path": "Crafts/Bags"}, "name": "Handles", "fields": {"description": "Handles"}}})
        );
        expect_eq!(
            edits[1],
            json!({"move": {"path": "Inbox/scan.pdf"}, "to": {"path": "Crafts/Bags/Handles"}, "name": "Handle v4"})
        );
        expect_eq!(
            edits[4]["value"]["to"]["path"],
            json!("Crafts/Bags/Handles/Handle v4.pdf")
        );
        expect_eq!(Form::read(&capture, &edits), Some(filing()));
    }

    #[gtest]
    fn a_record_in_its_place_is_moved_only_when_that_changes() {
        let there = record(&json!({"path": "Crafts/scan"}));
        let mut form = Form::of(&there);
        form.r#type = Some("template".to_owned());

        let edits = form.edits(&there);

        expect_eq!(
            edits,
            [
                json!({"set": {"path": "Crafts/scan.pdf"}, "field": "type", "value": "template"}),
                json!({"confirm": {"path": "Crafts/scan.pdf"}})
            ]
        );
        expect_eq!(Form::read(&there, &edits), Some(form));
    }

    #[gtest]
    fn a_capture_without_a_place_keeps_only_a_description() {
        let capture = record(&json!({}));
        let form = Form {
            place: None,
            ..filing()
        };

        expect_eq!(
            form.edits(&capture),
            [json!({"set": {"path": "Inbox/scan.pdf"}, "field": "description", "value": "Handle, 3 mm"})]
        );
    }

    #[gtest]
    fn other_edits_are_no_form() {
        let capture = record(&json!({}));
        let mut other = filing().edits(&capture);
        other.push(json!({"set": {"path": "Crafts/Bags/Tote"}, "field": "count", "value": 2}));

        expect_eq!(Form::read(&capture, &other), None);
        let patch = json!({"patch": {"path": "Inbox/scan.pdf"}, "diff": "@@"});
        expect_eq!(Form::read(&capture, &[patch]), None);
        let taken_out = json!({"unset": {"path": "Inbox/scan.pdf"}, "field": "description"});
        expect_eq!(Form::read(&capture, &[taken_out]), None);
    }
}
