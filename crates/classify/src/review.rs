//! The person going over what the classifier did: what it filed first, then what stayed in the inbox.

use crate::graph::{Record, Refusal, Tg, Tree};
use crate::on::{FIELD, is_declared};
use crate::question::{self, Answer, INBOX};
use crate::{Failure, agent, correction, filing, print, run};
use serde_json::{Map, Value, json};
use std::io::{self, Write};

/// What is said on a record, under `classify`.
struct Said {
    state: String,
    why: String,
    answer: Option<Answer>,
    came_as: Option<String>,
    /// It was in its place already, and only its type and fields are the agent's. So is a capture that the person moved
    /// out of the inbox themselves.
    is_description: bool,
}

/// The state of a record that was filed.
pub const FILED: &str = "filed";

/// What the person makes of one record.
#[derive(Clone, Copy, PartialEq)]
enum Choice {
    Accept,
    Correct,
    Back,
    Retry,
    Skip,
    Quit,
}

/// Shows each record something is said about and does what the person chooses.
pub fn review(grove: &Tg) -> Result<(), Failure> {
    let tree = ready(grove)?;
    let paths: Vec<String> = answered(&tree).into_iter().map(|(path, _)| path).collect();
    if paths.is_empty() {
        print("Nothing to review.")?;
    }
    let count = paths.len();
    for (number, path) in (1..).zip(&paths) {
        if !review_one(grove, path, &format!("{number} of {count}"))? {
            break;
        }
    }
    let waiting = run::waiting(&grove.tree()?).len();
    if waiting > 0 {
        print(&format!(
            "{waiting} in the inbox not looked at yet. To file them: grove classify run"
        ))?;
        if let Some(why) = run::read_end(grove) {
            print(&format!("The last run ended early: {why}"))?;
        }
    }
    Ok(())
}

/// The graph, if it is set up for this.
pub fn ready(grove: &Tg) -> Result<Tree, Failure> {
    let tree = grove.tree()?;
    if !is_declared(tree.record.declares.as_ref(), FIELD) {
        return Err(Failure::NotOn);
    }
    Ok(tree)
}

/// The records to go over, each by the path the review finds it by, in the order the review goes: what was filed first,
/// then the graph's.
fn answered(tree: &Tree) -> Vec<(String, &Record)> {
    let mut found = Vec::new();
    collect_answered(tree, "/", &mut found);
    // Stable, so what was filed comes first and the order is the graph's otherwise.
    found.sort_by_key(|(_, record)| state_of(record) != FILED);
    found
}

fn state_of(record: &Record) -> &str {
    let said = record.fields.get(FIELD);
    said.and_then(|said| said["state"].as_str()).unwrap_or_default()
}

fn collect_answered<'a>(tree: &'a Tree, home: &str, found: &mut Vec<(String, &'a Record)>) {
    let record = &tree.record;
    if state_of(record) == FILED || run::is_answered(record) {
        found.push((filing::path_in(home, &record.name, record), record));
    }
    for child in &tree.children {
        collect_answered(child, &record.path, found);
    }
}

/// The records something is said about, each with its state, by a path that finds it also when a file of its name comes
/// to be beside it.
pub fn add_answered(tree: &Tree, home: &str, paths: &mut Vec<(String, String)>) {
    let mut found = Vec::new();
    collect_answered(tree, home, &mut found);
    paths.extend(
        found
            .into_iter()
            .map(|(path, record)| (path, state_of(record).to_owned())),
    );
}

/// Prints what there is to go over as JSON, in the order the review goes.
pub fn list(grove: &Tg) -> Result<(), Failure> {
    print(&format!("{:#}", Value::Array(items(grove, &ready(grove)?))))
}

