//! Telegram's Bot API, over HTTPS.

use crate::Failure;
use serde::Deserialize;
use serde::de::{DeserializeOwned, IgnoredAny};
use serde_json::{Value, json};
use std::fs::File;
use std::io;
use std::path::Path;
use std::time::Duration;

/// Where the Bot API is.
pub const BASE: &str = "https://api.telegram.org";

/// How long Telegram holds a poll that has nothing, in seconds.
pub const POLL: u64 = 50;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    /// Telegram doesn't know the token: it was never one, or was revoked.
    #[error("Telegram refused the token")]
    Unauthorized,
    /// Another program is asking for the bot's messages: Telegram allows one at a time.
    #[error("another program is reading the bot's messages")]
    Conflict,
    #[error("{0}")]
    Network(String),
    /// Telegram answered, and said it didn't do it.
    #[error("{0}")]
    Refused(String),
}

impl ApiError {
    /// What the log may say: not Telegram's words, which may repeat what was sent.
    pub fn loggable(&self) -> String {
        match self {
            ApiError::Refused(_) => "it refused what was asked".to_owned(),
            other => other.to_string(),
        }
    }
}

#[derive(Deserialize)]
struct Answer<T> {
    ok: bool,
    result: Option<T>,
    description: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Bot {
    pub username: String,
}

#[derive(Debug, Deserialize)]
pub struct Update {
    pub update_id: i64,
    pub message: Option<Message>,
    pub callback_query: Option<CallbackQuery>,
}

/// A press of a button under one of the bot's messages.
#[derive(Debug, Deserialize)]
pub struct CallbackQuery {
    pub id: String,
    pub from: User,
    /// The bot's message that carries the button.
    pub message: Option<Message>,
    /// What the button was made with.
    pub data: Option<String>,
}

/// The message another one answers.
#[derive(Debug, Deserialize)]
pub struct Replied {
    pub message_id: i64,
    /// The buttons it has, when it is one of the bot's that waits for a press.
    pub reply_markup: Option<IgnoredAny>,
}

#[derive(Debug, Deserialize)]
pub struct Message {
    pub message_id: i64,
    pub from: Option<User>,
    pub chat: Chat,
    /// When it was sent, in seconds since 1970.
    #[serde(default)]
    pub date: i64,
    pub text: Option<String>,
    pub reply_to_message: Option<Replied>,
    /// The words sent with a photo, a file or a video.
    pub caption: Option<String>,
    /// The same for each message of an album.
    pub media_group_id: Option<String>,
    /// The sizes of one photo, smallest first.
    #[serde(default)]
    pub photo: Vec<PhotoSize>,
    pub document: Option<Attachment>,
    pub video: Option<Attachment>,
    pub audio: Option<Attachment>,
    pub voice: Option<IgnoredAny>,
    pub video_note: Option<IgnoredAny>,
}

#[derive(Debug, Deserialize)]
pub struct PhotoSize {
    pub file_id: String,
    pub file_size: Option<u64>,
}

/// A file or a video, as Telegram describes it.
#[derive(Debug, Deserialize)]
pub struct Attachment {
    pub file_id: String,
    pub file_name: Option<String>,
    pub mime_type: Option<String>,
    pub file_size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct TelegramFile {
    file_path: String,
}

#[derive(Debug, Deserialize)]
pub struct User {
    pub id: i64,
    pub first_name: String,
}

#[derive(Debug, Deserialize)]
pub struct Chat {
    pub id: i64,
    pub r#type: String,
}

pub struct Api {
    agent: ureq::Agent,
    /// For downloads, which take as long as the file does.
    downloader: ureq::Agent,
    base: String,
    token: String,
}

/// A row of buttons, each a label and what it sends back.
fn add_buttons(body: &mut Value, buttons: &[(String, String)]) {
    if buttons.is_empty() {
        return;
    }
    let row: Vec<Value> = buttons
        .iter()
        .map(|(label, data)| json!({"text": label, "callback_data": data}))
        .collect();
    body["reply_markup"] = json!({"inline_keyboard": [row]});
}

impl Api {
    pub fn new(base: &str, token: String) -> Api {
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(POLL + 15)))
            .build();
        let downloads = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(10 * 60)))
            .build();
        Api {
            agent: config.into(),
            downloader: downloads.into(),
            base: base.to_owned(),
            token,
        }
    }

    pub fn get_me(&self) -> Result<Bot, ApiError> {
        self.call("getMe", &json!({}))
    }

    /// The messages and button presses that came after `offset`, which confirms those before it. Waits up to `timeout` seconds for one.
    pub fn get_updates(&self, offset: Option<i64>, timeout: u64) -> Result<Vec<Update>, ApiError> {
        let mut body = json!({"timeout": timeout, "allowed_updates": ["message", "callback_query"]});
        if let Some(offset) = offset {
            body["offset"] = json!(offset);
        }
        self.call("getUpdates", &body)
    }

    /// Sends `text` to the chat, as an answer to one of its messages when that is given, with a row of buttons when
    /// there are any, each a label and what it sends back. The sent message's id.
    pub fn send_message(
        &self,
        chat: i64,
        text: &str,
        reply_to: Option<i64>,
        buttons: &[(String, String)],
    ) -> Result<i64, ApiError> {
        let mut body = json!({"chat_id": chat, "text": text});
        if let Some(message) = reply_to {
            // The owner may have deleted the message since; the answer is sent all the same.
            body["reply_parameters"] = json!({"message_id": message, "allow_sending_without_reply": true});
        }
        add_buttons(&mut body, buttons);
        let sent: Message = self.call("sendMessage", &body)?;
        Ok(sent.message_id)
    }

    /// Changes the text of one of the bot's messages, and its buttons to these. With none, those it had go.
    pub fn edit_message_text(
        &self,
        chat: i64,
        message: i64,
        text: &str,
        buttons: &[(String, String)],
    ) -> Result<(), ApiError> {
        let mut body = json!({"chat_id": chat, "message_id": message, "text": text});
        add_buttons(&mut body, buttons);
        self.call::<Value>("editMessageText", &body).map(|_| ())
    }

    /// Tells Telegram a press was taken, which stops its spinner; with `text` shown, as an alert when `alert`.
    pub fn answer_callback_query(&self, query: &str, text: Option<&str>, alert: bool) -> Result<(), ApiError> {
        let mut body = json!({"callback_query_id": query});
        if let Some(text) = text {
            body["text"] = json!(text);
            body["show_alert"] = json!(alert);
        }
        self.call::<Value>("answerCallbackQuery", &body).map(|_| ())
    }

    /// Where Telegram keeps a file it can give: its `file_path`. Refused when the file is too big for a bot.
    pub fn get_file(&self, file_id: &str) -> Result<String, ApiError> {
        let file: TelegramFile = self.call("getFile", &json!({"file_id": file_id}))?;
        Ok(file.file_path)
    }

    /// Writes the file at `file_path`, as `get_file` gave it, to `to`.
    pub fn download(&self, file_path: &str, to: &Path) -> Result<(), ApiError> {
        let url = format!("{}/file/bot{}/{file_path}", self.base, self.token);
        let network = |error| self.network(&error);
        let mut response = self.downloader.get(&url).call().map_err(network)?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(ApiError::Refused(format!("Telegram answered {status}")));
        }
        let mut file =
            File::create(to).map_err(|error| ApiError::Refused(format!("cannot write the file: {error}")))?;
        io::copy(&mut response.body_mut().as_reader(), &mut file)
            .map_err(|error| ApiError::Network(error.to_string().replace(&self.token, "<token>")))?;
        Ok(())
    }

    /// The error without the token, which is in the URL, and without the message a wrong answer held.
    fn network(&self, error: &ureq::Error) -> ApiError {
        ApiError::Network(match error {
            ureq::Error::Json(_) => "its answer isn't the JSON expected".to_owned(),
            other => other.to_string().replace(&self.token, "<token>"),
        })
    }

    fn call<T: DeserializeOwned>(&self, method: &str, body: &Value) -> Result<T, ApiError> {
        let url = format!("{}/bot{}/{method}", self.base, self.token);
        let network = |error| self.network(&error);
        let mut response = self.agent.post(&url).send_json(body).map_err(network)?;
        let status = response.status().as_u16();
        // A token Telegram doesn't know is answered with 401, or 404 when it isn't even shaped like one.
        if status == 401 || status == 404 {
            return Err(ApiError::Unauthorized);
        }
        if status == 409 {
            return Err(ApiError::Conflict);
        }
        let answer: Answer<T> = response.body_mut().read_json().map_err(network)?;
        match answer.result {
            Some(result) if answer.ok => Ok(result),
            _ => Err(ApiError::Refused(
                answer
                    .description
                    .unwrap_or_else(|| format!("Telegram answered {status}")),
            )),
        }
    }
}

impl From<ApiError> for Failure {
    fn from(error: ApiError) -> Failure {
        Failure::Said(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn the_log_gets_neither_telegrams_words_nor_what_an_answer_held() {
        let refused = ApiError::Refused("can't parse \"a secret\"".to_owned());
        let wrong = serde_json::from_str::<u8>("\"a secret\"").expect_err("not a number");
        let network = Api::new(BASE, "token".to_owned()).network(&ureq::Error::Json(wrong));

        for error in [refused, network] {
            expect_that!(error.loggable(), not(contains_substring("secret")));
        }
    }
}
