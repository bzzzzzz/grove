//! Filing a capture as an answer says: what the agent is asked, and whether the graph can take what it answered.

use crate::Failure;
use crate::agent::{Agent, Subject};
use crate::form::{Folder, Form, Link, join, path_of};
use crate::graph::{Record, Refusal, Suggestion, Tg, Tree};
use crate::question::{self, Answer, INBOX, Place, Told};
use serde_json::{Value, json};

/// As accepting does it: only a person can confirm.
const DRY_RUN: &[&str] = &["--dry-run", "--as", "person"];

/// The most folders an answer may add below a place that is there.
const NEW_FOLDERS: usize = 2;
/// The most records an answer may link from.
const LINKS: usize = 5;

/// Asks the agent about a record of the graph: where a capture belongs and what it is, and of any other record only what
/// it is, as a filing in the place it has. `again` is the suggestion there is about it, which the person may have
/// answered.
pub fn ask(
    grove: &Tg,
    agent: &Agent,
    capture: &Record,
    places: &[Place],
    suggestions: &[Suggestion],
    again: Option<&Suggestion>,
) -> Result<Answer, Failure> {
    let home = (!capture.is_in_inbox()).then(|| capture.home());
    let is_offered = |place: &&Place| {
        let is_above = || capture.path.starts_with(&format!("{}/", place.path));
        home.is_none() || place.path == "/" || is_above()
    };
    let places: Vec<&Place> = places.iter().filter(is_offered).collect();
    let told = Told {
        known: question::list_known(capture),
        places: &places,
        home,
        folders: list_suggested_folders(suggestions, again),
        before: again.filter(|again| !again.comments.is_empty()).map(|again| {
            let form = Form::read(capture, &again.edits);
            json!({
                "answer": form.map_or_else(|| json!(again.edits), |form| json!(form)),
                "why": again.why,
                "comments": again.comments.iter().map(|comment| &comment.text).collect::<Vec<_>>(),
            })
        }),
    };
    question::ask(
        grove,
        agent,
        Subject::Record(&capture.path),
        &grove.find_file(capture),
        &told,
    )
}

/// The folders the other suggestions would make, so that what belongs together gets one.
fn list_suggested_folders(suggestions: &[Suggestion], again: Option<&Suggestion>) -> Vec<Value> {
    let others = suggestions
        .iter()
        .filter(|one| again.is_none_or(|again| again.id != one.id));
    let mut folders: Vec<Value> = Vec::new();
    for create in others.flat_map(|one| &one.edits).map(|edit| &edit["create"]) {
        let (Some(under), Some(name)) = (create["under"]["path"].as_str(), create["name"].as_str()) else {
            continue;
        };
        let folder = json!({"path": join(under, name), "description": create["fields"]["description"]});
        if create["content"].is_null() && !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    folders
}

/// What the answer makes of the record, if the graph could take it; if not, `Unusable` says why. A name already taken in
/// the place gets a number, and what is on the record already holds, whoever wrote it, but for a description: that may be
/// a note on where it belongs, and the person sees both. Writes nothing.
pub fn judge(grove: &Tg, capture: &Record, tree: &Tree, answer: &Answer) -> Result<Form, Failure> {
    let mut form = Form::of(capture);
    if form.r#type.is_none() {
        form.r#type.clone_from(&answer.r#type);
    }
    for (field, value) in &answer.fields {
        form.fields.entry(field.as_str()).or_insert_with(|| value.clone());
    }
    if let Some(description) = answer.description.as_ref().filter(|text| !text.trim().is_empty()) {
        form.fields.insert("description".to_owned(), json!(description.trim()));
    }
    let Some(place) = &answer.place else {
        return Ok(form);
    };
    let places = question::list_places(tree);
    if !places.iter().any(|offered| offered.path == *place) {
        return Err(Failure::Unusable(format!("{place:?} is not one of the places")));
    }
    form.place = Some(place.clone());
    if capture.is_in_inbox() {
        if let Some(name) = &answer.name {
            form.name = without_extension(name, capture).to_owned();
        }
        add_folders(&mut form, &places, answer);
        add_links(grove, &mut form, capture, answer);
    }
    find_free_name(grove, capture, &mut form)?;
    check(grove, capture, &form)?;
    Ok(form)
}

