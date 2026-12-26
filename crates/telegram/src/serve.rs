//! `grove telegram serve`: takes the owner's messages into the bot's graph, and answers each.

use crate::Failure;
use crate::api::{Api, ApiError, POLL, Update};
use crate::config::{self, Bot};
use crate::decide::{Action, Incoming, Kind, Press, album_captions, decide, has_album_item, press};
use crate::follow::{self, Followed};
use crate::name::name_of;
use crate::review::{self, Registry, Review};
use grove_person::config::{path as config_path, read};
use grove_person::{command, home, secret};
use jiff::tz::TimeZone;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, Instant};

/// The longest wait before asking Telegram again after it couldn't be reached.
const LONGEST_WAIT: Duration = Duration::from_secs(60);

/// Answers the bot of the service at `telegram`.
pub fn serve(telegram: &str) -> Result<(), Failure> {
    let home = home();
    let path = config_path(&home);
    let bot = config::read_bot(&read(&path)?, &path, &home)?;
    let grove = &command::grove("`grove telegram`")?;
    let token = secret::read(grove, "the token")?
        .ok_or_else(|| Failure::Said("there is no token in the Keychain. Run grove telegram setup.".to_owned()))?;
    let api = &Api::new(telegram, token);
    // The follower asks about captures beside the poll, which waits for Telegram. It ends when the poll does.
    let (follow_tx, follow_rx) = mpsc::channel();
    // The buttons the follower puts under its notices are pressed in the poll.
    let registry = &Registry::default();
    std::thread::scope(|scope| {
        scope.spawn(move || follow::follow(api, grove, registry, follow::EVERY, &follow_rx));
        poll(api, &bot, grove, follow_tx, registry)
    })
}

/// Asks for messages until Telegram refuses the token.
fn poll(api: &Api, bot: &Bot, grove: &Path, follow: Sender<Followed>, registry: &Registry) -> Result<(), Failure> {
    let mut review = Review {
        registry,
        skipped: HashSet::new(),
    };
    // The next poll confirms what is before it, so a message is confirmed once it was answered.
    let mut offset = None;
    let mut wait = Duration::from_secs(1);
    loop {
        match take_updates(api, bot, grove, &follow, &mut review, &mut offset) {
            Ok(()) => wait = Duration::from_secs(1),
            Err(ApiError::Unauthorized) => {
                return Err(Failure::Said(
                    "Telegram refused the token. Run grove telegram setup.".to_owned(),
                ));
            }
            Err(error) => {
                println!(
                    "Telegram can't be reached: {}. Trying again in {} s.",
                    error.loggable(),
                    wait.as_secs()
                );
                std::thread::sleep(wait);
                wait = (wait * 2).min(LONGEST_WAIT);
            }
        }
    }
}

/// How long the bot lets the rest of an album arrive, after the poll that brought some of it.
const ALBUM_WAIT: Duration = Duration::from_secs(2);

/// One poll, and each message it brings, in order. `offset` moves past a message once it is answered.
fn take_updates(
    api: &Api,
    bot: &Bot,
    grove: &Path,
    follow: &Sender<Followed>,
    review: &mut Review,
    offset: &mut Option<i64>,
) -> Result<(), ApiError> {
    let mut updates = api.get_updates(*offset, POLL)?;
    // The items of an album come as separate messages, and Telegram may deliver them over more than one answer. So
    // when the answer holds an item of one, the bot waits a little and asks again from the same offset, which brings
    // the same messages again and the ones that arrived meanwhile. Nothing is confirmed in between.
    if has_album_item(bot.owner, &updates) {
        std::thread::sleep(ALBUM_WAIT);
        updates = api.get_updates(*offset, 0)?;
    }
    // Each item of an album gets the caption found among the items that came.
    let captions = album_captions(bot.owner, &updates);
    for update in updates {
        answer(api, bot, grove, follow, review, &update, &captions)?;
        *offset = Some(update.update_id + 1);
    }
    Ok(())
}

