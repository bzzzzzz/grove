//! Where a graph's captures go, and how many are waiting for the person or for a run.

use crate::agent::{self, Agent};
use crate::graph::{Suggestion, Tg, Tree};
use crate::on::is_on;
use crate::run::{self, Reading};
use crate::{Failure, print};
use serde_json::{Value, json};

/// Prints what there is to say, as JSON. It asks no agent and writes nothing.
pub fn status(grove: &Tg) -> Result<(), Failure> {
    print(&format!("{:#}", read(grove)?))
}

fn read(grove: &Tg) -> Result<Value, Failure> {
    let tree = grove.tree()?;
    let who = match agent::who(grove) {
        Ok(who) => Some(who),
        Err(Failure::NoAgent(_)) => None,
        Err(other) => return Err(other),
    };
    let mut status = count(grove, tree)?;
    status["agent"] = match who.as_ref().map(|who| &who.agent) {
        Some(Agent::Ollama(model)) => json!({"ollama": model}),
        Some(agent) => json!({"command": agent.name()}),
        None => Value::Null,
    };
    // Nothing is asked of a graph whose classifier is off.
    status["destination"] = match who.filter(|_| status["on"] == true) {
        Some(who) => who.destination(false),
        None => agent::nowhere(),
    };
    Ok(status)
}

/// What there is to say of the graph but its agent.
pub fn count(grove: &Tg, tree: Tree) -> Result<Value, Failure> {
    let on = is_on(&tree);
    let reading = Reading {
        tree,
        suggestions: grove.suggestions()?,
    };
    let count = |is: fn(&Suggestion) -> bool| reading.suggestions.iter().filter(|one| is(one)).count();
    let failed = count(|one| one.state == "failed");
    let unsure = count(|one| one.state == "open" && one.sure == Some(false));
    let suggested = count(|one| one.state == "open" && one.sure != Some(false));
    // What waits for the person, not for a run.
    let attention = suggested + unsure + failed;
    let line = match attention {
        0 => "Nothing to go over".to_owned(),
        _ => format!("{attention} to go over"),
    };
    Ok(json!({
        "attention": attention,
        "line": line,
        "on": on,
        "waiting": reading.waiting().len(),
        "asked": count(|one| one.state == "asked"),
        "suggested": suggested,
        "unsure": unsure,
        "failed": failed,
        "last_run": run::read_end(grove),
    }))
}
