//! Suggesting where what waits in the inbox goes, and what a record in its place is.
//!
//! What was suggested is in the graph, so a run that stops anywhere loses nothing: what wasn't dealt with still waits.

use crate::agent::Agent;
use crate::form::{Form, path_of};
use crate::graph::{Record, Refusal, Suggestion, Tg, Tree};
use crate::on::{self, FIELD, try_agent};
use crate::question::{self, INBOX};
use crate::{Failure, filing, old, print, tell};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

/// How long a capture has to stay the same before it is read, so a copy in progress isn't read half done.
const SETTLE: Duration = Duration::from_secs(3);

/// The folder in the inbox where `grove` keeps suggestions.
pub const SUGGESTIONS: &str = "Inbox/Suggestions";

/// What became of a record.
#[derive(Clone, Copy)]
pub enum Outcome {
    /// There is a suggestion the agent is sure of.
    Suggested,
    /// There is one it isn't sure of, or that has no place.
    Unsure,
    Failed,
    /// Nothing is written, so it waits as before.
    Left,
}

/// A graph as a run or the review reads it.
pub struct Reading {
    pub tree: Tree,
    pub suggestions: Vec<Suggestion>,
}

impl Reading {
    /// Refused when the graph isn't set up for the classifier.
    pub fn new(grove: &Tg) -> Result<Reading, Failure> {
        let reading = Reading::of(grove)?;
        if !on::is_on(&reading.tree) {
            return Err(Failure::NotOn);
        }
        Ok(reading)
    }

    /// Any graph: others make suggestions too.
    pub fn of(grove: &Tg) -> Result<Reading, Failure> {
        Ok(Reading {
            tree: grove.tree()?,
            suggestions: grove.suggestions()?,
        })
    }

    pub fn find_about(&self, path: &str) -> Option<&Suggestion> {
        self.suggestions.iter().find(|one| one.is_about(path))
    }

    /// The captures to ask about: nothing is suggested about them, or was about other content.
    pub fn waiting(&self) -> Vec<&Tree> {
        let inbox = self.tree.children.iter().find(|child| child.record.path == INBOX);
        let captures = inbox.into_iter().flat_map(|inbox| &inbox.children);
        let waits = |capture: &&Tree| {
            let about = self.find_about(&path_of(&capture.record));
            capture.record.path != SUGGESTIONS
                && about.is_none_or(|one| one.is_ours() && one.about.as_ref().is_some_and(|about| about.changed))
        };
        captures.filter(waits).collect()
    }

    /// The suggestions the person has answered.
    fn asked(&self) -> impl Iterator<Item = &Suggestion> {
        self.suggestions
            .iter()
            .filter(|one| one.is_ours() && one.state == "asked")
    }
}

/// Takes what `grove` refused as nothing done: the person may have moved or changed the record meanwhile.
pub fn pass_over(done: Result<(), Failure>) -> Result<(), Failure> {
    match done {
        Err(Failure::Tg { code: 3 | 4, .. }) => Ok(()),
        other => other,
    }
}

/// Reads the graph, and puts the classifier's own suggestions in order first.
fn prepare(grove: &Tg) -> Result<Reading, Failure> {
    let mut reading = Reading::new(grove)?;
    if old::is_said(&reading.tree) {
        old::take_over(grove, &reading.tree)?;
        reading = Reading::new(grove)?;
    }
    let mut is_changed = false;
    for suggestion in reading.suggestions.iter().filter(|one| one.is_ours()) {
        if is_orphan(suggestion) {
            // What it is about isn't in the inbox, so only the suggestion goes.
            pass_over(grove.settle("reject", suggestion, &Value::Null).map(|_| ()))?;
            is_changed = true;
        } else if suggestion.problem.is_some() {
            is_changed |= rename(grove, &reading, suggestion)?;
        }
    }
    if is_changed { Reading::new(grove) } else { Ok(reading) }
}

/// Whether the person has dealt with what it is about by hand: deleted it, or taken it out of the inbox.
fn is_orphan(suggestion: &Suggestion) -> bool {
    let Some(about) = &suggestion.about else {
        return false;
    };
    let was_capture = || {
        let mut named = suggestion.edits.iter().flat_map(|edit| [&edit["move"], &edit["set"]]);
        suggestion.edits.is_empty()
            || named.any(|named| named["path"].as_str().is_some_and(|path| path.starts_with("Inbox/")))
    };
    about.gone || (!about.in_inbox && was_capture())
}