fn answer(
    api: &Api,
    bot: &Bot,
    grove: &Path,
    follow: &Sender<Followed>,
    review: &mut Review,
    update: &Update,
    captions: &HashMap<String, String>,
) -> Result<(), ApiError> {
    if let Some(query) = &update.callback_query {
        return match press(bot.owner, query) {
            Press::Ignore => {
                println!("ignored a press from someone else");
                Ok(())
            }
            Press::Button(data) => review::press(api, bot, grove, follow, review, query, &data),
        };
    }
    let reply = |text: &str| {
        let message = update
            .message
            .as_ref()
            .expect("an action other than ignore has a message");
        match api.send_message(message.chat.id, text, Some(message.message_id), &[]) {
            // Telegram saying no to an answer would otherwise be asked again for ever.
            Err(ApiError::Refused(_)) => {
                println!("Telegram refused an answer");
                Ok(())
            }
            other => other.map(|_| ()),
        }
    };
    let graph = bot.graph_name();
    let save_text = |text: &str| match capture(grove, bot.graph(), &[OsStr::new("--text"), OsStr::new(text)]) {
        Ok(path) => {
            println!("captured a text");
            follow_up(follow, bot, update, path);
            reply(&format!("In {graph}'s inbox"))
        }
        Err(why) => {
            // grove's reason may name the file, which is named by the text's first words.
            println!("not saved: grove capture refused it");
            reply(&format!("Not saved: {why}"))
        }
    };
    match decide(bot.owner, update) {
        Action::Ignore => {
            println!("ignored a message from someone else");
            Ok(())
        }
        Action::Start => reply(&format!(
            "This bot saves what you send to {graph}. Send /review to go over what is suggested for it."
        )),
        Action::Review => {
            let chat = update.message.as_ref().expect("a review has a message").chat.id;
            review::start(api, bot, grove, review, chat)
        }
        Action::Other => {
            println!("not saved: another kind of message");
            reply("Not saved: this kind of message isn't taken")
        }
        Action::Voice => {
            println!("not saved: voice");
            reply("Not saved: voice messages aren't taken yet")
        }
        Action::TooBig => {
            println!("not saved: too big");
            reply(TOO_BIG)
        }
        Action::Reply { to, has_buttons, text } => {
            let chat = update.message.as_ref().expect("a reply has a message").chat.id;
            match review::comment(grove, follow, review, (chat, to), &text) {
                Some(said) => review::after_step(reply(&said)),
                None if has_buttons => {
                    println!("a reply to an old message");
                    reply(
                        "Not taken: that message is from before the bot restarted. Send /review, and reply to what it shows",
                    )
                }
                None => save_text(&text),
            }
        }
        Action::Capture(text) => save_text(&text),
        Action::Fetch(incoming) => {
            // The item's own caption, else the album's.
            let note = incoming
                .caption
                .as_ref()
                .or_else(|| incoming.album.as_ref().and_then(|album| captions.get(album)));
            match fetch_and_capture(api, grove, bot.graph(), &incoming, note.map(String::as_str))? {
                Saved::Done(path) => {
                    follow_up(follow, bot, update, path);
                    println!(
                        "captured a {}",
                        match incoming.kind {
                            Kind::Photo => "photo",
                            Kind::File => "file",
                            Kind::Video => "video",
                        }
                    );
                    reply(&format!("In {graph}'s inbox"))
                }
                Saved::TooBig => {
                    println!("not saved: too big");
                    reply(TOO_BIG)
                }
                Saved::Not(why) => {
                    // grove's reason may name the file.
                    println!("not saved: grove capture refused it");
                    reply(&format!("Not saved: {why}"))
                }
            }
        }
    }
}

const TOO_BIG: &str = "Not saved: a bot can fetch files of up to 20 MB. Send it from the Mac.";

/// What became of a photo, a file or a video.
enum Saved {
    /// In the inbox, at this place when `grove` said it.
    Done(Option<String>),
    /// Telegram says it is too big for a bot.
    TooBig,
    /// Why not, in one sentence.
    Not(String),
}

/// Fetches the file into a folder of the bot's own, which goes when this ends, and captures it from there.
fn fetch_and_capture(
    api: &Api,
    grove: &Path,
    root: &Path,
    incoming: &Incoming,
    note: Option<&str>,
) -> Result<Saved, ApiError> {
    let file_path = match api.get_file(&incoming.file_id) {
        Ok(file_path) => file_path,
        Err(ApiError::Refused(why)) if why.contains("too big") => return Ok(Saved::TooBig),
        Err(ApiError::Refused(why)) => return Ok(Saved::Not(why)),
        Err(error) => return Err(error),
    };
    let folder = match tempfile::tempdir() {
        Ok(folder) => folder,
        Err(error) => return Ok(Saved::Not(format!("cannot make a folder to fetch into: {error}"))),
    };
    let path = folder.path().join(name_of(incoming, &TimeZone::system()));
    match api.download(&file_path, &path) {
        Ok(()) => {}
        Err(ApiError::Refused(why)) => return Ok(Saved::Not(why)),
        Err(error) => return Err(error),
    }
    let mut args = vec![path.as_os_str()];
    if let Some(note) = note {
        args.extend([OsStr::new("--note"), OsStr::new(note)]);
    }
    Ok(match capture(grove, root, &args) {
        Ok(path) => Saved::Done(path),
        Err(why) => Saved::Not(why),
    })
}

/// Has the follower ask about a capture, to answer the message it came from once it is sorted.
fn follow_up(follow: &Sender<Followed>, bot: &Bot, update: &Update, path: Option<String>) {
    let (Some(path), Some(message)) = (path, &update.message) else {
        return;
    };
    // The follower ends only with the bot.
    let _ = follow.send(Followed {
        root: bot.graph().to_path_buf(),
        graph: bot.graph_name(),
        path,
        chat: message.chat.id,
        message: message.message_id,
        until: Instant::now() + follow::FOR,
    });
}

/// Puts what `args` say in the graph's inbox, and gives its place: what `path` of the record `grove` printed says.
/// Why not, in one sentence, when `grove` refuses.
fn capture(grove: &Path, root: &Path, args: &[&OsStr]) -> Result<Option<String>, String> {
    let printed = run(grove, root, "capture", args, "")?;
    let record: serde_json::Value = serde_json::from_slice(&printed).unwrap_or_default();
    Ok(record["path"].as_str().map(str::to_owned))
}

/// What `grove` printed for a command in the graph that is given `input`, or why not in a sentence.
pub fn run<T: AsRef<OsStr>>(
    grove: &Path,
    root: &Path,
    command: &str,
    args: &[T],
    input: &str,
) -> Result<Vec<u8>, String> {
    let unrun = |error: std::io::Error| format!("cannot run {}: {error}", grove.display());
    let mut child = Command::new(grove)
        .arg("--graph")
        .arg(root)
        .arg(command)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(unrun)?;
    if let Some(mut stdin) = child.stdin.take() {
        // One that ended before it read this says why itself.
        let _ = stdin.write_all(input.as_bytes());
    }
    let output = child.wait_with_output().map_err(unrun)?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let said = said.trim();
    let said = said.strip_prefix(&format!("grove {command}: ")).unwrap_or(said);
    let said = said.strip_prefix("grove: ").unwrap_or(said);
    // A refusal is printed as JSON.
    let refusal: Option<serde_json::Value> = serde_json::from_str(said).ok();
    let message = refusal.as_ref().and_then(|refusal| refusal["message"].as_str());
    Err(message.unwrap_or(said).to_owned())
}
