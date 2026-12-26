//! Setting a graph up for the classifier.

use crate::agent::{Agent, SAMPLE, Subject};
use crate::graph::{Tg, Tree};
use crate::question::{self, INBOX, Told};
use crate::{Failure, print};
use serde_json::{Map, Value, json};
use std::path::Path;

/// The group where the classifier wrote on a record what became of it, before it made suggestions.
pub const FIELD: &str = "classify";

const DESCRIPTION: &str = "description";

/// Checks that the agent answers, then adds what the graph lacks: descriptions, and the inbox.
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
    if lacks(DESCRIPTION) {
        edits.push(declare(
            DESCRIPTION,
            json!({"kind": "text", "description": "What it is, or what belongs in it"}),
        ));
    }
    if !has_inbox(&tree) {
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
    let nothing = Told {
        known: Map::new(),
        places: &[],
        home: None,
        folders: Vec::new(),
        before: None,
    };
    question::ask(grove, agent, sample, Path::new(SAMPLE), &nothing).map(|_| ())
}

/// Whether the graph has what [`turn_on`] adds.
pub fn is_on(tree: &Tree) -> bool {
    is_declared(tree.record.declares.as_ref(), DESCRIPTION) && has_inbox(tree)
}

fn has_inbox(tree: &Tree) -> bool {
    tree.children.iter().any(|child| child.record.path == INBOX)
}

/// Whether the root's declarations hold the field.
fn is_declared(declares: Option<&Value>, field: &str) -> bool {
    declares.is_some_and(|declares| declares["fields"].get(field).is_some())
}