/// Gives it another name when another record has got the one it suggests. Whether it did.
fn rename(grove: &Tg, reading: &Reading, suggestion: &Suggestion) -> Result<bool, Failure> {
    let record = suggestion
        .about
        .as_ref()
        .and_then(|about| reading.tree.find_record(&about.path));
    let form = record.and_then(|record| Some((record, Form::read(record, &suggestion.edits)?)));
    let Some((record, mut form)) = form.filter(|(_, form)| form.place.is_some()) else {
        return Ok(false);
    };
    let wanted = form.name.clone();
    form.find_new_folders(&reading.tree);
    match filing::find_free_name(grove, record, &mut form) {
        // It can't be accepted for another reason, which the person is shown.
        Err(Failure::Unusable(_)) => return Ok(false),
        other => other?,
    }
    if form.name == wanted {
        return Ok(false);
    }
    let draft = json!({"edits": form.edits(record), "title": form.name, "state": suggestion.state});
    pass_over(grove.settle("revise", suggestion, &draft).map(|_| ()))?;
    Ok(true)
}

/// Takes all that wait, and says what it left and why. An agent that can't be run ends it.
pub fn run(grove: &Tg, agent: &Agent) -> Result<(), Failure> {
    let (paths, skipped) = list_work(grove)?;
    let mut counts = [0; 4];
    for (path, why) in &skipped {
        print(&format!("left    {path}: {why}"))?;
        counts[Outcome::Left as usize] += 1;
    }
    for path in &paths {
        counts[take(grove, agent, path)? as usize] += 1;
    }
    print_counts(counts)
}

/// Takes all that wait, and prints only how many became what, and nothing when none was taken: it is run at each change,
/// and what it prints goes to the service's log, which holds no record's name and nothing said of one.
pub fn take_waiting(grove: &Tg, agent: &Agent) -> Result<(), Failure> {
    let (paths, _) = list_work(grove)?;
    let mut counts = [0; 4];
    let end = paths.iter().try_for_each(|path| {
        counts[file(grove, agent, path)?.0 as usize] += 1;
        Ok(())
    });
    let [suggested, unsure, failed, _] = counts;
    let taken: Vec<String> = [(suggested, "suggested"), (unsure, "not sure"), (failed, "failed")]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, what)| format!("{count} {what}"))
        .collect();
    if !taken.is_empty() {
        print(&taken.join(", "))?;
    }
    end
}

/// Takes the capture named, also one there is a suggestion about; or describes the record named and all below it.
pub fn run_on(grove: &Tg, agent: &Agent, reference: &str) -> Result<(), Failure> {
    let reading = prepare(grove)?;
    let named = grove.get(reference)?;
    if named.path == INBOX {
        return keep_end(grove, run(grove, agent));
    }
    if !named.is_in_inbox() {
        return describe(grove, agent, &reading, &named.path);
    }
    if named.home() != INBOX || named.path == SUGGESTIONS {
        return Err(Failure::NotInInbox(named.path));
    }
    let mut counts = [0; 4];
    counts[take(grove, agent, &path_of(&named))? as usize] += 1;
    print_counts(counts)
}

fn print_counts([suggested, unsure, failed, left]: [usize; 4]) -> Result<(), Failure> {
    print(&format!(
        "{suggested} suggested, {unsure} not sure, {failed} failed, {left} left waiting"
    ))
}

/// Where a run over the inbox that failed leaves why, for the review: nobody may have been there to read it. It is in
/// `grove`'s own folder for what isn't the graph's.
fn end_file(grove: &Tg) -> PathBuf {
    grove.root.join(".typed-graph/classify-last-run")
}

/// Keeps why a run over the inbox failed, until one doesn't. And drops what nobody will be told any more.
pub fn keep_end(grove: &Tg, end: Result<(), Failure>) -> Result<(), Failure> {
    // A help to the person only, so failing to keep it is no reason to fail.
    let _ = match &end {
        Ok(()) => fs::remove_file(end_file(grove)),
        Err(failure) => fs::write(end_file(grove), failure.to_string()),
    };
    tell::drop_settled(grove);
    end
}

