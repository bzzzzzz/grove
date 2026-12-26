//! The person going over the suggestions: what each would do, and what they make of it.

use crate::form::{Form, path_of};
use crate::graph::{Record, Refusal, Suggestion, Tg};
use crate::question::{self, INBOX};
use crate::run::{self, Reading};
use crate::{Failure, agent, correction, filing, on, print};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use std::io::{self, Write};

/// What the person makes of a suggestion.
#[derive(Clone, Copy, PartialEq)]
enum Choice {
    Accept,
    Correct,
    Comment,
    Reject,
    Skip,
    Quit,
}

/// Shows each suggestion and does what the person chooses.
pub fn review(grove: &Tg) -> Result<(), Failure> {
    let ids: Vec<String> = Reading::of(grove)?.suggestions.into_iter().map(|one| one.id).collect();
    if ids.is_empty() {
        print("Nothing to go over.")?;
    }
    let count = ids.len();
    for (number, id) in (1..).zip(&ids) {
        if !review_one(grove, id, &format!("{number} of {count}"))? {
            break;
        }
    }
    let reading = Reading::of(grove)?;
    let waiting = reading.waiting().len();
    if waiting > 0 && on::is_on(&reading.tree) {
        print(&format!(
            "{waiting} in the inbox not looked at yet. To have places suggested for them: grove classify run"
        ))?;
        if let Some(why) = run::read_end(grove) {
            print(&format!("The last run ended early: {why}"))?;
        }
    }
    Ok(())
}

/// Prints the suggestions as JSON, in the order the review goes.
pub fn list(grove: &Tg) -> Result<(), Failure> {
    let reading = Reading::of(grove)?;
    print(&format!("{:#}", Value::Array(items(grove, &reading))))
}

/// The suggestions, in the order the review goes.
pub fn items(grove: &Tg, reading: &Reading) -> Vec<Value> {
    let items = reading.suggestions.iter();
    items.map(|suggestion| item(grove, reading, suggestion)).collect()
}

/// A suggestion with what the person can see and do of it. Its `form` is null when its edits are more or other than a form
/// says; then its `changes` show them one by one.
pub fn item(grove: &Tg, reading: &Reading, suggestion: &Suggestion) -> Value {
    let shown = Shown::new(reading, suggestion);
    let about = suggestion.about.as_ref();
    let mut item = json!({
        "id": suggestion.id,
        "basis": suggestion.basis,
        // Where a notice leads, and what the page shows.
        "path": about.map_or(&suggestion.path, |about| &about.path),
        "state": suggestion.state,
        "ours": suggestion.is_ours(),
        "by": suggestion.by,
        "sure": suggestion.sure,
        "title": suggestion.title,
        "heading": shown.heading(),
        "why": suggestion.why,
        "about": about,
        "form": shown.form,
        "changes": suggestion.changes,
        "comments": suggestion.comments,
        "problem": shown.problem(),
        "choices": shown.choices().into_iter().map(Choice::name).collect::<Vec<_>>(),
    });
    if let Some(record) = shown.record {
        item["revision"] = json!(record.revision);
        item["file"] = json!(grove.find_file(record));
        // What the person wrote when they captured it, which the suggestion may say in other words.
        item["note"] = json!(record.fields.get("description").filter(|_| record.is_in_inbox()));
    }
    item
}

/// Puts the form in the suggestion's place, as the person corrected it, and returns the suggestion then.
pub fn correct(grove: &Tg, reading: &Reading, id: &str, basis: &str, mut form: Form) -> Result<Suggestion, Failure> {
    let suggestion = find(reading, id, basis)?;
    let shown = Shown::new(reading, suggestion);
    let Some(record) = shown.record else {
        return Err(Failure::Refused("what it is about is no longer there".to_owned()));
    };
    if let Some(place) = &form.place {
        let place = place.trim().trim_matches('/');
        form.place = (!place.is_empty() || form.place.as_deref() == Some("/")).then(|| match place {
            "" => "/".to_owned(),
            place => place.to_owned(),
        });
    }
    if form.name.trim().is_empty() {
        return Err(Failure::Refused("it needs a name".to_owned()));
    }
    if form
        .place
        .as_deref()
        .is_some_and(|place| place == INBOX || place.starts_with("Inbox/"))
    {
        return Err(Failure::Refused("the inbox is no place to file it in".to_owned()));
    }
    form.find_new_folders(&reading.tree);
    if form.place.is_some() {
        filing::find_free_name(grove, record, &mut form)?;
    }
    let draft = json!({
        "edits": form.edits(record), "title": form.name, "state": "open",
        // The person has said where it goes.
        "sure": form.place.is_some(),
    });
    grove.settle("revise", suggestion, &draft)
}