/// What there is to go over, in the order the review goes.
pub fn items(grove: &Tg, tree: &Tree) -> Vec<Value> {
    let mut items = Vec::new();
    for (path, record) in answered(tree) {
        let Some(said) = read_said(record) else {
            continue;
        };
        let (r#type, shown) = shown(record, &said);
        let (name, place) = whereabouts(record, &said);
        let mut fields = Map::new();
        for (field, value) in shown {
            fields.entry(field.as_str()).or_insert_with(|| value.clone());
        }
        let mut item = json!({
            "path": path,
            "state": said.state,
            "description": said.is_description,
            "heading": heading(record, &said),
            "name": name,
            "place": place,
            "fields": fields,
            "why": said.why,
            "choices": choices(&said).into_iter().map(Choice::name).collect::<Vec<_>>(),
            "revision": record.revision,
            "file": grove.find_file(record),
        });
        if let Some(r#type) = r#type {
            item["type"] = json!(r#type);
        }
        if let Some(came_as) = &said.came_as {
            item["came_as"] = json!(came_as);
        }
        items.push(item);
    }
    items
}

/// The record's name and place: those it has, or of one in the inbox those the answer gives it. No place when none fits, or
/// there is no answer.
fn whereabouts<'a>(record: &'a Record, said: &'a Said) -> (&'a str, Option<&'a str>) {
    if said.is_description || said.state == FILED {
        return (&record.name, Some(record.home()));
    }
    let answer = said.answer.as_ref();
    let name = answer.and_then(|answer| answer.name.as_deref());
    (
        name.unwrap_or(&record.name),
        answer.and_then(|answer| answer.place.as_deref()),
    )
}

/// A record to do one thing with, read now. `what` is for the refusal: "accepted", "sent back", "tried again",
/// "corrected".
fn read_to(grove: &Tg, path: &str, what: &str, choice: Choice) -> Result<(Record, Said, Tree), Failure> {
    let tree = ready(grove)?;
    let record = grove.get(path)?;
    let refuse = |why: &str| Failure::Refused(format!("{path} can't be {what}: {why}"));
    let said = read_said(&record).ok_or_else(|| refuse("nothing is said about it"))?;
    if choices(&said).contains(&choice) {
        return Ok((record, said, tree));
    }
    Err(refuse(match (choice, said.state.as_str()) {
        (Choice::Retry, _) => "it didn't fail",
        (Choice::Accept, "failed") => "it failed",
        (Choice::Accept, _) => "no place fits it",
        _ => "it isn't filed",
    }))
}

/// Does what `a` does in the review, to the record at `revision`. The path it has then.
pub fn accept_one(grove: &Tg, path: &str, revision: &str) -> Result<String, Failure> {
    let (record, said, tree) = read_to(grove, path, "accepted", Choice::Accept)?;
    accept(grove, &tree, &record, revision, said)
}

/// Does what `b` does in the review, to the record at `revision`. The path it has then.
pub fn back_one(grove: &Tg, path: &str, revision: &str) -> Result<String, Failure> {
    let (record, said, _) = read_to(grove, path, "sent back", Choice::Back)?;
    send_back(grove, &record, revision, said, &mut |_| Ok(()))
}

/// Does what `r` does in the review, and prints what `run` prints of one record.
pub fn retry_one(grove: &Tg, path: &str) -> Result<(), Failure> {
    let (record, _, _) = read_to(grove, path, "tried again", Choice::Retry)?;
    run::take(grove, &agent::read(grove)?, &record.path).map(|_| ())
}

/// The record's path to ask the agent again about, if it failed and is at `revision` still.
pub fn find_to_retry(grove: &Tg, path: &str, revision: &str) -> Result<String, Failure> {
    let (record, _, _) = read_to(grove, path, "tried again", Choice::Retry)?;
    if record.revision != revision {
        return Err(Failure::Refused(format!("{path} has changed since it was read")));
    }
    Ok(record.path)
}

/// The text that the editor would get in the review for the record.
pub fn draft_one(grove: &Tg, path: &str) -> Result<String, Failure> {
    let (record, said, tree) = read_to(grove, path, "corrected", Choice::Correct)?;
    draft_text(&tree, &record, &said)
}

/// Settles the record as the corrected text says, to the record at `revision`. The path it has then. Text that is the
/// draft changes nothing.
pub fn correct_one(grove: &Tg, path: &str, revision: &str, text: &str) -> Result<String, Failure> {
    let (record, said, tree) = read_to(grove, path, "corrected", Choice::Correct)?;
    if text == draft_text(&tree, &record, &said)? {
        return Ok(path.to_owned());
    }
    correct_by(grove, &record, revision, text)
}

/// Goes over one record until the person has settled or skipped it. Whether to go on to the next.
fn review_one(grove: &Tg, path: &str, number: &str) -> Result<bool, Failure> {
    // A correction that was refused, to go on from, with the revision of the record it was made of.
    let mut draft: Option<(String, String)> = None;
    loop {
        let record = match grove.get(path) {
            Ok(record) => record,
            Err(failure) => {
                print(&format!("{number}   {path}: {}", explain(failure)?))?;
                return give_back(draft.take()).map(|()| true);
            }
        };
        // A draft of a record that has changed since would put back what was changed.
        if draft.as_ref().is_some_and(|(revision, _)| *revision != record.revision) {
            give_back(draft.take())?;
        }
        // Settled since the list was made.
        let Some(said) = read_said(&record) else {
            return Ok(true);
        };
        show(&record, &said, number)?;
        let Some(choice) = choose(&said)? else {
            continue;
        };
        let done = match choice {
            Choice::Quit => return Ok(false),
            Choice::Skip => return Ok(true),
            Choice::Accept => accept(grove, &grove.tree()?, &record, &record.revision, said).and_then(print_settled),
            Choice::Correct => correct(grove, &record, &said, &mut draft),
            Choice::Back => {
                let mut note = |line: &str| print(&format!("         {line}"));
                send_back(grove, &record, &record.revision, said, &mut note).and_then(print_settled)
            }
            Choice::Retry => run::take(grove, &agent::read(grove)?, &record.path).map(|_| true),
        };
        match done {
            Ok(true) => return Ok(true),
            Ok(false) => {}
            Err(failure) => print(&format!("         {}", explain(failure)?))?,
        }
    }
}

/// Prints a correction that can't be gone on with, so that what the person typed isn't lost.
fn give_back(draft: Option<(String, String)>) -> Result<(), Failure> {
    draft.map_or(Ok(()), |(_, text)| {
        print(&format!("This is what you had written:\n\n{text}"))
    })
}

/// Why something couldn't be done, when it is about this record and the person can choose again. Any other failure ends
/// the review.
fn explain(failure: Failure) -> Result<String, Failure> {
    match failure {
        Failure::Tg { code: 3 | 4, message } => Ok(Refusal::read(&message).map_or(message, Refusal::reason)),
        Failure::Unusable(why) => Ok(why),
        Failure::Editor(_)
        | Failure::AgentStart(_)
        | Failure::AgentFailed(_)
        | Failure::Ollama(_)
        | Failure::NoAgent(_) => Ok(failure.to_string()),
        other => Err(other),
    }
}

fn read_said(record: &Record) -> Option<Said> {
    let said = record.fields.get(FIELD)?;
    let text = |key: &str| said[key].as_str().map(str::to_owned);
    let why = text("why").unwrap_or_default();
    let came_as = text("came_as");
    let is_description = came_as.is_none() && !record.is_in_inbox();
    let answer = text("answer").and_then(|answer| {
        let mut answer: Map<String, Value> = serde_json::from_str(&answer).ok()?;
        answer.insert("why".to_owned(), json!(why));
        answer.insert("sure".to_owned(), json!(false));
        if is_description {
            answer.insert("place".to_owned(), json!(record.home()));
            answer.remove("name");
        }
        serde_json::from_value(Value::Object(answer)).ok()
    });
    Some(Said {
        state: text("state")?,
        why,
        answer,
        came_as,
        is_description,
    })
}

/// What is said of the record, as one line: where it came from and where it went or would go.
fn heading(record: &Record, said: &Said) -> String {
    let is_filed = said.state == "filed";
    match (&said.answer, &said.came_as) {
        _ if said.is_description => match said.state.as_str() {
            "filed" => record.path.clone(),
            "failed" => format!("{}  ->  failed", record.path),
            _ => format!("{}  ->  not sure", record.path),
        },
        _ if is_filed => {
            let came_as = said.came_as.as_ref().unwrap_or(&record.name);
            format!("{INBOX}/{came_as}  ->  {}", record.path)
        }
        (Some(answer), _) => match &answer.place {
            Some(place) => {
                let name = answer.name.as_ref().unwrap_or(&record.name);
                format!("{}  ->  perhaps {place:?} as {name:?}", record.path)
            }
            None => format!("{}  ->  no place fits", record.path),
        },
        (None, _) => format!("{}  ->  failed", record.path),
    }
}

/// The type and the fields to show: the record's, and the answer's when the record isn't filed.
fn shown<'a>(record: &'a Record, said: &'a Said) -> (Option<&'a String>, Vec<(&'a String, &'a Value)>) {
    let answer = said.answer.as_ref().filter(|_| said.state != "filed");
    let r#type = record
        .r#type
        .as_ref()
        .or(answer.and_then(|answer| answer.r#type.as_ref()));
    let fields = record.fields.iter().filter(|(field, _)| *field != FIELD);
    let fields = fields.chain(answer.into_iter().flat_map(|answer| &answer.fields));
    (r#type, fields.collect())
}

/// Prints the record as it is, or as answered when it isn't filed. The agent's words are printed escaped.
fn show(record: &Record, said: &Said, number: &str) -> Result<(), Failure> {
    let indent = "         ";
    print(&format!("\n{number}   {}", heading(record, said)))?;
    let (r#type, fields) = shown(record, said);
    let r#type = r#type.map_or("no type".to_owned(), |r#type| format!("{type:?}"));
    let fields: String = fields
        .iter()
        .map(|(field, value)| format!("   {field}: {value}"))
        .collect();
    print(&format!("{indent}{type}{fields}"))?;
    print(&format!("{indent}why: {:?}", said.why))
}

/// What can be done with the record, in the order they are offered. Skipping and quitting are the review's own.
fn choices(said: &Said) -> Vec<Choice> {
    let has_place = said.answer.as_ref().is_some_and(|answer| answer.place.is_some());
    match said.state.as_str() {
        "failed" if said.is_description => vec![Choice::Retry, Choice::Correct, Choice::Back],
        _ if said.is_description => vec![Choice::Accept, Choice::Correct, Choice::Back],
        "filed" => vec![Choice::Accept, Choice::Correct, Choice::Back],
        "failed" => vec![Choice::Retry, Choice::Correct],
        _ if has_place => vec![Choice::Accept, Choice::Correct],
        _ => vec![Choice::Correct],
    }
}

impl Choice {
    /// How the command line names it.
    fn name(self) -> &'static str {
        match self {
            Choice::Accept => "accept",
            Choice::Correct => "correct",
            Choice::Back => "back",
            Choice::Retry => "retry",
            Choice::Skip => "skip",
            Choice::Quit => "quit",
        }
    }

    fn letter(self) -> char {
        match self {
            Choice::Accept => 'a',
            Choice::Correct => 'c',
            Choice::Back => 'b',
            Choice::Retry => 'r',
            Choice::Skip => 's',
            Choice::Quit => 'q',
        }
    }
}

/// Asks what to do. `None` for what isn't one of the choices.
fn choose(said: &Said) -> Result<Option<Choice>, Failure> {
    let offered = choices(said);
    let label = |choice: &Choice| match choice {
        Choice::Accept => "[a]ccept",
        Choice::Correct => "[c]orrect",
        Choice::Retry => "[r]etry",
        Choice::Back if said.is_description => "[b]ack as it was",
        _ => "[b]ack to inbox",
    };
    let first: Vec<&str> = offered.iter().map(label).collect();
    write!(io::stdout(), "         {}  [s]kip  [q]uit: ", first.join("  "))
        .and_then(|()| io::stdout().flush())
        .map_err(Failure::Output)?;
    let mut line = String::new();
    let read = io::stdin().read_line(&mut line).map_err(Failure::Input)?;
    if read == 0 {
        print("")?;
        return Ok(Some(Choice::Quit));
    }
    let letter = line.trim().chars().next().unwrap_or_default().to_ascii_lowercase();
    let all = [Choice::Skip, Choice::Quit].into_iter().chain(offered);
    Ok(all.into_iter().find(|choice| choice.letter() == letter))
}

/// Confirms the record as it is, after filing it by its answer when it isn't filed. The path it has then.
fn accept(grove: &Tg, tree: &Tree, record: &Record, revision: &str, said: Said) -> Result<String, Failure> {
    let (Some(mut answer), true) = (said.answer, said.state != "filed") else {
        return settle(grove, record, revision, Vec::new(), &record.path);
    };
    let places = question::list_places(tree);
    filing::judge(grove, record, &places, &mut answer)?;
    let place = answer.place.as_deref().unwrap_or_default();
    let path = filing::filed_path(record, place, &answer);
    settle(grove, record, revision, filing::edits(record, &answer), &path)
}

/// The text to correct: the record as it is, or as answered when it isn't filed yet.
fn draft_text(tree: &Tree, record: &Record, said: &Said) -> Result<String, Failure> {
    let answer = said.answer.as_ref().filter(|_| said.state != "filed");
    let places = question::list_places(tree);
    match answer {
        None if said.state == "failed" && !said.is_description => {
            correction::write(record, Some(&no_answer()), &places)
        }
        answer => correction::write(record, answer, &places),
    }
}

/// Writes what the person makes of it in their editor. `false` when they changed nothing.
fn correct(grove: &Tg, record: &Record, said: &Said, draft: &mut Option<(String, String)>) -> Result<bool, Failure> {
    let fresh = draft_text(&grove.tree()?, record, said)?;
    let text = correction::edit(draft.as_ref().map_or(&fresh, |(_, text)| text))?;
    if text == fresh {
        *draft = None;
        print("         Nothing was changed.")?;
        return Ok(false);
    }
    *draft = Some((record.revision.clone(), text.clone()));
    correct_by(grove, record, &record.revision, &text).and_then(print_settled)
}

/// Settles the record as the corrected text says. The path it has then.
fn correct_by(grove: &Tg, record: &Record, revision: &str, text: &str) -> Result<String, Failure> {
    let corrected = correction::read(text)?;
    let mut filing = corrected.filing();
    filing::find_free_name(grove, record, &mut filing)?;
    let path = filing::filed_path(record, &corrected.place, &filing);
    settle(grove, record, revision, corrected.edits(record, &filing), &path)
}

fn no_answer() -> Answer {
    Answer {
        place: None,
        r#type: None,
        name: None,
        fields: Map::new(),
        why: String::new(),
        sure: false,
    }
}

/// Makes the edits as the person's, and the record an ordinary one, with nothing said on it and nothing unconfirmed.
fn settle(grove: &Tg, record: &Record, revision: &str, mut edits: Vec<Value>, path: &str) -> Result<String, Failure> {
    let target = json!({"path": path});
    edits.push(json!({"unset": target, "field": FIELD}));
    edits.push(json!({"confirm": target}));
    apply(grove, record, revision, &edits)
}

/// Puts a filed record back in the inbox under the name it came with, without what the agent wrote, and keeps the
/// answer on it. One that was only described stays where it is, with nothing said on it. A value the person changed
/// since stays, and is theirs: `note` is told of each. The path it has then.
fn send_back(
    grove: &Tg,
    record: &Record,
    revision: &str,
    said: Said,
    note: &mut dyn FnMut(&str) -> Result<(), Failure>,
) -> Result<String, Failure> {
    let answer = said.answer.unwrap_or_else(no_answer);
    let mut filing = Answer {
        place: Some(if said.is_description { record.home() } else { INBOX }.to_owned()),
        name: said.came_as,
        ..no_answer()
    };
    filing::find_free_name(grove, record, &mut filing)?;
    let path = filing::filed_path(record, filing.place.as_deref().unwrap_or_default(), &filing);
    let target = json!({"path": path});
    let mut edits = filing::edits(record, &filing);
    // What the person changed is theirs from now on.
    if !record.is_by_person("type") && answer.r#type.is_some() && record.r#type.is_some() {
        edits.push(if record.r#type == answer.r#type {
            json!({"unset": target, "field": "type"})
        } else {
            json!({"confirm": target, "field": "type"})
        });
    }
    for (field, value) in &answer.fields {
        match record.fields.get(field) {
            _ if record.is_by_person(field) => {}
            Some(now) if is_same(now, value) => edits.push(json!({"unset": target, "field": field})),
            Some(now) => {
                note(&format!("{field} stays, as it was changed since: {now}"))?;
                edits.push(json!({"confirm": target, "field": field}));
            }
            None => {}
        }
    }
    edits.push(if said.is_description {
        json!({"unset": target, "field": FIELD})
    } else {
        run::mark(record, &path, "unsure", &said.why, Some(&answer))
    });
    apply(grove, record, revision, &edits)
}

/// Whether a stored value is the one the agent gave. `grove` sorts the values of a set when it writes them, and may
/// write a number another way.
fn is_same(stored: &Value, given: &Value) -> bool {
    match (stored, given) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            let mut rest: Vec<&Value> = b.iter().collect();
            a.len() == b.len()
                && a.iter().all(|value| {
                    let found = rest.iter().position(|other| is_same(value, other));
                    found.map(|at| rest.swap_remove(at)).is_some()
                })
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, value)| b.get(key).is_some_and(|other| is_same(value, other)))
        }
        _ => stored == given,
    }
}

/// Applies the edits to the record as it was read, refused if it is not at `revision` now. The path it has then.
fn apply(grove: &Tg, record: &Record, revision: &str, edits: &[Value]) -> Result<String, Failure> {
    let revision = format!("--revision={}={revision}", record.path);
    let settled = grove.apply(edits, &["--as", "person", &revision])?;
    Ok(settled.map_or(record.path.clone(), |record| record.path))
}

/// Prints where a record went, for the person at the terminal. Then the record is settled.
fn print_settled(path: String) -> Result<bool, Failure> {
    print(&format!("         {path}"))?;
    Ok(true)
}