/// Why the last run over the inbox failed, if it did.
pub fn read_end(grove: &Tg) -> Option<String> {
    let why = fs::read_to_string(end_file(grove)).ok()?;
    // It holds what the agent printed, which may be anything.
    let is_shown = |c: char| c == '\n' || !c.is_control();
    Some(
        why.chars()
            .map(|c| if is_shown(c) { c } else { char::REPLACEMENT_CHARACTER })
            .collect(),
    )
}

/// Describes each record at the path and below it that has no type, and that nothing is suggested about yet.
fn describe(grove: &Tg, agent: &Agent, reading: &Reading, path: &str) -> Result<(), Failure> {
    let mut paths = Vec::new();
    if let Some(named) = reading.tree.find(path) {
        add_undescribed(reading, named, &mut paths);
        // Naming one record asks about it again.
        if paths.is_empty() && named.children.is_empty() && named.record.r#type.is_none() {
            paths.push(path_of(&named.record));
        }
    }
    if paths.is_empty() {
        return print("Nothing to describe: all there has a type, or a suggestion to go over.");
    }
    let mut counts = [0; 4];
    for path in &paths {
        counts[take(grove, agent, path)? as usize] += 1;
    }
    print_counts(counts)?;
    print("Go over them with: grove classify review")
}

fn add_undescribed(reading: &Reading, tree: &Tree, paths: &mut Vec<String>) {
    let record = &tree.record;
    if record.path == INBOX {
        return;
    }
    let path = path_of(record);
    if !record.path.is_empty() && record.r#type.is_none() && reading.find_about(&path).is_none() {
        paths.push(path);
    }
    for child in &tree.children {
        add_undescribed(reading, child, paths);
    }
}

/// Takes one record, and prints what became of it.
pub fn take(grove: &Tg, agent: &Agent, path: &str) -> Result<Outcome, Failure> {
    let (outcome, text) = file(grove, agent, path)?;
    // The agent's words are printed escaped: they may hold anything.
    print(&match outcome {
        Outcome::Suggested => format!("suggested  {path} -> {text}"),
        Outcome::Unsure => format!("unsure  {path}: {text:?}"),
        Outcome::Failed => format!("failed  {path}: {text:?}"),
        Outcome::Left => format!("left    {path}: {text}"),
    })?;
    Ok(outcome)
}