/// A small model likes to answer with the file's name as it is, though it is told not to.
fn without_extension<'a>(name: &'a str, capture: &Record) -> &'a str {
    let extension = capture
        .content
        .as_ref()
        .map_or("", |content| content.extension.as_str());
    match name.rsplit_once('.') {
        Some((stem, end)) if !stem.is_empty() && !extension.is_empty() && end.eq_ignore_ascii_case(extension) => stem,
        _ => name,
    }
}

/// Goes down into the folders the answer names, and notes those that aren't there.
fn add_folders(form: &mut Form, places: &[Place], answer: &Answer) {
    let mut path = form.place.clone().unwrap_or_default();
    for folder in answer.folders.iter().take(NEW_FOLDERS) {
        path = join(&path, folder.name.trim());
        let is_it = |place: &&Place| place.path.to_lowercase() == path.to_lowercase();
        if let Some(there) = places.iter().find(is_it) {
            path.clone_from(&there.path);
            continue;
        }
        form.folders.push(Folder {
            path: path.clone(),
            description: folder.description.clone().filter(|text| !text.trim().is_empty()),
        });
    }
    form.place = Some(path);
}

/// Keeps the links that lead from a record that is there. A wrong one is no reason to refuse the rest.
fn add_links(grove: &Tg, form: &mut Form, capture: &Record, answer: &Answer) {
    let place = form.place.clone().unwrap_or_default();
    for link in answer.links.iter().take(LINKS) {
        let Ok(from) = grove.get(link.from.trim_matches('/')) else {
            continue;
        };
        let path = path_of(&from);
        // Being in a folder says as much as a link from it would.
        let holds_it = place == from.path || place.starts_with(&format!("{}/", from.path));
        let is_there = form.links.iter().any(|other| other.from == path);
        let is_usual = !from.path.is_empty() && from.path != INBOX && !from.is_in_inbox();
        if is_usual && !holds_it && !is_there && from.path != capture.path {
            form.links.push(Link {
                from: path,
                note: Some(link.why.trim().to_owned()).filter(|why| !why.is_empty()),
            });
        }
    }
}

/// Refuses a type or a field that `grove` only warns of.
fn check(grove: &Tg, capture: &Record, form: &Form) -> Result<(), Failure> {
    let changed = grove.apply(&form.edits(capture), DRY_RUN).map_err(unusable)?;
    let path = join(form.place.as_deref().unwrap_or_default(), &form.name);
    let Some(filed) = changed.into_iter().find(|record| record.path == path) else {
        // It is so already.
        return Ok(());
    };
    let is_about_type = |code: &str| ["unknown_type", "misplaced", "unexpected_content"].contains(&code);
    let misfit = filed.problems.iter().find(|problem| is_about_type(&problem.code));
    if let (Some(_), Some(problem)) = (&form.r#type, misfit) {
        return Err(Failure::Unusable(problem.message.clone()));
    }
    // `grove` takes a built-in part, such as `title`, by the same edit as a field.
    if let Some(field) = form.fields.keys().find(|field| !filed.fields.contains_key(*field)) {
        return Err(Failure::Unusable(format!("{field:?} is not a field of the type")));
    }
    Ok(())
}

/// Gives it the first name that is free: `handle`, then `handle 2`. Tried with the folders and the move alone, since the
/// other edits couldn't tell the capture from a record of its name.
pub fn find_free_name(grove: &Tg, capture: &Record, form: &mut Form) -> Result<(), Failure> {
    let wanted = form.name.clone();
    let mut number = 1;
    loop {
        let moved: Vec<Value> = form
            .edits(capture)
            .into_iter()
            .filter(|edit| !edit["create"].is_null() || !edit["move"].is_null())
            .collect();
        let Err(failure) = grove.apply(&moved, DRY_RUN) else {
            return Ok(());
        };
        let is_taken = matches!(&failure, Failure::Tg { message, .. }
            if Refusal::read(message).is_some_and(|refusal| refusal.is_name_taken()));
        if !is_taken {
            return Err(unusable(failure));
        }
        // Each number is refused for another record that is there, so one is free in the end.
        number += 1;
        form.name = format!("{wanted} {number}");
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
