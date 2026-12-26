//! What Telegram's servers send a bot.

use serde_json::{Value, json};

/// The message `id` from the person `from` in their `chat`, such as `private`, with the fields of `extra`.
pub fn telegram_message(id: i64, from: i64, chat: &str, extra: &Value) -> Value {
    let mut message =
        json!({"message_id": id, "from": {"id": from, "first_name": "Ann"}, "chat": {"id": from, "type": chat}});
    message
        .as_object_mut()
        .expect("an object")
        .extend(extra.as_object().expect("an object").clone());
    message
}