/// Gives one of the edits another value, or without one takes the edit out, and returns the suggestion then.
pub fn change(grove: &Tg, suggestion: &Suggestion, edit: usize, value: Option<Value>) -> Result<Suggestion, Failure> {
    let mut edits = suggestion.edits.clone();
    let Some(before) = suggestion.edits.get(edit) else {
        return Err(Failure::Refused("there is no such change in it".to_owned()));
    };
    match value {
        None if edits.len() == 1 => {
            return Err(Failure::Refused(
                "it is the only change: reject the suggestion".to_owned(),
            ));
        }
        None => {
            edits.remove(edit);
        }
        Some(value) => edits[edit] = with_value(grove, before, value)?,
    }
    grove.settle(
        "revise",
        suggestion,
        &json!({"edits": edits, "state": "open", "sure": true}),
    )
}

/// The edit with another value. A diff becomes the whole text, as the person has changed what it came to.
fn with_value(grove: &Tg, edit: &Value, value: Value) -> Result<Value, Failure> {
    let mut edit = edit.clone();
    let blob = |media: &Value, extension: &Value| {
        let bytes = STANDARD.encode(value.as_str().unwrap_or_default());
        json!({"mediaType": media, "extension": extension, "bytes": bytes})
    };
    if edit["create"]["content"].is_object() {
        let content = &edit["create"]["content"];
        edit["create"]["content"] = blob(&content["mediaType"], &content["extension"]);
    } else if edit["blob"].is_object() {
        edit["blob"] = blob(&edit["blob"]["mediaType"], &edit["blob"]["extension"]);
    } else if !edit["patch"].is_null() {
        let target = edit["patch"].clone();
        if let Some(field) = edit["field"].as_str() {
            return Ok(json!({"set": target, "field": field, "value": value}));
        }
        let path = target["path"].as_str().unwrap_or_default();
        let content = grove.get(path)?.content;
        let content = content.ok_or_else(|| Failure::Refused("there is no text to change".to_owned()))?;
        return Ok(json!({"content": target, "blob": blob(&json!(content.media_type), &json!(content.extension))}));
    } else if !edit["set"].is_null() || !edit["add"].is_null() {
        edit["value"] = value;
    } else {
        return Err(Failure::Refused("this change has no value to edit".to_owned()));
    }
    Ok(edit)
}

/// The suggestion, refused when it isn't as it was read.
pub fn find<'a>(reading: &'a Reading, id: &str, basis: &str) -> Result<&'a Suggestion, Failure> {
    let found = reading.suggestions.iter().find(|one| one.id == id);
    let found = found.ok_or_else(|| Failure::Refused(format!("the suggestion {id} is no longer there")))?;
    if found.basis != basis {
        return Err(Failure::Refused(format!(
            "the suggestion {id}, or what it would change, has changed since it was read"
        )));
    }
    Ok(found)
}

/// A suggestion as a form, where it is one.
struct Shown<'a> {
    suggestion: &'a Suggestion,
    /// What it is about.
    record: Option<&'a Record>,
    form: Option<Form>,
}

