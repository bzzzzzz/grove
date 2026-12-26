//! Going over suggestions in the chat: the buttons under a message, what a press or a reply does, and `/review`.
//!
//! What there is to go over is `grove classify list`, which says it in words, and each step is one of
//! `grove suggestions`. Both are run as `GROVE_BIN` does.

use crate::api::{Api, ApiError, CallbackQuery};
use crate::config::Bot;
use crate::follow::{self, Followed};
use crate::serve::run;
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

/// What a press of a button from before the bot restarted says.
const OLD_BUTTON: &str = "This button is from before the bot restarted. Send /review to go over it.";

/// One suggestion to go over, as `grove classify list` gives it.
#[derive(Debug, Clone, Deserialize)]
pub struct Item {
    id: String,
    /// What was read of it: a step on anything else is refused.
    basis: String,
    /// What it is about, with the extension of a file.
    path: String,
    state: String,
    sure: Option<bool>,
    heading: String,
    #[serde(default)]
    why: String,
    /// `None` when it isn't a filing.
    form: Option<Form>,
    about: Option<About>,
    choices: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct Form {
    r#type: Option<String>,
    #[serde(default)]
    fields: Value,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct About {
    in_inbox: bool,
}

impl Item {
    /// Whether it is about the record at `path`, as `grove get` names it, without the extension of a file.
    pub fn is_about(&self, path: &str) -> bool {
        let rest = self.path.strip_prefix(path);
        rest.is_some_and(|rest| rest.is_empty() || (rest.starts_with('.') && !rest.contains('/')))
    }

    /// Whether an answer is awaited, so there is nothing to go over yet.
    pub fn is_asked(&self) -> bool {
        self.state == "asked"
    }

    fn offers(&self, choice: &str) -> bool {
        self.choices.iter().any(|offered| offered == choice)
    }

    /// The buttons it has, in their order. Correcting is done on the page.
    fn steps(&self) -> Vec<Step> {
        let steps = [
            ("accept", Step::Accept),
            ("comment", Step::Retry),
            ("reject", Step::Reject),
        ];
        let offered = steps.into_iter().filter(|(choice, _)| self.offers(choice));
        offered.map(|(_, step)| step).collect()
    }

    /// It as a message says it: where it goes, what it is, and why.
    fn text(&self, graph: &str) -> String {
        let mut text = format!("{graph}: {}", self.heading);
        if self.state == "open" && self.sure == Some(false) {
            text.push_str("\nNot sure");
        }
        if let Some(r#type) = self.form.as_ref().and_then(|form| form.r#type.as_ref()) {
            text.push_str(&format!("\n{type}"));
        }
        let description = self.form.as_ref().and_then(|form| form.fields["description"].as_str());
        if let Some(description) = description.filter(|said| !said.is_empty()) {
            text.push_str(&format!("\n\"{description}\""));
        }
        if let Some(why) = self.why.lines().next().filter(|why| !why.is_empty()) {
            text.push_str(&format!("\n{why}"));
        }
        if self.offers("comment") {
            text.push_str("\n\nReply to say what should be different");
        }
        text
    }

    /// What rejecting it does, as a question.
    fn rejection(&self) -> String {
        if self.about.as_ref().is_some_and(|about| about.in_inbox) {
            return format!("Delete {} and its suggestion? This can't be undone.", self.path);
        }
        "Delete this suggestion? What it is about stays as it is.".to_owned()
    }
}

/// What a button does.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Step {
    Accept,
    Retry,
    /// Asks whether to delete it.
    Reject,
    Delete,
    Keep,
    Skip,
}

impl Step {
    fn label(self) -> &'static str {
        match self {
            Step::Accept => "Accept",
            Step::Retry => "Try again",
            Step::Reject => "Reject",
            Step::Delete => "Delete",
            Step::Keep => "Keep",
            Step::Skip => "Skip",
        }
    }
}

