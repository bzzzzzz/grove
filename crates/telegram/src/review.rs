//! Going over filings in the chat: the buttons under a message, what a press does, and `/review`.
//!
//! The graph is known only through `grove classify`, which is run as `GROVE_BIN` does.

use crate::api::{Api, ApiError, CallbackQuery};
use crate::config::Bot;
use crate::follow::{self, Followed};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::mpsc::Sender;
use std::time::Instant;

/// What a press of a button from before the bot restarted says.
const OLD_BUTTON: &str = "This button is from before the bot restarted. Send /review to go over it.";

/// One record to go over, as `grove classify list` gives it.
#[derive(Debug, Deserialize)]
pub struct Item {
    pub path: String,
    heading: String,
    r#type: Option<String>,
    #[serde(default)]
    fields: Value,
    #[serde(default)]
    why: String,
    choices: Vec<String>,
    revision: String,
}

/// What a button does.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Step {
    Accept,
    Back,
    Retry,
    Skip,
}

impl Step {
    pub fn label(self) -> &'static str {
        match self {
            Step::Accept => "Accept",
            Step::Back => "Send back",
            Step::Retry => "Try again",
            Step::Skip => "Skip",
        }
    }
}

/// The buttons a record's choices give, in their order. Correcting is done on the Mac.
pub fn steps(item: &Item) -> Vec<Step> {
    item.choices
        .iter()
        .filter_map(|choice| match choice.as_str() {
            "accept" => Some(Step::Accept),
            "back" => Some(Step::Back),
            "retry" => Some(Step::Retry),
            _ => None,
        })
        .collect()
}

/// A record as a message says it: where it goes, what it is, and why.
pub fn record_text(graph: &str, item: &Item) -> String {
    let mut text = format!("{graph}: {}", item.heading);
    if let Some(r#type) = &item.r#type {
        text.push_str(&format!("\n{}", r#type));
        if let Some(description) = item.fields["description"].as_str().filter(|text| !text.is_empty()) {
            text.push_str(&format!(" · \"{description}\""));
        }
    }
    if let Some(why) = item.why.lines().next().filter(|why| !why.is_empty()) {
        text.push_str(&format!("\n{why}"));
    }
    text
}

/// What a button stands for.
#[derive(Debug, Clone)]
struct Entry {
    root: PathBuf,
    graph: String,
    path: String,
    revision: String,
    step: Step,
    chat: i64,
    /// The bot's message that carries the button.
    message: i64,
    /// What that message says.
    text: String,
    review: bool,
    /// The message the notice after a new try answers.
    after_retry: i64,
}

#[derive(Default)]
struct Buttons {
    last: u64,
    entries: HashMap<u64, Entry>,
}

/// The buttons the bot has made, by the number their press brings back. Shared by the follower and the poll, and kept
/// until the bot ends.
#[derive(Default)]
pub struct Registry(Mutex<Buttons>);

/// What the bot says to go over a record, and where.
pub struct Target<'a> {
    pub root: &'a Path,
    pub graph: &'a str,
    pub chat: i64,
    pub reply_to: Option<i64>,
    /// The capture's message, for the notice after a new try. A message of `/review` answers itself.
    pub capture: Option<i64>,
    /// Whether it is a message of `/review`, which has Skip.
    pub review: bool,
}

/// What the poll keeps while it runs: the buttons, and the records skipped in `/review`.
pub struct Review<'a> {
    pub registry: &'a Registry,
    pub skipped: HashSet<String>,
}

/// Sends `text` with the buttons of `item`, and returns the message's id.
pub fn send(api: &Api, registry: &Registry, target: &Target, item: &Item, text: &str) -> Result<i64, ApiError> {
    let mut steps = steps(item);
    if target.review {
        steps.push(Step::Skip);
    }
    // Held while sending, so that a press of a button finds it.
    let mut buttons = registry.0.lock().expect("the registry's lock");
    let first = buttons.last;
    buttons.last += steps.len() as u64;
    let labelled: Vec<(String, String)> = steps
        .iter()
        .zip(first + 1..)
        .map(|(step, id)| (step.label().to_owned(), id.to_string()))
        .collect();
    let message = api.send_message(target.chat, text, target.reply_to, &labelled)?;
    for (step, id) in steps.into_iter().zip(first + 1..) {
        buttons.entries.insert(
            id,
            Entry {
                root: target.root.to_path_buf(),
                graph: target.graph.to_owned(),
                path: item.path.clone(),
                revision: item.revision.clone(),
                step,
                chat: target.chat,
                message,
                text: text.to_owned(),
                review: target.review,
                after_retry: target.capture.unwrap_or(message),
            },
        );
    }
    Ok(message)
}

