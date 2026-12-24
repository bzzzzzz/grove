//! Setting a graph up for the classifier.

use crate::agent::{Agent, SAMPLE, Subject};
use crate::graph::Tg;
use crate::question::{self, INBOX};
use crate::{Failure, print};
use serde_json::{Map, Value, json};
use std::path::Path;

/// The group on a capture that says what became of it. A capture without it is waiting.
pub const FIELD: &str = "classify";

/// Checks that the agent answers, then adds what the graph lacks: the fields, and the inbox.
pub fn turn_on(grove: &Tg, agent: &Agent) -> Result<(), Failure> {
    let tree = grove.tree()?;
    try_agent(grove, agent)?;

    let declared = &tree.record.declares;
    let lacks = |field: &str| !is_declared(declared.as_ref(), field);
    let declare = |field: &str, declaration: Value| {
        let path = format!("declares.fields.{field}");
        json!({"set": {"path": ""}, "field": path, "value": declaration})
    };
    let mut edits = Vec::new();
    if lacks(FIELD) {
        edits.push(declare(
            FIELD,
            json!({"kind": "group", "description": "What the classifier made of it, until it is reviewed", "fields": {
                "state": {"kind": "choice", "choices": ["filed", "unsure", "failed"]},
                "why": {"kind": "text"},
                "answer": {"kind": "text", "description": "What the agent answered, as JSON"},
                "came_as": {"kind": "text", "description": "The name it had in the inbox"},
                "hash": {"kind": "text", "description": "Of the content this was said about"},
            }}),
        ));
    }
    if lacks("description") {
        edits.push(declare(
            "description",
            json!({"kind": "text", "description": "What it is, or what belongs in it"}),
        ));
    }
    if !tree.children.iter().any(|child| child.record.path == INBOX) {
        edits.push(json!({"create": {"under": {"path": ""}, "name": INBOX}}));
    }
    grove.apply(&edits, &[])?;
    print(&format!(
        "The agent for this graph answers: {}\nPut files in {}, then: grove classify run\n\nTo have that done for you, have this in \
         ~/.config/typed-graph/config.toml, then: grove serve on\n\n[[graphs]]\nroot = {}\nextensions = [\"classify\"]",
        agent,
        grove.root.join(INBOX).display(),
        toml::Value::from(grove.root.to_string_lossy().as_ref())
    ))
}

/// Asks about a made-up file, to see that the agent answers at all.
pub fn try_agent(grove: &Tg, agent: &Agent) -> Result<(), Failure> {
    let sample = Subject::Sample("A note to try the classifier with.\n");
    question::ask(grove, agent, sample, Path::new(SAMPLE), &Map::new(), &[], None).map(|_| ())
}

/// Whether the root's declarations hold the field.
pub fn is_declared(declares: Option<&Value>, field: &str) -> bool {
    declares.is_some_and(|declares| declares["fields"].get(field).is_some())
}