impl<'a> Shown<'a> {
    fn new(reading: &'a Reading, suggestion: &'a Suggestion) -> Shown<'a> {
        let about = suggestion.about.as_ref().filter(|about| !about.gone);
        let record = about.and_then(|about| reading.tree.find_record(&about.path));
        let form = record.and_then(|record| Form::read(record, &suggestion.edits));
        Shown {
            suggestion,
            record,
            form,
        }
    }

    /// Why it can't be accepted, when it suggests something.
    fn problem(&self) -> Option<String> {
        let problem = self.suggestion.problem().filter(|_| !self.suggestion.edits.is_empty());
        problem.map(Refusal::reason)
    }

    /// What it does, as one line: what it is about and where that goes.
    fn heading(&self) -> String {
        let Suggestion {
            title, edits, state, ..
        } = self.suggestion;
        let (Some(record), Some(form)) = (self.record, &self.form) else {
            let count = edits.len();
            return format!("{title}: {count} {}", if count == 1 { "change" } else { "changes" });
        };
        let from = path_of(record);
        match form.path(record) {
            Some(to) if to != from => {
                let new = if form.folders.is_empty() { "" } else { " (new folder)" };
                format!("{from}  ->  {to}{new}")
            }
            Some(_) => from,
            None if state == "failed" => format!("{from}  ->  failed"),
            None => format!("{from}  ->  no place fits"),
        }
    }

    /// What can be done with it, in the order it is offered. Skipping and quitting are the review's own.
    fn choices(&self) -> Vec<Choice> {
        let has_place = self.form.as_ref().is_none_or(|form| form.place.is_some());
        let can_accept = has_place && self.suggestion.problem.is_none() && self.suggestion.state != "asked";
        let offered = [
            (Choice::Accept, can_accept),
            (Choice::Correct, self.form.is_some()),
            // Nobody is there to answer for another agent.
            (Choice::Comment, self.suggestion.is_ours()),
            (Choice::Reject, true),
        ];
        offered
            .into_iter()
            .filter(|(_, is_offered)| *is_offered)
            .map(|(choice, _)| choice)
            .collect()
    }

    /// Prints it. What an agent wrote is printed escaped.
    fn print(&self, number: &str) -> Result<(), Failure> {
        let suggestion = self.suggestion;
        let say = |line: String| print(&format!("         {line}"));
        let sure = match (suggestion.state.as_str(), suggestion.sure) {
            ("asked", _) => "   (being asked again)",
            ("open", Some(false)) => "   (not sure)",
            _ => "",
        };
        print(&format!("\n{number}   {}{sure}", self.heading()))?;
        if let Some(form) = &self.form {
            let r#type = form
                .r#type
                .as_ref()
                .map_or("no type".to_owned(), |r#type| format!("{type:?}"));
            let fields = form.fields.iter().map(|(field, value)| format!("   {field}: {value}"));
            say(format!("{type}{}", fields.collect::<String>()))?;
            for link in &form.links {
                say(format!(
                    "linked from {:?}: {:?}",
                    link.from,
                    link.note.as_deref().unwrap_or_default()
                ))?;
            }
        } else {
            for change in &suggestion.changes {
                let text = |key: &str| change[key].as_str().unwrap_or_default();
                let field = change["field"]
                    .as_str()
                    .map_or(String::new(), |field| format!(" {field}"));
                let after = change.get("after").map_or(String::new(), |after| format!(": {after}"));
                say(format!("{} {:?}{field}{after}", text("kind"), text("path")))?;
            }
        }
        say(format!("why: {:?}", suggestion.why))?;
        for comment in &suggestion.comments {
            say(format!("you said: {:?}", comment.text))?;
        }
        if let Some(problem) = self.problem() {
            say(format!("it can't be done now: {problem}"))?;
        }
        Ok(())
    }
}

/// Goes over one suggestion until the person has settled or skipped it. Whether to go on to the next.
fn review_one(grove: &Tg, id: &str, number: &str) -> Result<bool, Failure> {
    // A correction that was refused, to go on from.
    let mut draft: Option<String> = None;
    loop {
        let reading = Reading::of(grove)?;
        // Settled since the list was made.
        let Some(suggestion) = reading.suggestions.iter().find(|one| one.id == id) else {
            return Ok(true);
        };
        let shown = Shown::new(&reading, suggestion);
        shown.print(number)?;
        let Some(choice) = choose(&shown.choices())? else {
            continue;
        };
        let done = match choice {
            Choice::Quit => return Ok(false),
            Choice::Skip => return Ok(true),
            Choice::Accept => grove.accept(id, &suggestion.basis).map(|()| true),
            Choice::Correct => edit(grove, &reading, &shown, &mut draft).map(|()| false),
            Choice::Comment => ask_again(grove, suggestion).map(|()| false),
            Choice::Reject => reject(grove, suggestion),
        };
        match done {
            Ok(true) => return Ok(true),
            Ok(false) => {}
            Err(failure) => print(&format!("         {}", explain(failure)?))?,
        }
    }
}

