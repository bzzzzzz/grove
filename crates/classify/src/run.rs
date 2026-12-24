//! Filing what waits in the inbox, and describing what is in its place already.
//!
//! The state is on the capture, so a run that stops anywhere loses nothing: what wasn't dealt with is still waiting.

use crate::agent::Agent;
use crate::graph::{Record, Refusal, Tg, Tree};
use crate::on::{FIELD, is_declared, try_agent};
use crate::question::{self, Answer, INBOX, Place};
use crate::{Failure, filing, print, tell};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

/// How long a capture has to stay the same before it is read, so a copy in progress isn't read half done.
const SETTLE: Duration = Duration::from_secs(3);

/// What became of a capture.
#[derive(Clone, Copy)]
pub enum Outcome {
    /// Or described, when it wasn't in the inbox.
    Filed,
    Unsure,
    Failed,
    /// Nothing is written on it, so it waits as before.
    Left,
}

/// Takes all that wait, and says what it left and why. An agent that can't be run ends it.
pub fn run(grove: &Tg, agent: &Agent) -> Result<(), Failure> {
    let (captures, skipped) = list_waiting(grove, &read_tree(grove)?)?;
    let mut counts = [0; 4];
    for (path, why) in &skipped {
        print(&format!("left    {path}: {why}"))?;
        counts[Outcome::Left as usize] += 1;
    }
    for path in &captures {
        counts[take(grove, agent, path)? as usize] += 1;
    }
    print_counts(counts)
}

/// Takes all that wait, and prints only how many became what, and nothing when none was taken: it is run at each change,
/// and what it prints goes to the service's log, which holds no record's name and nothing said of one.
pub fn take_waiting(grove: &Tg, agent: &Agent) -> Result<(), Failure> {
    let (captures, _) = list_waiting(grove, &read_tree(grove)?)?;
    let mut counts = [0; 4];
    let end = captures.iter().try_for_each(|path| {
        counts[file(grove, agent, path)?.0 as usize] += 1;
        Ok(())
    });
    let [filed, unsure, failed, _] = counts;
    let taken: Vec<String> = [(filed, "filed"), (unsure, "not sure"), (failed, "failed")]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, what)| format!("{count} {what}"))
        .collect();
    if !taken.is_empty() {
        print(&taken.join(", "))?;
    }
    end
}

/// Takes the capture named, also one that was answered; or describes the record named and all below it.
pub fn run_on(grove: &Tg, agent: &Agent, reference: &str) -> Result<(), Failure> {
    let tree = read_tree(grove)?;
    let named = grove.get(reference)?;
    if named.path == INBOX {
        return keep_end(grove, run(grove, agent));
    }
    if !named.is_in_inbox() {
        return describe(grove, agent, &tree, &named.path);
    }
    if named.home() != INBOX {
        return Err(Failure::NotInInbox(named.path));
    }
    let mut counts = [0; 4];
    counts[take(grove, agent, &named.path)? as usize] += 1;
    print_counts(counts)
}

/// The graph, if it is set up for this.
fn read_tree(grove: &Tg) -> Result<Tree, Failure> {
    let tree = grove.tree()?;
    if !is_declared(tree.record.declares.as_ref(), FIELD) {
        return Err(Failure::NotOn);
    }
    Ok(tree)
}

