//! Filing a capture as an answer says: whether the graph can take it, and the edits that do it.

use crate::Failure;
use crate::agent::{Agent, Subject};
use crate::graph::{Record, Refusal, Tg};
use crate::question::{self, Answer, Place};
use serde_json::{Value, json};

/// Asks the agent about a record of the graph: where a capture belongs and what it is, and of any other record only what
/// it is, as a filing in the place it has.
pub fn ask(grove: &Tg, agent: &Agent, capture: &Record, places: &[Place]) -> Result<Answer, Failure> {
    let home = (!capture.is_in_inbox()).then(|| capture.home());
    let is_offered = |place: &&Place| {
        let is_above = || capture.path.starts_with(&format!("{}/", place.path));
        home.is_none() || place.path == "/" || is_above()
    };
    let places: Vec<&Place> = places.iter().filter(is_offered).collect();
    let known = question::list_known(capture);
    let subject = Subject::Record(&capture.path);
    question::ask(grove, agent, subject, &grove.find_file(capture), &known, &places, home)
}

/// Whether the graph could take the capture filed as answered; if not, `Unusable` says why. A name already taken in the
/// place gets a number in the answer, and what is on the capture already is taken out of it: it holds, whoever wrote it. Writes nothing.
pub fn judge(grove: &Tg, capture: &Record, places: &[Place], answer: &mut Answer) -> Result<(), Failure> {
    if capture.r#type.is_some() {
        answer.r#type = None;
    }
    answer.fields.retain(|field, _| !capture.fields.contains_key(field));
    let Some(place) = &answer.place else {
        return Ok(());
    };
    if !places.iter().any(|offered| offered.path == *place) {
        return Err(Failure::Unusable(format!("{place:?} is not one of the places")));
    }
    find_free_name(grove, capture, answer)?;
    let Some(filed) = grove.apply(&edits(capture, answer), &["--dry-run"]).map_err(unusable)? else {
        // It is filed so already.
        return Ok(());
    };
    // `grove` takes a type that doesn't fit the record or its place, with a warning.
    let is_about_type = |code: &str| ["unknown_type", "misplaced", "unexpected_content"].contains(&code);
    let misfit = filed.problems.iter().find(|problem| is_about_type(&problem.code));
    if let (Some(_), Some(problem)) = (&answer.r#type, misfit) {
        return Err(Failure::Unusable(problem.message.clone()));
    }
    // `grove` takes a built-in part, such as `title`, by the same edit as a field.
    if let Some(field) = answer.fields.keys().find(|field| !filed.fields.contains_key(*field)) {
        return Err(Failure::Unusable(format!("{field:?} is not a field of the type")));
    }
    Ok(())
}

/// Puts the first name that is free in the answer: `handle`, then `handle 2`. Tried with the move alone, since the
/// other edits couldn't tell the capture from a record of its name.
pub fn find_free_name(grove: &Tg, capture: &Record, answer: &mut Answer) -> Result<(), Failure> {
    let wanted = answer.name.clone().unwrap_or_else(|| capture.name.clone());
    let mut number = 1;
    loop {
        let Err(failure) = grove.apply(&edits(capture, answer)[..1], &["--dry-run"]) else {
            return Ok(());
        };
        let is_taken = matches!(&failure, Failure::Tg { message, .. }
            if Refusal::read(message).is_some_and(|refusal| refusal.is_name_taken()));
        if !is_taken {
            return Err(unusable(failure));
        }
        // Each number is refused for another record that is there, so one is free in the end.
        number += 1;
        answer.name = Some(format!("{wanted} {number}"));
    }
}

/// A refusal of `grove` as an answer that can't be used, with the reason; any other failure as it is.
pub fn unusable(failure: Failure) -> Failure {
    match failure {
        Failure::Tg { code: 3 | 4, message } => {
            Failure::Unusable(Refusal::read(&message).map_or(message, Refusal::reason))
        }
        other => other,
    }
}

/// The edits that file the capture: its place and name, its type and its fields. None without a place.
pub fn edits(capture: &Record, answer: &Answer) -> Vec<Value> {
    let Some(place) = &answer.place else {
        return Vec::new();
    };
    let target = json!({"path": filed_path(capture, place, answer)});
    let mut filing = json!({"move": {"path": capture.path}, "to": {"path": place}});
    if let Some(name) = &answer.name {
        filing["name"] = json!(name);
    }
    let r#type = answer
        .r#type
        .iter()
        .map(|r#type| json!({"set": target, "field": "type", "value": r#type}));
    let fields = answer
        .fields
        .iter()
        .map(|(field, value)| json!({"set": target, "field": field, "value": value}));
    std::iter::once(filing).chain(r#type).chain(fields).collect()
}

/// The path of the capture once it is moved, which finds it and no other: not its old one, which may be an alias of an
/// earlier capture of that name too. A file's has the extension, since another of the name may be beside it.
pub fn filed_path(capture: &Record, place: &str, answer: &Answer) -> String {
    path_in(place, answer.name.as_ref().unwrap_or(&capture.name), capture)
}

/// A path that finds the record under a place, whatever is beside it.
pub fn path_in(place: &str, name: &str, record: &Record) -> String {
    let home = place.trim_end_matches('/');
    match &record.content {
        Some(content) if record.children.is_empty() && !content.extension.is_empty() => {
            format!("{home}/{name}.{}", content.extension)
        }
        _ => format!("{home}/{name}"),
    }
}