/// A message of the bot that shows a suggestion.
#[derive(Debug, Clone)]
struct Shown {
    root: PathBuf,
    graph: String,
    item: Item,
    chat: i64,
    message: i64,
    review: bool,
    /// The message the notice after a new try answers.
    after_retry: i64,
}

impl Shown {
    /// The buttons under the suggestion.
    fn steps(&self) -> Vec<Step> {
        steps(&self.item, self.review)
    }

    fn text(&self) -> String {
        self.item.text(&self.graph)
    }
}

fn steps(item: &Item, review: bool) -> Vec<Step> {
    let mut steps = item.steps();
    if review {
        steps.push(Step::Skip);
    }
    steps
}

#[derive(Default)]
struct Messages {
    /// The number of the last button.
    last: u64,
    /// What each button does, and the chat and message it is on.
    buttons: HashMap<u64, (Step, (i64, i64))>,
    shown: HashMap<(i64, i64), Shown>,
}

impl Messages {
    /// Numbers for the buttons, and the buttons as Telegram takes them.
    fn number(&mut self, steps: &[Step]) -> (u64, Vec<(String, String)>) {
        let first = self.last + 1;
        self.last += steps.len() as u64;
        let labelled = steps.iter().zip(first..);
        let labelled = labelled.map(|(step, id)| (step.label().to_owned(), id.to_string()));
        (first, labelled.collect())
    }

    fn keep(&mut self, first: u64, steps: &[Step], at: (i64, i64)) {
        let numbered = (first..).zip(steps);
        self.buttons.extend(numbered.map(|(id, step)| (id, (*step, at))));
    }
}

/// The suggestions the bot has shown, with the buttons under them by the number their press brings back. Shared by the
/// follower and the poll, and kept until the bot ends.
#[derive(Default)]
pub struct Registry(Mutex<Messages>);

impl Registry {
    fn lock(&self) -> MutexGuard<'_, Messages> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Where the bot shows a suggestion.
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

/// What the poll keeps while it runs: what was shown, and what was skipped in `/review`.
pub struct Review<'a> {
    pub registry: &'a Registry,
    pub skipped: HashSet<String>,
}

/// Shows the suggestion with its buttons.
pub fn send(api: &Api, registry: &Registry, target: &Target, item: Item) -> Result<(), ApiError> {
    let steps = steps(&item, target.review);
    // Held while sending, so that a press of a button finds it.
    let mut messages = registry.lock();
    let (first, labelled) = messages.number(&steps);
    let message = api.send_message(target.chat, &item.text(target.graph), target.reply_to, &labelled)?;
    let at = (target.chat, message);
    messages.keep(first, &steps, at);
    let shown = Shown {
        root: target.root.to_path_buf(),
        graph: target.graph.to_owned(),
        item,
        chat: target.chat,
        message,
        review: target.review,
        after_retry: target.capture.unwrap_or(message),
    };
    messages.shown.insert(at, shown);
    Ok(())
}

/// Changes a message to this text with these buttons.
fn change(api: &Api, registry: &Registry, shown: &Shown, text: &str, steps: &[Step]) -> Result<(), ApiError> {
    let mut messages = registry.lock();
    let (first, labelled) = messages.number(steps);
    let edited = api.edit_message_text(shown.chat, shown.message, text, &labelled);
    messages.keep(first, steps, (shown.chat, shown.message));
    tolerate(edited).map(|_| ())
}