/// A capture that isn't taken, by its path, with why.
type Skipped = (String, &'static str);

/// The paths of what there is to ask about: what the person has answered, and the captures that wait. And of the
/// captures that can't be taken.
fn list_work(grove: &Tg) -> Result<(Vec<String>, Vec<Skipped>), Failure> {
    let before = prepare(grove)?;
    let mut paths: Vec<String> = before
        .asked()
        .filter_map(|one| one.about.as_ref().map(|about| about.path.clone()))
        .collect();
    let mut skipped = Vec::new();
    let waiting = before.waiting();
    if waiting.is_empty() {
        return Ok((paths, skipped));
    }
    thread::sleep(SETTLE);
    let now = Reading::new(grove)?;
    for capture in now.waiting() {
        let path = path_of(&capture.record);
        let is_settled = waiting
            .iter()
            .any(|then| path_of(&then.record) == path && is_same(then, capture));
        if paths.contains(&path) {
            continue;
        }
        if !is_settled {
            skipped.push((path, "it is still changing"));
        } else if is_leftover(grove, &capture.record) {
            skipped.push((
                path,
                "it is what was said about a file that has been moved out; delete it",
            ));
        } else {
            paths.push(path);
        }
    }
    Ok((paths, skipped))
}

/// Whether a file is the metadata of a capture that was answered before there were suggestions, and was moved away without
/// it, in another app than `grove`.
fn is_leftover(grove: &Tg, record: &Record) -> bool {
    let is_toml = record
        .content
        .as_ref()
        .is_some_and(|content| content.extension == "toml");
    is_toml
        && fs::read_to_string(grove.find_file(record))
            .ok()
            .and_then(|text| text.parse::<toml::Table>().ok())
            .is_some_and(|metadata| metadata.contains_key(FIELD))
}

/// Whether a record and all below it are as they were.
fn is_same(then: &Tree, now: &Tree) -> bool {
    then.record.revision == now.record.revision
        && then.children.len() == now.children.len()
        && then.children.iter().zip(&now.children).all(|(a, b)| is_same(a, b))
}

/// What `grove suggest` and `revise` take.
pub fn draft(record: &Record, title: &str, why: &str, edits: &[Value], sure: bool, state: &str) -> Value {
    json!({"about": path_of(record), "title": title, "why": why, "edits": edits, "sure": sure, "state": state})
}

/// Asks about one record and keeps what came of it as a suggestion, in the place of the one there is. The text says where
/// it would go, or why it wasn't done. What `grove` refuses to read or write is left as it is: the person may have moved
/// or changed it while the agent was thinking.
pub fn file(grove: &Tg, agent: &Agent, path: &str) -> Result<(Outcome, String), Failure> {
    let left = |failure: Failure| match failure {
        Failure::Tg { code: 3 | 4, message } => {
            let why = Refusal::read(&message).map_or(message, Refusal::reason);
            Ok((Outcome::Left, why))
        }
        other => Err(other),
    };
    let capture = match grove.get(path) {
        Ok(capture) if path_of(&capture) == path => capture,
        // Moved through `grove` since it was listed, its old path leads to it.
        Ok(_) => return Ok((Outcome::Left, "it has been moved meanwhile".to_owned())),
        Err(failure) => return left(failure),
    };
    // Read again for each one, as the one before may be what this one belongs with.
    let reading = Reading::new(grove)?;
    let again = reading.find_about(path);
    if again.is_some_and(|again| !again.is_ours()) {
        return Ok((Outcome::Left, "there is another's suggestion about it".to_owned()));
    }
    let places = question::list_places(&reading.tree);
    let answered = filing::ask(grove, agent, &capture, &places, &reading.suggestions, again)
        .and_then(|answer| Ok((filing::judge(grove, &capture, &reading.tree, &answer)?, answer)));
    let (outcome, why, draft) = match answered {
        Ok((form, answer)) => {
            let edits = form.edits(&capture);
            // Of a record in its place, all but the edit that confirms it.
            if !capture.is_in_inbox() && edits.len() < 2 {
                return Ok((Outcome::Left, "there is nothing to say of it".to_owned()));
            }
            let outcome = if answer.sure {
                Outcome::Suggested
            } else {
                Outcome::Unsure
            };
            let draft = draft(&capture, &form.name, &answer.why, &edits, answer.sure, "open");
            let text = match (outcome, form.path(&capture)) {
                (Outcome::Suggested, Some(path)) => path,
                _ => answer.why.clone(),
            };
            (outcome, text, draft)
        }
        Err(failure) => {
            let why = match failure {
                Failure::Unusable(why) => why,
                // It may be down, or unable to take this one, such as a document too long for it: a small file tells.
                Failure::AgentFailed(_) | Failure::Ollama(_) if try_agent(grove, agent).is_ok() => failure.to_string(),
                // It may have been moved out or deleted since it was read.
                other => return left(other),
            };
            // Nothing the person asked for: it is said in Terminal, where they are.
            if !capture.is_in_inbox() && again.is_none() {
                return Ok((Outcome::Failed, why));
            }
            // What was suggested before stays, if it can still be done.
            let edits = again
                .filter(|again| again.problem.is_none())
                .map(|again| again.edits.clone());
            let title = again.map_or(&capture.name, |again| &again.title);
            let draft = draft(&capture, title, &why, &edits.unwrap_or_default(), false, "failed");
            (Outcome::Failed, why, draft)
        }
    };
    // Each was asked for minutes, maybe. A suggestion there is stands for the capture as it was, and else the graph is
    // read again.
    if again.is_none() {
        let now = grove.tree()?;
        let is_unchanged = match (reading.tree.find(&capture.path), now.find(&capture.path)) {
            (Some(then), Some(now)) => is_same(then, now),
            _ => false,
        };
        if !is_unchanged {
            return Ok((Outcome::Left, "it changed meanwhile".to_owned()));
        }
    }
    // Held until it is told, so that no other run drops the notes in between.
    let notes = tell::Notes::read(grove);
    let asked = notes
        .as_ref()
        .map_or_else(Vec::new, |notes| notes.about(grove, &capture));
    let kept = match again {
        Some(again) => grove.settle("revise", again, &draft),
        None => grove.suggest(&draft),
    };
    match kept {
        Ok(_) => {
            tell::tell(grove, &asked, outcome, &capture, &why);
            Ok((outcome, why))
        }
        Err(failure) => left(failure),
    }
}
