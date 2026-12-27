//! Writing a record's `declares`, whole or any piece of it.
//!
//! The change is made on the declarations as JSON, in the canonical form `get` shows, and read back as the typed
//! model: that is what refuses a value of the wrong shape. A small schema of the places a path can name tells a
//! path that names nothing from one that names something absent, and the lists `add` and `remove` take.

use crate::apply::{ApplyRefusal, not_many};
use crate::decl::Declarations;
use serde_json::Value;

/// What an edit does at a path.
pub(crate) enum Change<'a> {
    Set(&'a Value),
    Unset,
    Add(&'a Value),
    Remove(&'a Value),
}

/// Whether a field path is `declares` or goes below it.
pub(crate) fn is_path(field: &str) -> bool {
    field == "declares" || field.starts_with("declares.")
}

/// A place in a declaration that a path can reach.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Declarations,
    Types,
    Type,
    Fields,
    Field,
    Rules,
    Children,
    Blob,
    SourceKinds,
    SourceKind,
    MatchRules,
    List,
    Value,
}

impl Place {
    /// A named entry that has to be declared before anything is set below it.
    fn name_of_entry(self) -> Option<&'static str> {
        match self {
            Place::Type => Some("type"),
            Place::Field => Some("field"),
            Place::SourceKind => Some("source kind"),
            _ => None,
        }
    }
}

/// Whether the declarations hold something at a path, `declares` itself always.
pub(crate) fn holds(current: Option<&Declarations>, path: &str) -> bool {
    let held = serde_json::to_value(current).unwrap_or_default();
    path.split('.')
        .skip(1)
        .try_fold(&held, |node, segment| node.get(segment))
        .is_some()
}

/// The place a segment leads to from a place, or `None` when it names nothing.
fn step(place: Place, segment: &str) -> Option<Place> {
    match (place, segment) {
        (Place::Declarations, "imports") => Some(Place::List),
        (Place::Declarations, "types") => Some(Place::Types),
        (Place::Declarations, "fields") => Some(Place::Fields),
        (Place::Declarations, "rules") => Some(Place::Rules),
        (Place::Declarations, "sourceKinds") => Some(Place::SourceKinds),
        (Place::Types, _) => Some(Place::Type),
        (Place::Type, "description" | "content" | "order" | "unchangeable") => Some(Place::Value),
        (Place::Type, "media" | "complete" | "under") => Some(Place::List),
        (Place::Type, "fields") => Some(Place::Fields),
        (Place::Type, "children") => Some(Place::Children),
        (Place::Fields, _) => Some(Place::Field),
        (
            Place::Field,
            "kind" | "description" | "many" | "ordered" | "default" | "inverse" | "appliesBelow" | "internal",
        ) => Some(Place::Value),
        (Place::Field, "choices" | "to") => Some(Place::List),
        (Place::Field, "fields") => Some(Place::Fields),
        (Place::Rules, "children") => Some(Place::Children),
        (Place::Rules, "match") => Some(Place::MatchRules),
        (Place::Children, "container") => Some(Place::Value),
        (Place::Children, "blob") => Some(Place::Blob),
        (Place::Blob, _) => Some(Place::Value),
        (Place::SourceKinds, _) => Some(Place::SourceKind),
        (Place::SourceKind, "description") => Some(Place::Value),
        _ => None,
    }
}

/// The places a path goes through, the last being the one it names.
fn places(path: &str, segments: &[&str]) -> Result<Vec<Place>, ApplyRefusal> {
    let mut found = Vec::with_capacity(segments.len());
    let mut place = Place::Declarations;
    for segment in segments {
        place = step(place, segment).ok_or_else(|| {
            ApplyRefusal::new(
                "unknown_field",
                format!("{path:?} names nothing in a declaration (stopped at {segment:?})"),
            )
        })?;
        found.push(place);
    }
    Ok(found)
}

struct Walk<'a> {
    segments: &'a [&'a str],
    places: &'a [Place],
    change: &'a Change<'a>,
}

