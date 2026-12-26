//! The edits of an `apply`, as the specification's JSON, and the options it takes.

use crate::graph::Ref;
use crate::input::Writer;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use indexmap::IndexMap;
use serde::de::{DeserializeOwned, Error};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// What an `apply` is asked for besides its edits. Built by the caller, not read from JSON.
#[derive(Debug, Clone, Default)]
pub struct ApplyOptions {
    /// The revisions the edits were made from, by the reference as the caller wrote it: a path or `id:<id>`.
    pub revisions: IndexMap<String, String>,
    /// Check the edits and answer as if written, but write nothing.
    pub dry_run: bool,
    /// Who made the change, as `Name <email>`. The core doesn't read it: a storage may record it.
    pub author: Option<String>,
    /// Why the change was made. The core doesn't read it: a storage may record it.
    pub reason: Option<String>,
    /// Who wrote the edits, as far as `origin` records it: a person or an agent. Without it `origin` is left as it
    /// is.
    pub r#as: Option<Writer>,
}

/// A reference in an edit, as the specification's JSON `Ref`: `{"path": …}` or `{"id": …}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditRef {
    Ref(Ref),
    /// A reference this version doesn't write through: by `name`, or into another `graph`. It is refused
    /// `unsupported` when the edit runs, and holds which it was.
    Unsupported(&'static str),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRef {
    path: Option<String>,
    id: Option<String>,
    name: Option<String>,
    graph: Option<Value>,
    r#ref: Option<Value>,
}

impl<'de> Deserialize<'de> for EditRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<EditRef, D::Error> {
        let raw = RawRef::deserialize(deserializer)?;
        match (raw.path, raw.id, raw.name, raw.graph, raw.r#ref) {
            (Some(path), None, None, None, None) => Ok(EditRef::Ref(Ref::Path(path))),
            (None, Some(id), None, None, None) => Ok(EditRef::Ref(Ref::Id(id))),
            (None, None, Some(_), None, None) => Ok(EditRef::Unsupported("a reference by name")),
            (None, None, None, Some(_), Some(_)) => Ok(EditRef::Unsupported("a reference into another graph")),
            _ => Err(D::Error::custom(
                "a reference is one of {\"path\"}, {\"id\"}, {\"name\"} or {\"graph\", \"ref\"}",
            )),
        }
    }
}

/// A blob given to `create` or `content`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobInput {
    pub media_type: String,
    /// Without the dot. `None` or empty is the media type's usual one.
    pub extension: Option<String>,
    pub bytes: Vec<u8>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawBlob {
    media_type: String,
    extension: Option<String>,
    bytes: String,
}

impl<'de> Deserialize<'de> for BlobInput {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<BlobInput, D::Error> {
        let raw = RawBlob::deserialize(deserializer)?;
        let bytes = STANDARD
            .decode(raw.bytes)
            .map_err(|e| D::Error::custom(format!("a blob's bytes are standard base64: {e}")))?;
        Ok(BlobInput {
            media_type: raw.media_type,
            extension: raw.extension,
            bytes,
        })
    }
}

/// A record to add.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Create {
    /// Its home.
    pub under: EditRef,
    pub name: String,
    pub r#type: Option<String>,
    pub title: Option<String>,
    #[serde(default)]
    pub fields: IndexMap<String, Value>,
    pub content: Option<BlobInput>,
}