/// Whether `item` is the record at `path`, as `grove get` names it: `list` adds the extension of a file.
pub fn is_at(item: &Item, path: &str) -> bool {
    item.path == path || item.path.strip_prefix(path).is_some_and(|rest| rest.starts_with('.'))
}

/// What `grove classify` printed for `args` in the graph, or why not in a sentence.
fn classify(grove: &Path, root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let output = Command::new(grove)
        .arg("--graph")
        .arg(root)
        .arg("classify")
        .args(args)
        .output()
        .map_err(|error| format!("cannot run {}: {error}", grove.display()))?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let said = said.trim();
    let said = said.strip_prefix("grove classify: ").unwrap_or(said);
    Err(said.strip_prefix("grove: ").unwrap_or(said).to_owned())
}

/// What is to go over in the graph, in the order of the review.
pub fn list(grove: &Path, root: &Path) -> Result<Vec<Item>, String> {
    let out = classify(grove, root, &["list"])?;
    serde_json::from_slice(&out).map_err(|error| format!("cannot read what grove classify list printed: {error}"))
}

/// Telegram saying no to an answer would otherwise be asked again for ever: it is logged and the update is confirmed.
fn tolerate<T>(result: Result<T, ApiError>) -> Result<Option<T>, ApiError> {
    match result {
        Err(ApiError::Refused(_)) => {
            println!("Telegram refused an answer");
            Ok(None)
        }
        other => other.map(Some),
    }
}

fn say(api: &Api, chat: i64, text: &str) -> Result<(), ApiError> {
    tolerate(api.send_message(chat, text, None, &[])).map(|_| ())
}

/// `/review`: starts over, and shows the first record.
pub fn start(api: &Api, bot: &Bot, grove: &Path, review: &mut Review, chat: i64) -> Result<(), ApiError> {
    review.skipped.clear();
    show_next(api, bot, grove, review, chat)
}

/// Shows the first record that isn't skipped, with its buttons and Skip.
fn show_next(api: &Api, bot: &Bot, grove: &Path, review: &Review, chat: i64) -> Result<(), ApiError> {
    let graph = bot.graph_name();
    let items = match list(grove, bot.graph()) {
        Ok(items) => items,
        Err(why) => return say(api, chat, &format!("Can't go over {graph} now: {why}")),
    };
    let Some(item) = items.iter().find(|item| !review.skipped.contains(&item.path)) else {
        return say(api, chat, "Nothing to go over");
    };
    let target = Target {
        root: bot.graph(),
        graph: &graph,
        chat,
        reply_to: None,
        capture: None,
        review: true,
    };
    tolerate(send(api, review.registry, &target, item, &record_text(&graph, item))).map(|_| ())
}

/// Takes a press of a button from the owner.
pub fn press(
    api: &Api,
    bot: &Bot,
    grove: &Path,
    follow: &Sender<Followed>,
    review: &mut Review,
    query: &CallbackQuery,
    data: &str,
) -> Result<(), ApiError> {
    // Ids count from 1 in each run, so a button of an earlier run may have the id of a new one: it is old unless it is
    // on the message that carries the new one.
    let here = query
        .message
        .as_ref()
        .map(|message| (message.chat.id, message.message_id));
    let entry = data
        .parse::<u64>()
        .ok()
        .and_then(|id| {
            review
                .registry
                .0
                .lock()
                .expect("the registry's lock")
                .entries
                .get(&id)
                .cloned()
        })
        .filter(|entry| here == Some((entry.chat, entry.message)));
    let Some(entry) = entry else {
        println!("a press on an old button");
        return tolerate(api.answer_callback_query(&query.id, Some(OLD_BUTTON), true)).map(|_| ());
    };
    tolerate(api.answer_callback_query(&query.id, None, false))?;
    let edit = |suffix: &str| {
        tolerate(api.edit_message_text(entry.chat, entry.message, &format!("{}{suffix}", entry.text))).map(|_| ())
    };
    if entry.step == Step::Skip {
        review.skipped.insert(entry.path.clone());
        edit("\n\nSkipped")?;
        return show_next(api, bot, grove, review, entry.chat);
    }
    if entry.step == Step::Retry {
        edit("\n\nTrying again")?;
    }
    let args: Vec<&str> = match entry.step {
        Step::Accept => vec!["accept", &entry.path, "--revision", &entry.revision],
        Step::Back => vec!["back", &entry.path, "--revision", &entry.revision],
        _ => vec!["retry", &entry.path],
    };
    // The step is done or refused by now: Telegram being out of reach for what follows must not have the press asked
    // again, which would run the step again.
    let said = match classify(grove, &entry.root, &args) {
        Err(why) => return after_step(refused(api, grove, review, &entry, &why)),
        Ok(_) => match entry.step {
            Step::Accept => {
                println!("accepted a filing");
                edit("\n\nAccepted")
            }
            Step::Back => {
                println!("sent a filing back");
                edit("\n\nSent back to the inbox")
            }
            _ => {
                println!("tried a filing again");
                // A message of `/review` shows the record again itself, below.
                if !entry.review {
                    // The follower asks about it and answers the message the first notice answered.
                    let _ = follow.send(Followed {
                        root: entry.root.clone(),
                        graph: entry.graph.clone(),
                        path: entry.path.clone(),
                        chat: entry.chat,
                        message: entry.after_retry,
                        until: Instant::now() + follow::FOR,
                    });
                }
                Ok(())
            }
        },
    };
    if entry.review {
        return after_step(said.and_then(|()| show_next(api, bot, grove, review, entry.chat)));
    }
    after_step(said)
}