impl Walk<'_> {
    /// The path of the node reached after `depth` segments.
    fn path_to(&self, depth: usize) -> String {
        std::iter::once("declares")
            .chain(self.segments[..depth].iter().copied())
            .collect::<Vec<_>>()
            .join(".")
    }

    fn is_writing(&self) -> bool {
        matches!(self.change, Change::Set(_) | Change::Add(_))
    }

    fn go(&self, node: &mut Value, depth: usize) -> Result<(), ApplyRefusal> {
        let Some(table) = node.as_object_mut() else {
            let message = format!("{:?} isn't a table; set it whole", self.path_to(depth));
            return Err(ApplyRefusal::invalid_value(message));
        };
        let segment = self.segments[depth];
        if depth + 1 < self.segments.len() {
            return self.descend(table, depth);
        }
        match self.change {
            Change::Set(value) => {
                table.insert(segment.to_owned(), (*value).clone());
            }
            Change::Unset => {
                table.shift_remove(segment);
            }
            Change::Add(value) => {
                let list = table
                    .entry(segment.to_owned())
                    .or_insert_with(|| Value::Array(Vec::new()));
                if let Some(items) = list.as_array_mut()
                    && !items.contains(value)
                {
                    items.push((*value).clone());
                }
            }
            Change::Remove(value) => {
                if let Some(items) = table.get_mut(segment).and_then(Value::as_array_mut) {
                    items.retain(|held| held != *value);
                }
            }
        }
        Ok(())
    }

    fn descend(&self, table: &mut serde_json::Map<String, Value>, depth: usize) -> Result<(), ApplyRefusal> {
        let segment = self.segments[depth];
        if !table.contains_key(segment) {
            if let Some(what) = self.places[depth].name_of_entry() {
                if !self.is_writing() {
                    return Ok(());
                }
                let message = format!("the {what} {segment:?} isn't declared here, so nothing can be set below it");
                return Err(ApplyRefusal::new("unknown_field", message));
            }
            if !self.is_writing() {
                return Ok(());
            }
            table.insert(segment.to_owned(), Value::Object(Default::default()));
        }
        match table.get_mut(segment) {
            Some(child) => self.go(child, depth + 1),
            None => Ok(()),
        }
    }
}

/// Refuses an array where a table belongs, which serde would read as the table's values in order: `[]` would clear
/// what it was set on. And takes out the parts that say nothing once they are empty, which a file reads as none.
fn tidy(place: Place, value: &mut Value, path: &str) -> Result<(), ApplyRefusal> {
    let is_list = matches!(place, Place::MatchRules | Place::List | Place::Value);
    match value {
        Value::Array(_) if !is_list => Err(ApplyRefusal::invalid_value(format!(
            "{path} takes an object, not an array"
        ))),
        Value::Array(rules) if place == Place::MatchRules && !rules.iter().all(Value::is_object) => {
            Err(ApplyRefusal::invalid_value(format!("{path} takes objects")))
        }
        Value::Object(entries) => {
            for (key, entry) in entries.iter_mut() {
                // What names nothing is refused when the whole is read back.
                if let Some(inner) = step(place, key) {
                    tidy(inner, entry, &format!("{path}.{key}"))?;
                }
            }
            entries.retain(|key, entry| match step(place, key) {
                Some(Place::Rules | Place::Children | Place::Blob) => entry.as_object().is_none_or(|o| !o.is_empty()),
                Some(Place::MatchRules) => entry.as_array().is_none_or(|rules| !rules.is_empty()),
                _ => true,
            });
            Ok(())
        }
        _ => Ok(()),
    }
}

/// The declarations after an edit at `path`, which is `declares` or goes below it. `Ok(None)` is no change; the
/// inner `None` is a record left with no declarations.
pub(crate) fn edit(
    current: Option<&Declarations>,
    path: &str,
    change: Change,
) -> Result<Option<Option<Declarations>>, ApplyRefusal> {
    let segments: Vec<&str> = path.split('.').skip(1).collect();
    let places = places(path, &segments)?;
    let names_a_list = matches!(places.last(), Some(Place::List | Place::MatchRules));
    if matches!(change, Change::Add(_) | Change::Remove(_)) && !names_a_list {
        return Err(not_many(path));
    }
    let held = current.cloned().unwrap_or_default();
    let before = text(&held)?;
    let mut json = serde_json::to_value(&held).map_err(|e| ApplyRefusal::invalid_value(e.to_string()))?;
    if segments.is_empty() {
        json = match change {
            Change::Set(value) => value.clone(),
            _ => Value::Object(Default::default()),
        };
    } else {
        let walk = Walk {
            segments: &segments,
            places: &places,
            change: &change,
        };
        walk.go(&mut json, 0)?;
    }
    tidy(Place::Declarations, &mut json, "declares")?;
    let new: Declarations =
        serde_json::from_value(json).map_err(|e| ApplyRefusal::invalid_value(format!("{path}: {e}")))?;
    let after = text(&new)?;
    // Compared as text: the order of fields and of rules is part of what a declaration says.
    if after == before {
        return Ok(None);
    }
    if !new.imports.is_empty() && new.imports != held.imports {
        return Err(ApplyRefusal::unsupported(
            "writing imports isn't supported yet".to_owned(),
        ));
    }
    Ok(Some((after != "{}").then_some(new)))
}

fn text(declarations: &Declarations) -> Result<String, ApplyRefusal> {
    serde_json::to_string(declarations).map_err(|e| ApplyRefusal::invalid_value(e.to_string()))
}