fn print_counts([filed, unsure, failed, left]: [usize; 4]) -> Result<(), Failure> {
    print(&format!(
        "{filed} filed, {unsure} not sure, {failed} failed, {left} left waiting"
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

/// Describes each record at the path and below it that has no type, and that nothing is said about yet.
fn describe(grove: &Tg, agent: &Agent, tree: &Tree, path: &str) -> Result<(), Failure> {
    let mut paths = Vec::new();
    if let Some(named) = tree.find(path) {
        add_undescribed(named, &mut paths);
        // Naming one record asks about it again.
        if paths.is_empty() && named.children.is_empty() && named.record.r#type.is_none() {
            paths.push(named.record.path.clone());
        }
    }
    if paths.is_empty() {
        return print("Nothing to describe: all there has a type, or an answer to review.");
    }
    let mut counts = [0; 4];
    for path in &paths {
        counts[take(grove, agent, path)? as usize] += 1;
    }
    let [described, unsure, failed, left] = counts;
    print(&format!(
        "{described} described, {unsure} not sure, {failed} failed, {left} left. See them with: grove classify review"
    ))
}

fn add_undescribed(tree: &Tree, paths: &mut Vec<String>) {
    let record = &tree.record;
    if record.path == INBOX {
        return;
    }
    if !record.path.is_empty() && record.r#type.is_none() && !is_answered(record) {
        paths.push(record.path.clone());
    }
    for child in &tree.children {
        add_undescribed(child, paths);
    }
}

/// Takes one capture, or describes one record that is in its place, and prints what became of it.
pub fn take(grove: &Tg, agent: &Agent, path: &str) -> Result<Outcome, Failure> {
    let (outcome, text) = file(grove, agent, path)?;
    let is_capture = path.starts_with(&format!("{INBOX}/"));
    print(&match outcome {
        Outcome::Filed if !is_capture => format!("described  {path}: {text}"),
        Outcome::Filed => format!("filed   {path} -> {text}"),
        // The agent's words are printed escaped: they may hold anything.
        Outcome::Unsure => format!("unsure  {path}: {text:?}"),
        Outcome::Failed => format!("failed  {path}: {text:?}"),
        Outcome::Left => format!("left    {path}: {text}"),
    })?;
    Ok(outcome)
}

/// A capture that isn't taken, by its path, with why.
type Skipped = (String, &'static str);

/// The paths of the captures that wait, and of those that can't be taken.
fn list_waiting(grove: &Tg, tree: &Tree) -> Result<(Vec<String>, Vec<Skipped>), Failure> {
    let before = waiting(tree);
    if before.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    thread::sleep(SETTLE);
    let tree = grove.tree()?;
    let (mut captures, mut skipped) = (Vec::new(), Vec::new());
    for now in waiting(&tree) {
        let path = now.record.path.clone();
        let is_settled = before.iter().any(|then| then.record.path == path && is_same(then, now));
        if !is_settled {
            skipped.push((path, "it is still changing"));
        } else if is_leftover(grove, &now.record) {
            skipped.push((
                path,
                "it is what was said about a file that has been moved out; delete it",
            ));
        } else {
            captures.push(path);
        }
    }
    Ok((captures, skipped))
}

/// Whether a file is the metadata of an answered capture that was moved away without it, in another app than `grove`.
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

/// The captures nothing is said about yet.
pub fn waiting(tree: &Tree) -> Vec<&Tree> {
    let inbox = tree.children.iter().find(|child| child.record.path == INBOX);
    let captures = inbox.into_iter().flat_map(|inbox| &inbox.children);
    captures.filter(|capture| !is_answered(&capture.record)).collect()
}

/// Whether something is said about the capture as it is. What was said about other content, of a file that was
/// replaced, doesn't count.
pub fn is_answered(record: &Record) -> bool {
    record.fields.get(FIELD).is_some_and(|said| match said.get("hash") {
        Some(hash) => hash.as_str() == hash_of(record),
        None => true,
    })
}

/// The hash of a file whose metadata is a file beside it, and so may be left behind by it. Not of a note, which holds
/// its own: saying something about it changes it.
fn hash_of(record: &Record) -> Option<&str> {
    let content = record.content.as_ref()?;
    let is_apart = record.children.is_empty() && content.media_type != "text/markdown";
    is_apart.then_some(content.hash.as_str())
}

/// Whether a record and all below it are as they were.
fn is_same(then: &Tree, now: &Tree) -> bool {
    then.record.revision == now.record.revision
        && then.children.len() == now.children.len()
        && then.children.iter().zip(&now.children).all(|(a, b)| is_same(a, b))
}

/// Asks about one record and writes what came of it, in one change. The text says where a capture is now, the type of a
/// record that was described, or why it wasn't done. What `grove` refuses to read or write is left as it is: the person may have moved or changed it while the agent was thinking.
pub fn file(grove: &Tg, agent: &Agent, path: &str) -> Result<(Outcome, String), Failure> {
    let left = |failure: Failure| match failure {
        Failure::Tg { code: 3 | 4, message } => {
            let why = Refusal::read(&message).map_or(message, Refusal::reason);
            Ok((Outcome::Left, why))
        }
        other => Err(other),
    };
    let capture = match grove.get(path) {
        Ok(capture) if capture.path == path => capture,
        // Moved through `grove` since it was listed, its old path leads to it.
        Ok(_) => return Ok((Outcome::Left, "it has been moved meanwhile".to_owned())),
        Err(failure) => return left(failure),
    };
    // Read again for each one, as the one before may be what this one belongs with.
    let tree = grove.tree()?;
    let places = question::list_places(&tree);
    let (outcome, why, edits) = match ask(grove, agent, &capture, &places) {
        Ok(answer) if answer.sure => {
            let mut edits = filing::edits(&capture, &answer);
            let to = answer.place.as_deref().unwrap_or_default();
            let filed = filing::filed_path(&capture, to, &answer);
            edits.push(mark(&capture, &filed, "filed", &answer.why, Some(&answer)));
            (Outcome::Filed, answer.why, edits)
        }
        Ok(answer) => {
            let edits = vec![mark(&capture, path, "unsure", &answer.why, Some(&answer))];
            (Outcome::Unsure, answer.why, edits)
        }
        Err(Failure::Unusable(why)) => {
            let edits = vec![mark(&capture, path, "failed", &why, None)];
            (Outcome::Failed, why, edits)
        }
        // It may be down, or unable to take this one, such as a document too long for it: a small file tells.
        Err(failure @ (Failure::AgentFailed(_) | Failure::Ollama(_))) => {
            if try_agent(grove, agent).is_err() {
                return Err(failure);
            }
            let why = failure.to_string();
            let edits = vec![mark(&capture, path, "failed", &why, None)];
            (Outcome::Failed, why, edits)
        }
        // It may have been moved out or deleted since it was read.
        Err(failure) => return left(failure),
    };
    // The revision is the capture's own, and says nothing of the files in a folder.
    if capture.is_in_inbox() && !capture.children.is_empty() {
        let now = grove.tree()?;
        let is_unchanged = match (tree.find(path), now.find(path)) {
            (Some(then), Some(now)) => is_same(then, now),
            _ => false,
        };
        if !is_unchanged {
            return Ok((Outcome::Left, "it changed meanwhile".to_owned()));
        }
    }
    let revision = format!("--revision={}={}", capture.path, capture.revision);
    // Held until it is told, so that no other run drops the notes in between.
    let notes = tell::Notes::read(grove);
    let asked = notes
        .as_ref()
        .map_or_else(Vec::new, |notes| notes.about(grove, &capture));
    match grove.apply(&edits, &["--as", "agent", &revision]) {
        Ok(Some(filed)) if matches!(outcome, Outcome::Filed) => {
            tell::tell(grove, &asked, outcome, &capture.name, &filed, &why);
            let is_moved = capture.is_in_inbox();
            Ok((
                outcome,
                if is_moved {
                    filed.path
                } else {
                    filed.r#type.unwrap_or_default()
                },
            ))
        }
        Ok(_) => {
            tell::tell(grove, &asked, outcome, &capture.name, &capture, &why);
            Ok((outcome, why))
        }
        Err(failure) => left(failure),
    }
}

fn ask(grove: &Tg, agent: &Agent, capture: &Record, places: &[Place]) -> Result<Answer, Failure> {
    let mut answer = filing::ask(grove, agent, capture, places)?;
    filing::judge(grove, capture, places, &mut answer)?;
    Ok(answer)
}

/// The edit that says on the capture, at the path it has by then, what became of it. The answer is one text, as its fields may be of any type.
pub fn mark(capture: &Record, path: &str, state: &str, why: &str, answer: Option<&Answer>) -> Value {
    let mut said = json!({"state": state, "why": why});
    if let Some(answer) = answer {
        let Answer {
            place,
            r#type,
            name,
            fields,
            ..
        } = answer;
        said["answer"] = json!(json!({"place": place, "type": r#type, "name": name, "fields": fields}).to_string());
    }
    // Without it, the review knows a record that was only described.
    if state == "filed" && capture.is_in_inbox() {
        said["came_as"] = json!(capture.name);
    }
    if let Some(hash) = hash_of(capture) {
        said["hash"] = json!(hash);
    }
    json!({"set": {"path": path}, "field": FIELD, "value": said})
}