/// One change to the graph. In JSON an edit is an object whose first key names it.
#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    Create(Create),
    Set {
        target: EditRef,
        field: String,
        value: Value,
    },
    Unset {
        target: EditRef,
        field: String,
    },
    Add {
        target: EditRef,
        field: String,
        value: Value,
    },
    Remove {
        target: EditRef,
        field: String,
        value: Value,
    },
    /// `blob` is `None` to clear the record's blob.
    Content {
        target: EditRef,
        blob: Option<BlobInput>,
    },
    /// Changes part of a text, by a unified diff: the record's own, or that of the field.
    Patch {
        target: EditRef,
        field: Option<String>,
        diff: String,
    },
    /// Gives the record the home `to` and the name `name`, its own when `None`.
    Move {
        target: EditRef,
        to: EditRef,
        name: Option<String>,
    },
    Delete {
        target: EditRef,
        subtree: bool,
    },
    Identify {
        target: EditRef,
    },
    /// Adds a copy of the record and of the records below it under `to`, the copy of the record named `name` when
    /// it is given.
    Copy {
        target: EditRef,
        to: EditRef,
        name: Option<String>,
    },
    /// Takes the part `field` of the record, or every part, out of its unconfirmed ones. Only `as` a person.
    Confirm {
        target: EditRef,
        field: Option<String>,
    },
}

