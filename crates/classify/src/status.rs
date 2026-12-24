//! Where a graph's captures go, and how many are waiting for the person or for a run.

use crate::agent::{self, Agent};
use crate::graph::{Tg, Tree};
use crate::on::{FIELD, is_declared};
use crate::review::{FILED, add_answered};
use crate::{Failure, print, run};
use serde_json::{Value, json};

/// Prints what there is to say, as JSON. It asks no agent and writes nothing.
pub fn status(grove: &Tg) -> Result<(), Failure> {
    print(&format!("{:#}", read(grove)?))
}

fn read(grove: &Tg) -> Result<Value, Failure> {
    let tree = grove.tree()?;
    let agent = match agent::read(grove) {
        Ok(Agent::Ollama(model)) => json!({"ollama": model}),
        Ok(Agent::Command(command)) => {
            // Only the program's name: its arguments may hold anything.
            let program = command.first().map(String::as_str).unwrap_or_default();
            let name = std::path::Path::new(program).file_name().unwrap_or_default();
            json!({"command": name.to_string_lossy()})
        }
        Err(Failure::NoAgent(_)) => Value::Null,
        Err(other) => return Err(other),
    };
    let mut status = count(grove, &tree);
    status["agent"] = agent;
    Ok(status)
}

/// What there is to say of the graph but its agent.
pub fn count(grove: &Tg, tree: &Tree) -> Value {
    let mut answered = Vec::new();
    add_answered(tree, "/", &mut answered);
    let count = |state: &str| answered.iter().filter(|(_, said)| said == state).count();
    let (unsure, failed, filed) = (count("unsure"), count("failed"), count(FILED));
    // What waits for the person, not for a run.
    let attention = unsure + failed + filed;
    let line = match attention {
        0 => "Nothing to go over".to_owned(),
        _ => format!("{attention} to go over"),
    };
    json!({
        "attention": attention,
        "line": line,
        "on": is_declared(tree.record.declares.as_ref(), FIELD),
        "waiting": run::waiting(tree).len(),
        "unsure": unsure,
        "failed": failed,
        "filed": filed,
        "last_run": run::read_end(grove),
    })
}