/// A network fault after a step was taken is logged and left: the press is confirmed.
fn after_step(result: Result<(), ApiError>) -> Result<(), ApiError> {
    match result {
        Err(ApiError::Network(_)) => {
            println!("an answer after a step was not sent");
            Ok(())
        }
        other => other,
    }
}

/// A step grove didn't do: says so on the message, and sends the record as it is now.
fn refused(api: &Api, grove: &Path, review: &Review, entry: &Entry, why: &str) -> Result<(), ApiError> {
    println!("a step was refused");
    tolerate(api.edit_message_text(entry.chat, entry.message, &format!("{}\n\nNot done: {why}", entry.text)))?;
    let item = list(grove, &entry.root)
        .ok()
        .and_then(|items| items.into_iter().find(|item| item.path == entry.path));
    let Some(item) = item else {
        let reply = Some(entry.message);
        return tolerate(api.send_message(entry.chat, "Nothing to go over for it now", reply, &[])).map(|_| ());
    };
    let target = Target {
        root: &entry.root,
        graph: &entry.graph,
        chat: entry.chat,
        reply_to: Some(entry.message),
        capture: (!entry.review).then_some(entry.after_retry),
        review: entry.review,
    };
    tolerate(send(
        api,
        review.registry,
        &target,
        &item,
        &record_text(&entry.graph, &item),
    ))
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;
    use serde_json::json;

    fn item(extra: Value) -> Item {
        let mut item = json!({
            "path": "Inbox/a", "heading": "Inbox/a  ->  Crafts/a", "choices": ["accept", "back"], "revision": "r1",
        });
        item.as_object_mut()
            .expect("an object")
            .extend(extra.as_object().expect("an object").clone());
        serde_json::from_value(item).expect("an item")
    }

    fn labels(choices: Value) -> Vec<&'static str> {
        steps(&item(json!({"choices": choices})))
            .into_iter()
            .map(Step::label)
            .collect()
    }

    #[gtest]
    fn accept_and_back_are_buttons_and_correct_is_not() {
        expect_eq!(labels(json!(["accept", "correct", "back"])), ["Accept", "Send back"]);
    }

    #[gtest]
    fn retry_is_a_button() {
        expect_eq!(labels(json!(["retry", "correct"])), ["Try again"]);
    }

    #[gtest]
    fn correct_alone_gives_no_button() {
        expect_eq!(labels(json!(["correct"])), Vec::<&str>::new());
    }

    #[gtest]
    fn a_record_with_a_type_and_a_description_says_both() {
        let item = item(json!({"type": "Receipt", "fields": {"description": "for the mask"}, "why": "Fits Crafts."}));

        expect_eq!(
            record_text("Life", &item),
            "Life: Inbox/a  ->  Crafts/a\nReceipt · \"for the mask\"\nFits Crafts."
        );
    }

    #[gtest]
    fn a_record_without_a_type_has_no_type_line() {
        let item = item(json!({"fields": {"description": "for the mask"}}));

        expect_eq!(record_text("Life", &item), "Life: Inbox/a  ->  Crafts/a");
    }

    #[gtest]
    fn the_first_line_of_why_is_said() {
        let item = item(json!({"type": "Receipt", "why": "Two places fit.\nSecond line."}));

        expect_eq!(
            record_text("Life", &item),
            "Life: Inbox/a  ->  Crafts/a\nReceipt\nTwo places fit."
        );
    }
}