impl Edit {
    /// The record it names, or none for one it creates.
    pub fn target(&self) -> Option<&EditRef> {
        match self {
            Edit::Create(_) => None,
            Edit::Set { target, .. }
            | Edit::Unset { target, .. }
            | Edit::Add { target, .. }
            | Edit::Remove { target, .. }
            | Edit::Content { target, .. }
            | Edit::Patch { target, .. }
            | Edit::Move { target, .. }
            | Edit::Delete { target, .. }
            | Edit::Identify { target }
            | Edit::Copy { target, .. }
            | Edit::Confirm { target, .. } => Some(target),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateWire {
    create: Create,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetWire {
    set: EditRef,
    field: String,
    value: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UnsetWire {
    unset: EditRef,
    field: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddWire {
    add: EditRef,
    field: String,
    value: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RemoveWire {
    remove: EditRef,
    field: String,
    value: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ContentWire {
    content: EditRef,
    /// Required, and `null` clears the blob.
    #[serde(deserialize_with = "Option::deserialize")]
    blob: Option<BlobInput>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PatchWire {
    patch: EditRef,
    field: Option<String>,
    diff: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveWire {
    r#move: EditRef,
    to: EditRef,
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CopyWire {
    copy: EditRef,
    to: EditRef,
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfirmWire {
    confirm: EditRef,
    field: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteWire {
    delete: EditRef,
    #[serde(default)]
    subtree: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IdentifyWire {
    identify: EditRef,
}

fn wire<T: DeserializeOwned, E: Error>(value: Value) -> Result<T, E> {
    serde_json::from_value(value).map_err(E::custom)
}

impl<'de> Deserialize<'de> for Edit {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Edit, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let first = value
            .as_object()
            .and_then(|object| object.keys().next())
            .ok_or_else(|| D::Error::custom("an edit is an object whose first key names it"))?
            .clone();
        let edit = match first.as_str() {
            "create" => Edit::Create(wire::<CreateWire, D::Error>(value)?.create),
            "set" => {
                let set: SetWire = wire(value)?;
                Edit::Set {
                    target: set.set,
                    field: set.field,
                    value: set.value,
                }
            }
            "unset" => {
                let unset: UnsetWire = wire(value)?;
                Edit::Unset {
                    target: unset.unset,
                    field: unset.field,
                }
            }
            "add" => {
                let add: AddWire = wire(value)?;
                Edit::Add {
                    target: add.add,
                    field: add.field,
                    value: add.value,
                }
            }
            "remove" => {
                let remove: RemoveWire = wire(value)?;
                Edit::Remove {
                    target: remove.remove,
                    field: remove.field,
                    value: remove.value,
                }
            }
            "content" => {
                let content: ContentWire = wire(value)?;
                Edit::Content {
                    target: content.content,
                    blob: content.blob,
                }
            }
            "patch" => {
                let patch: PatchWire = wire(value)?;
                Edit::Patch {
                    target: patch.patch,
                    field: patch.field,
                    diff: patch.diff,
                }
            }
            "move" => {
                let moved: MoveWire = wire(value)?;
                Edit::Move {
                    target: moved.r#move,
                    to: moved.to,
                    name: moved.name,
                }
            }
            "copy" => {
                let copy: CopyWire = wire(value)?;
                Edit::Copy {
                    target: copy.copy,
                    to: copy.to,
                    name: copy.name,
                }
            }
            "confirm" => {
                let confirm: ConfirmWire = wire(value)?;
                Edit::Confirm {
                    target: confirm.confirm,
                    field: confirm.field,
                }
            }
            "delete" => {
                let delete: DeleteWire = wire(value)?;
                Edit::Delete {
                    target: delete.delete,
                    subtree: delete.subtree,
                }
            }
            "identify" => {
                let identify: IdentifyWire = wire(value)?;
                Edit::Identify {
                    target: identify.identify,
                }
            }
            other => {
                return Err(D::Error::custom(format!(
                    "{other:?} is not an edit this version applies (create, set, unset, add, remove, content, \
                     move, delete, identify, copy, confirm)"
                )));
            }
        };
        Ok(edit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;
    use serde_json::json;

    fn parse(value: Value) -> std::result::Result<Edit, serde_json::Error> {
        serde_json::from_value(value)
    }

    #[gtest]
    fn an_edit_is_told_apart_by_its_first_key() {
        let edit = parse(json!({"set": {"path": "A"}, "field": "x", "value": 1}));

        expect_eq!(
            edit.ok(),
            Some(Edit::Set {
                target: EditRef::Ref(Ref::Path("A".into())),
                field: "x".into(),
                value: json!(1),
            })
        );
    }

    #[gtest]
    fn a_blob_is_base64_and_clearing_needs_an_explicit_null() {
        let blob = parse(json!({"content": {"id": "i"}, "blob": {"mediaType": "text/plain", "bytes": "aGk="}}));
        let cleared = parse(json!({"content": {"id": "i"}, "blob": null}));
        let missing = parse(json!({"content": {"id": "i"}}));

        let bytes = match blob {
            Ok(Edit::Content { blob: Some(blob), .. }) => blob.bytes,
            _ => vec![],
        };
        expect_eq!(bytes, b"hi".to_vec());
        expect_that!(cleared, ok(matches_pattern!(Edit::Content { blob: none(), .. })));
        expect_that!(missing, err(anything()));
    }

    #[gtest]
    fn move_and_copy_take_a_destination_and_may_take_a_name() {
        let moved = parse(json!({"move": {"path": "A"}, "to": {"id": "h"}, "name": "N"}));
        let copied = parse(json!({"copy": {"path": "A"}, "to": {"path": ""}}));
        let missing = parse(json!({"move": {"path": "A"}}));

        expect_eq!(
            moved.ok(),
            Some(Edit::Move {
                target: EditRef::Ref(Ref::Path("A".into())),
                to: EditRef::Ref(Ref::Id("h".into())),
                name: Some("N".into()),
            })
        );
        expect_that!(copied, ok(matches_pattern!(Edit::Copy { name: none(), .. })));
        expect_that!(missing, err(anything()));
    }

    #[gtest]
    fn shapes_that_are_not_edits_are_errors() {
        expect_that!(
            parse(json!({"merge": {"path": "A"}, "to": {"path": "B"}})),
            err(anything())
        );
        expect_that!(
            parse(json!({"set": {"path": "A", "id": "x"}, "field": "f", "value": 1})),
            err(anything())
        );
        expect_that!(parse(json!({"delete": {"path": "A"}, "extra": 1})), err(anything()));
        expect_that!(parse(json!([])), err(anything()));
    }

    #[gtest]
    fn name_and_graph_references_read_and_are_refused_later() {
        let by_name = parse(json!({"identify": {"name": "n"}}));
        let by_graph = parse(json!({"identify": {"graph": "g", "ref": {"path": "A"}}}));

        expect_that!(
            by_name,
            ok(matches_pattern!(Edit::Identify {
                target: eq(&EditRef::Unsupported("a reference by name"))
            }))
        );
        expect_that!(
            by_graph,
            ok(matches_pattern!(Edit::Identify {
                target: matches_pattern!(EditRef::Unsupported(_))
            }))
        );
    }
}