/// What is to go over in the graph, in the order of the review.
pub fn list(grove: &Path, root: &Path) -> Result<Vec<Item>, String> {
    let out = run(grove, root, "classify", &["list"], "")?;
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

/// `/review`: starts over, and shows the first suggestion.
pub fn start(api: &Api, bot: &Bot, grove: &Path, review: &mut Review, chat: i64) -> Result<(), ApiError> {
    review.skipped.clear();
    show_next(api, bot, grove, review, chat)
}

/// Shows the first suggestion that isn't skipped nor being asked about, with its buttons and Skip.
fn show_next(api: &Api, bot: &Bot, grove: &Path, review: &Review, chat: i64) -> Result<(), ApiError> {
    let graph = bot.graph_name();
    let items = match list(grove, bot.graph()) {
        Ok(items) => items,
        Err(why) => return say(api, chat, &format!("Can't go over {graph} now: {why}")),
    };
    let mut items = items.into_iter();
    let Some(item) = items.find(|item| !item.is_asked() && !review.skipped.contains(&item.id)) else {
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
    tolerate(send(api, review.registry, &target, item)).map(|_| ())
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
    let pressed = {
        let messages = review.registry.lock();
        let button = data.parse().ok().and_then(|id: u64| messages.buttons.get(&id).copied());
        let button = button.filter(|(_, at)| here == Some(*at));
        button.and_then(|(step, at)| Some((step, messages.shown.get(&at)?.clone())))
    };
    let Some((step, shown)) = pressed else {
        println!("a press on an old button");
        return tolerate(api.answer_callback_query(&query.id, Some(OLD_BUTTON), true)).map(|_| ());
    };
    tolerate(api.answer_callback_query(&query.id, None, false))?;
    let edit = |said: &str, steps: &[Step]| {
        let text = format!("{}{said}", shown.text());
        change(api, review.registry, &shown, &text, steps)
    };
    match step {
        Step::Reject => {
            let question = format!("\n\n{}", shown.item.rejection());
            return edit(&question, &[Step::Delete, Step::Keep]);
        }
        Step::Keep => return edit("", &shown.steps()),
        Step::Skip => {
            edit("\n\nSkipped", &[])?;
            review.skipped.insert(shown.item.id.clone());
            return show_next(api, bot, grove, review, shown.chat);
        }
        Step::Accept | Step::Delete | Step::Retry => {}
    }
    // The step is done or refused by now: Telegram being out of reach for what follows must not have the press asked
    // again, which would run the step again.
    let done = match step {
        Step::Accept => settle(grove, &shown, "accept").map(|()| ("accepted a suggestion", "\n\nAccepted")),
        Step::Delete => settle(grove, &shown, "reject").map(|()| ("rejected a suggestion", "\n\nDeleted")),
        _ => ask_again(grove, follow, &shown, "").map(|()| ("had a suggestion tried again", "\n\nTrying again")),
    };
    let said = match done {
        Err(why) => return after_step(refused(api, grove, review, &shown, &why)),
        Ok((logged, said)) => {
            println!("{logged}");
            edit(said, &[])
        }
    };
    if shown.review {
        return after_step(said.and_then(|()| show_next(api, bot, grove, review, shown.chat)));
    }
    after_step(said)
}

/// Accepts or rejects the suggestion as it was shown.
fn settle(grove: &Path, shown: &Shown, step: &str) -> Result<(), String> {
    let basis = format!("--basis={}", shown.item.basis);
    let args = [step, &basis, "--", &shown.item.id];
    run(grove, &shown.root, "suggestions", &args, "").map(|_| ())
}

/// Has the agent asked again with what the owner says, and the capture followed until there is an answer.
fn ask_again(grove: &Path, follow: &Sender<Followed>, shown: &Shown, said: &str) -> Result<(), String> {
    let args = ["comment", "--", &shown.item.id];
    run(grove, &shown.root, "suggestions", &args, said)?;
    // The follower ends only with the bot.
    let _ = follow.send(Followed {
        root: shown.root.clone(),
        graph: shown.graph.clone(),
        path: shown.item.path.clone(),
        chat: shown.chat,
        message: shown.after_retry,
        until: Instant::now() + follow::FOR,
    });
    Ok(())
}

/// Takes a reply to the message at `at` as a comment on what that shows, and gives what to answer. `None` when it shows
/// nothing the bot knows of.
pub fn comment(grove: &Path, follow: &Sender<Followed>, review: &Review, at: (i64, i64), said: &str) -> Option<String> {
    let shown = review.registry.lock().shown.get(&at)?.clone();
    if !shown.item.offers("comment") {
        return Some("Not taken: nobody answers for this suggestion. Accept or reject it".to_owned());
    }
    Some(match ask_again(grove, follow, &shown, said) {
        Ok(()) => {
            println!("commented on a suggestion");
            "Asking again".to_owned()
        }
        Err(why) => {
            println!("a comment was refused");
            format!("Not taken: {why}")
        }
    })
}

/// A network fault after a step was taken is logged and left: the press or the reply is confirmed.
pub fn after_step(result: Result<(), ApiError>) -> Result<(), ApiError> {
    match result {
        Err(ApiError::Network(_)) => {
            println!("an answer after a step was not sent");
            Ok(())
        }
        other => other,
    }
}

/// A step grove didn't do: says so on the message, and sends the suggestion as it is now.
fn refused(api: &Api, grove: &Path, review: &Review, shown: &Shown, why: &str) -> Result<(), ApiError> {
    println!("a step was refused");
    let text = format!("{}\n\nNot done: {why}", shown.text());
    change(api, review.registry, shown, &text, &[])?;
    let items = list(grove, &shown.root).unwrap_or_default();
    let item = items.into_iter().find(|item| item.id == shown.item.id);
    let Some(item) = item.filter(|item| !item.is_asked()) else {
        let reply = Some(shown.message);
        return tolerate(api.send_message(shown.chat, "Nothing to go over for it now", reply, &[])).map(|_| ());
    };
    let target = Target {
        root: &shown.root,
        graph: &shown.graph,
        chat: shown.chat,
        reply_to: Some(shown.message),
        capture: (!shown.review).then_some(shown.after_retry),
        review: shown.review,
    };
    tolerate(send(api, review.registry, &target, item)).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;
    use serde_json::json;

    fn item(extra: Value) -> Item {
        let mut item = json!({
            "id": "a", "basis": "b1", "path": "Inbox/a.txt", "state": "open", "sure": true,
            "heading": "Inbox/a.txt  ->  Crafts/a.txt", "choices": ["accept", "correct", "reject"],
            "about": {"path": "Inbox/a.txt", "inInbox": true, "gone": false, "changed": false},
        });
        item.as_object_mut()
            .expect("an object")
            .extend(extra.as_object().expect("an object").clone());
        serde_json::from_value(item).expect("an item")
    }

    #[gtest]
    fn each_choice_but_correcting_is_a_button() {
        let labels = |choices: Value| -> Vec<&str> {
            let steps = item(json!({"choices": choices})).steps();
            steps.into_iter().map(Step::label).collect()
        };

        expect_eq!(
            labels(json!(["accept", "correct", "comment", "reject"])),
            ["Accept", "Try again", "Reject"]
        );
        expect_eq!(labels(json!(["correct", "reject"])), ["Reject"]);
    }

    #[gtest]
    fn a_filing_says_what_it_is_and_the_first_line_of_why() {
        let form = json!({"type": "Receipt", "fields": {"description": "for the mask"}});
        let item = item(json!({
            "form": form, "sure": false, "why": "Fits Crafts.\nSecond line.", "choices": ["accept", "comment"],
        }));

        expect_eq!(
            item.text("Life"),
            "Life: Inbox/a.txt  ->  Crafts/a.txt\nNot sure\nReceipt\n\"for the mask\"\nFits Crafts.\n\n\
             Reply to say what should be different"
        );
    }

    #[gtest]
    fn another_suggestion_says_only_its_heading() {
        let item = item(json!({"heading": "A thicker handle: 2 changes", "form": null, "about": null}));

        expect_eq!(item.text("Life"), "Life: A thicker handle: 2 changes");
        expect_that!(item.rejection(), starts_with("Delete this suggestion?"));
    }

    #[gtest]
    fn a_capture_is_known_without_its_extension() {
        let item = item(json!({}));

        expect_true!(item.is_about("Inbox/a"));
        expect_true!(item.is_about("Inbox/a.txt"));
        expect_false!(item.is_about("Inbox"));
        expect_false!(item.is_about("Inbox/ab"));
    }
}