/// Has the person correct it in their editor.
fn edit(grove: &Tg, reading: &Reading, shown: &Shown, draft: &mut Option<String>) -> Result<(), Failure> {
    let form = shown.form.clone().unwrap_or_default();
    let fresh = correction::write(&form, &question::list_places(&reading.tree))?;
    let text = correction::edit(draft.as_ref().unwrap_or(&fresh))?;
    if text == fresh {
        *draft = None;
        return print("         Nothing was changed.");
    }
    *draft = Some(text.clone());
    let suggestion = shown.suggestion;
    correct(
        grove,
        reading,
        &suggestion.id,
        &suggestion.basis,
        correction::read(&text)?,
    )?;
    *draft = None;
    Ok(())
}

/// Asks the agent again with what the person says, and waits for the answer.
fn ask_again(grove: &Tg, suggestion: &Suggestion) -> Result<(), Failure> {
    let said = ask("         What should it know? (Enter to only try again) ")?.unwrap_or_default();
    let agent = agent::read(grove)?;
    let asked = grove.comment(&suggestion.id, &said)?;
    if let Some(about) = asked.about {
        run::take(grove, &agent, &about.path)?;
    }
    Ok(())
}

/// Deletes it, once the person has said so again. Whether they have.
fn reject(grove: &Tg, suggestion: &Suggestion) -> Result<bool, Failure> {
    let capture = suggestion.about.as_ref().filter(|about| about.in_inbox);
    let question = match capture {
        Some(about) => format!("Delete {} and its suggestion? This can't be undone.", about.path),
        None => "Delete the suggestion? What it is about stays as it is.".to_owned(),
    };
    let said = ask(&format!("         {question} [y/N] "))?;
    if !said.is_some_and(|said| said.trim().eq_ignore_ascii_case("y")) {
        return Ok(false);
    }
    grove.settle("reject", suggestion, &Value::Null)?;
    print("         Deleted.")?;
    Ok(true)
}

/// Why something couldn't be done, when it is about this suggestion and the person can choose again. Any other failure
/// ends the review.
fn explain(failure: Failure) -> Result<String, Failure> {
    match failure {
        Failure::Tg { code: 3 | 4, message } => Ok(Refusal::read(&message).map_or(message, Refusal::reason)),
        Failure::Unusable(why) | Failure::Refused(why) => Ok(why),
        Failure::Editor(_)
        | Failure::AgentStart(_)
        | Failure::AgentFailed(_)
        | Failure::Ollama(_)
        | Failure::NoAgent(_) => Ok(failure.to_string()),
        other => Err(other),
    }
}

impl Choice {
    /// How `list` names it.
    fn name(self) -> &'static str {
        match self {
            Choice::Accept => "accept",
            Choice::Correct => "correct",
            Choice::Comment => "comment",
            Choice::Reject => "reject",
            Choice::Skip => "skip",
            Choice::Quit => "quit",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Choice::Accept => "[a]ccept",
            Choice::Correct => "[c]orrect",
            Choice::Comment => "[t]ell it and ask again",
            Choice::Reject => "[r]eject",
            Choice::Skip => "[s]kip",
            Choice::Quit => "[q]uit",
        }
    }

    fn letter(self) -> char {
        // The one in brackets.
        self.label().chars().nth(1).unwrap_or_default()
    }
}

/// Asks what to do. `None` for what isn't one of the choices.
fn choose(offered: &[Choice]) -> Result<Option<Choice>, Failure> {
    let all: Vec<Choice> = offered.iter().copied().chain([Choice::Skip, Choice::Quit]).collect();
    let labels: Vec<&str> = all.iter().map(|choice| choice.label()).collect();
    let Some(line) = ask(&format!("         {}: ", labels.join("  ")))? else {
        return Ok(Some(Choice::Quit));
    };
    let letter = line.trim().chars().next().unwrap_or_default().to_ascii_lowercase();
    Ok(all.into_iter().find(|choice| choice.letter() == letter))
}

/// Asks for a line. `None` when there is no more input.
fn ask(question: &str) -> Result<Option<String>, Failure> {
    write!(io::stdout(), "{question}")
        .and_then(|()| io::stdout().flush())
        .map_err(Failure::Output)?;
    let mut line = String::new();
    if io::stdin().read_line(&mut line).map_err(Failure::Input)? == 0 {
        print("")?;
        return Ok(None);
    }
    Ok(Some(line))
}
