//! What to do with a message: no IO.

use crate::api::{CallbackQuery, Message, Update};
use std::collections::HashMap;

/// The most a bot can fetch from Telegram, in bytes.
const BIGGEST: u64 = 20 * 1024 * 1024;

/// What a message asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// Not the owner's: nothing is done, not even an answer.
    Ignore,
    /// `/start`: say where things are saved.
    Start,
    /// `/review`: go over what is to go over.
    Review,
    /// A text to put in the inbox.
    Capture(String),
    /// A text that answers another message: a comment when that shows a suggestion, and else one for the inbox.
    Reply {
        to: i64,
        /// Whether that message still has buttons, so it is one of the bot's.
        has_buttons: bool,
        text: String,
    },
    /// A photo, a file or a video to fetch and put in the inbox.
    Fetch(Incoming),
    /// A file over what a bot can fetch.
    TooBig,
    /// A voice message or a round video: not taken yet.
    Voice,
    /// Anything else the owner sent: say it isn't taken.
    Other,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Kind {
    Photo,
    File,
    Video,
}

/// A photo, a file or a video the owner sent.
#[derive(Debug, PartialEq, Eq)]
pub struct Incoming {
    pub kind: Kind,
    pub file_id: String,
    /// The name Telegram gives; a photo has none.
    pub name: Option<String>,
    pub mime_type: Option<String>,
    /// When it was sent, in seconds since 1970.
    pub date: i64,
    pub caption: Option<String>,
    /// Set on each item of an album.
    pub album: Option<String>,
}

/// The owner's messages are those from the owner's account in a private chat with the bot.
pub fn decide(owner: i64, update: &Update) -> Action {
    let Some(message) = &update.message else {
        return Action::Ignore;
    };
    if message.from.as_ref().is_none_or(|from| from.id != owner) || message.chat.r#type != "private" {
        return Action::Ignore;
    }
    if let Some(text) = &message.text {
        return if is_start(text) {
            Action::Start
        } else if is_command(text, "/review") {
            Action::Review
        } else if let Some(replied) = &message.reply_to_message {
            Action::Reply {
                to: replied.message_id,
                has_buttons: replied.reply_markup.is_some(),
                text: text.clone(),
            }
        } else {
            Action::Capture(text.clone())
        };
    }
    let (kind, file_id, name, mime_type, size) = if let Some(photo) = message.photo.last() {
        (Kind::Photo, &photo.file_id, None, None, photo.file_size)
    } else if let Some(document) = message.document.as_ref().or(message.audio.as_ref()) {
        (
            Kind::File,
            &document.file_id,
            document.file_name.clone(),
            document.mime_type.clone(),
            document.file_size,
        )
    } else if let Some(video) = &message.video {
        (
            Kind::Video,
            &video.file_id,
            video.file_name.clone(),
            video.mime_type.clone(),
            video.file_size,
        )
    } else if message.voice.is_some() || message.video_note.is_some() {
        return Action::Voice;
    } else {
        return Action::Other;
    };
    if size.is_some_and(|size| size > BIGGEST) {
        return Action::TooBig;
    }
    Action::Fetch(Incoming {
        kind,
        file_id: file_id.clone(),
        name,
        mime_type,
        date: message.date,
        caption: caption(message),
        album: message.media_group_id.clone(),
    })
}

fn caption(message: &Message) -> Option<String> {
    message.caption.clone().filter(|caption| !caption.is_empty())
}

/// The caption of each album in the updates: Telegram puts it on one item, and each item of the album gets it as its
/// note. Only the owner's items count.
pub fn album_captions(owner: i64, updates: &[Update]) -> HashMap<String, String> {
    let mut captions = HashMap::new();
    for update in updates {
        if let Action::Fetch(Incoming {
            album: Some(album),
            caption: Some(caption),
            ..
        }) = decide(owner, update)
        {
            captions.entry(album).or_insert(caption);
        }
    }
    captions
}

/// Whether the updates hold an item of an album of the owner's.
pub fn has_album_item(owner: i64, updates: &[Update]) -> bool {
    updates
        .iter()
        .any(|update| matches!(decide(owner, update), Action::Fetch(Incoming { album: Some(_), .. })))
}

/// Whether the text is the command `/start`, also as `/start@bot` or with something after it.
pub fn is_start(text: &str) -> bool {
    is_command(text, "/start")
}

/// Whether the text is `command`, also as `command@bot` or with something after it.
fn is_command(text: &str, command: &str) -> bool {
    text.split_whitespace()
        .next()
        .is_some_and(|word| word == command || word.strip_prefix(command).is_some_and(|rest| rest.starts_with('@')))
}

/// What a button press is.
#[derive(Debug, PartialEq, Eq)]
pub enum Press {
    /// Not the owner's, or not in a private chat: nothing is done, not even an answer.
    Ignore,
    /// The owner's, with what the button was made with.
    Button(String),
}

/// A press counts when it is the owner's, on a message in a private chat.
pub fn press(owner: i64, query: &CallbackQuery) -> Press {
    let private = query
        .message
        .as_ref()
        .is_some_and(|message| message.chat.r#type == "private");
    if query.from.id != owner || !private {
        return Press::Ignore;
    }
    Press::Button(query.data.clone().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;
    use serde_json::{Value, json};

    const OWNER: i64 = 7;

    fn update(from: i64, chat: &str, extra: Value) -> Update {
        let message = grove_testing::telegram_message(1, from, chat, &extra);
        serde_json::from_value(json!({"update_id": 1, "message": message})).expect("an update")
    }

    fn query(from: i64, chat: &str) -> CallbackQuery {
        serde_json::from_value(json!({
            "id": "q", "from": {"id": from, "first_name": "Ann"}, "data": "3",
            "message": {"message_id": 9, "chat": {"id": from, "type": chat}},
        }))
        .expect("a query")
    }

    #[gtest]
    fn review_is_asked_with_or_without_the_bots_name() {
        for text in ["/review", "/review@my_bot", "/review now"] {
            expect_eq!(
                decide(OWNER, &update(OWNER, "private", json!({"text": text}))),
                Action::Review
            );
        }
        expect_eq!(
            decide(OWNER, &update(OWNER, "private", json!({"text": "/reviewed"}))),
            Action::Capture("/reviewed".to_owned())
        );
    }

    #[gtest]
    fn a_press_counts_from_the_owner_in_a_private_chat() {
        expect_eq!(press(OWNER, &query(OWNER, "private")), Press::Button("3".to_owned()));
    }

    #[gtest]
    fn a_press_from_a_stranger_or_in_a_group_is_ignored() {
        expect_eq!(press(OWNER, &query(8, "private")), Press::Ignore);
        expect_eq!(press(OWNER, &query(OWNER, "group")), Press::Ignore);
    }

    #[gtest]
    fn the_owners_text_is_captured() {
        let text = update(OWNER, "private", json!({"text": "buy thread https://example.com"}));

        expect_eq!(
            decide(OWNER, &text),
            Action::Capture("buy thread https://example.com".to_owned())
        );
    }

    #[gtest]
    fn a_strangers_message_is_ignored() {
        expect_eq!(
            decide(OWNER, &update(8, "private", json!({"text": "hi"}))),
            Action::Ignore
        );
        expect_eq!(
            decide(OWNER, &update(8, "private", json!({"text": "/start"}))),
            Action::Ignore
        );
    }

    #[gtest]
    fn the_owner_in_a_group_is_ignored() {
        expect_eq!(
            decide(OWNER, &update(OWNER, "group", json!({"text": "hi"}))),
            Action::Ignore
        );
        expect_eq!(
            decide(OWNER, &update(OWNER, "supergroup", json!({"text": "hi"}))),
            Action::Ignore
        );
    }

    #[gtest]
    fn an_update_without_a_message_is_ignored() {
        let update: Update = serde_json::from_value(json!({"update_id": 1})).expect("an update");

        expect_eq!(decide(OWNER, &update), Action::Ignore);
    }

    #[gtest]
    fn start_from_the_owner_is_answered() {
        expect_eq!(
            decide(OWNER, &update(OWNER, "private", json!({"text": "/start"}))),
            Action::Start
        );
        expect_eq!(
            decide(OWNER, &update(OWNER, "private", json!({"text": "/start@my_bot"}))),
            Action::Start
        );
    }

    fn action(extra: Value) -> Action {
        decide(OWNER, &update(OWNER, "private", extra))
    }

    fn incoming(kind: Kind, file_id: &str, name: Option<&str>, caption: Option<&str>) -> Action {
        Action::Fetch(Incoming {
            kind,
            file_id: file_id.to_owned(),
            name: name.map(str::to_owned),
            mime_type: None,
            date: 0,
            caption: caption.map(str::to_owned),
            album: None,
        })
    }

    #[gtest]
    fn a_photo_picks_the_largest_size_and_the_caption_is_the_note() {
        let photo = action(json!({
            "photo": [{"file_id": "small", "file_size": 10}, {"file_id": "big", "file_size": 99}],
            "caption": "mask"
        }));

        expect_eq!(photo, incoming(Kind::Photo, "big", None, Some("mask")));
    }

    #[gtest]
    fn a_photo_without_a_caption_has_no_note() {
        let photo = action(json!({"photo": [{"file_id": "a"}], "caption": ""}));

        expect_eq!(photo, incoming(Kind::Photo, "a", None, None));
    }

    #[gtest]
    fn a_document_keeps_its_file_name() {
        let document = action(json!({"document": {"file_id": "d", "file_name": "Bill.pdf", "file_size": 5}}));

        expect_eq!(document, incoming(Kind::File, "d", Some("Bill.pdf"), None));
    }

    #[gtest]
    fn an_audio_file_is_a_file() {
        let audio = action(json!({"audio": {"file_id": "a", "file_name": "song.mp3"}}));

        expect_eq!(audio, incoming(Kind::File, "a", Some("song.mp3"), None));
    }

    #[gtest]
    fn a_video_is_fetched() {
        let video = action(json!({"video": {"file_id": "v"}, "caption": "walk"}));

        expect_eq!(video, incoming(Kind::Video, "v", None, Some("walk")));
    }

    #[gtest]
    fn a_voice_message_and_a_round_video_get_the_voice_refusal() {
        expect_eq!(action(json!({"voice": {"file_id": "v"}})), Action::Voice);
        expect_eq!(action(json!({"video_note": {"file_id": "v"}})), Action::Voice);
    }

    #[gtest]
    fn a_sticker_gets_the_other_refusal() {
        expect_eq!(action(json!({"sticker": {"file_id": "s"}})), Action::Other);
    }

    #[gtest]
    fn a_file_over_20_mb_is_too_big() {
        let big = 20 * 1024 * 1024 + 1;
        expect_eq!(
            action(json!({"document": {"file_id": "d", "file_size": big}})),
            Action::TooBig
        );
        expect_eq!(
            action(json!({"video": {"file_id": "d", "file_size": big}})),
            Action::TooBig
        );
        expect_true!(action(json!({"document": {"file_id": "d", "file_size": big - 1}})) != Action::TooBig);
    }

    #[gtest]
    fn a_strangers_photo_is_ignored() {
        let photo = update(8, "private", json!({"photo": [{"file_id": "x"}]}));

        expect_eq!(decide(OWNER, &photo), Action::Ignore);
    }

    #[gtest]
    fn an_album_has_the_caption_of_the_item_that_carries_it() {
        let item = |id: i64, from: i64, extra: Value| {
            let mut update = update(from, "private", extra);
            update.update_id = id;
            update
        };
        let updates = [
            item(1, OWNER, json!({"photo": [{"file_id": "a"}], "media_group_id": "g"})),
            item(
                2,
                OWNER,
                json!({"photo": [{"file_id": "b"}], "media_group_id": "g", "caption": "mask"}),
            ),
            item(
                3,
                8,
                json!({"photo": [{"file_id": "c"}], "media_group_id": "h", "caption": "stranger"}),
            ),
            item(4, OWNER, json!({"photo": [{"file_id": "d"}], "caption": "alone"})),
        ];

        expect_eq!(
            album_captions(OWNER, &updates),
            HashMap::from([("g".to_owned(), "mask".to_owned())])
        );
        expect_true!(has_album_item(OWNER, &updates));
        expect_false!(has_album_item(OWNER, &updates[3..]));
    }
}
