//! Following what was captured until something is suggested for it, and showing that with its buttons.

use crate::api::{Api, ApiError};
use crate::review::{self, Registry, Target};
use serde::Deserialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// How often a capture is asked about.
pub const EVERY: Duration = Duration::from_secs(10);

/// How long a capture is asked about.
pub const FOR: Duration = Duration::from_secs(30 * 60);

/// A capture that waits for a suggestion, and the message to answer when there is one.
pub struct Followed {
    pub root: PathBuf,
    /// The graph's name, as the notice says it.
    pub graph: String,
    /// The capture's place in the inbox, which the record keeps as an alias after it moves.
    pub path: String,
    pub chat: i64,
    pub message: i64,
    pub until: Instant,
}

/// What became of a capture that nothing is suggested for.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// It is gone: nothing more to say.
    Gone,
    /// It is still in the inbox.
    Waiting,
    /// The person has filed it meanwhile, with what to say.
    Filed(String),
}

#[derive(Deserialize)]
struct Record {
    path: String,
    r#type: Option<String>,
    fields: Option<Fields>,
}

#[derive(Deserialize)]
struct Fields {
    description: Option<Value>,
}

/// What to do about a capture, from the exit code of `grove get` and what it printed: as Grove decides it.
pub fn judge(graph: &str, code: Option<i32>, out: &[u8]) -> Verdict {
    match code {
        Some(4) => return Verdict::Gone,
        Some(3) => return Verdict::Filed(format!("Filed in {graph}")),
        Some(0) => {}
        _ => return Verdict::Waiting,
    }
    let Ok(record) = serde_json::from_slice::<Record>(out) else {
        return Verdict::Waiting;
    };
    if record.path.starts_with("Inbox/") {
        return Verdict::Waiting;
    }
    let mut text = format!("Filed in {graph}: {}", record.path);
    if let Some(r#type) = &record.r#type {
        text.push_str(&format!("\n{type}"));
        let description = record.fields.and_then(|fields| fields.description);
        if let Some(description) = description
            .as_ref()
            .and_then(Value::as_str)
            .filter(|said| !said.is_empty())
        {
            text.push_str(&format!(" · \"{description}\""));
        }
    }
    Verdict::Filed(text)
}

/// Follows the captures handed over, asking about the ones still waiting every `interval`, until the channel closes.
pub fn follow(api: &Api, grove: &Path, registry: &Registry, interval: Duration, captures: &Receiver<Followed>) {
    let mut waiting: Vec<Followed> = Vec::new();
    let mut next = Instant::now() + interval;
    loop {
        match captures.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(capture) => waiting.push(capture),
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                waiting.retain(|capture| !settle(api, grove, registry, capture));
                next = Instant::now() + interval;
            }
        }
    }
}

/// Asks about one capture. Whether it needs no more asking.
fn settle(api: &Api, grove: &Path, registry: &Registry, capture: &Followed) -> bool {
    let is_late = Instant::now() >= capture.until;
    // Without the list nothing is known of a suggestion; the capture may be filed all the same.
    let items = review::list(grove, &capture.root).unwrap_or_default();
    let item = items.into_iter().find(|item| item.is_about(&capture.path));
    let sent = if let Some(item) = item {
        if item.is_asked() {
            return is_late;
        }
        let target = Target {
            root: &capture.root,
            graph: &capture.graph,
            chat: capture.chat,
            reply_to: Some(capture.message),
            capture: Some(capture.message),
            review: false,
        };
        review::send(api, registry, &target, item).map(|_| "told what is suggested for a capture")
    } else {
        let output = Command::new(grove)
            .arg("--graph")
            .arg(&capture.root)
            .args(["get", "--", &capture.path])
            .output();
        let verdict = output.map_or(Verdict::Waiting, |output| {
            judge(&capture.graph, output.status.code(), &output.stdout)
        });
        match verdict {
            Verdict::Gone => return true,
            Verdict::Waiting => return is_late,
            Verdict::Filed(text) => api
                .send_message(capture.chat, &text, Some(capture.message), &[])
                .map(|_| "told where a capture went"),
        }
    };
    match sent {
        Ok(told) => println!("{told}"),
        // A passing network fault is tried again at the next tick, while the capture is still followed.
        Err(ApiError::Network(_)) if !is_late => return false,
        Err(_) => println!("notice not sent"),
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;
    use serde_json::json;

    fn judged(code: i32, record: Value) -> Verdict {
        judge("Life", Some(code), record.to_string().as_bytes())
    }

    fn filed(text: &str) -> Verdict {
        Verdict::Filed(text.to_owned())
    }

    #[gtest]
    fn not_found_is_gone() {
        expect_eq!(judge("Life", Some(4), b""), Verdict::Gone);
    }

    #[gtest]
    fn ambiguous_is_filed_somewhere() {
        expect_eq!(judge("Life", Some(3), b""), filed("Filed in Life"));
    }

    #[gtest]
    fn a_record_out_of_the_inbox_is_filed_with_its_type_and_description() {
        let mut record = json!({"path": "Crafts/Mask receipt", "type": "Receipt", "fields": {"description": "for the fencing mask"}});
        expect_eq!(
            judged(0, record.clone()),
            filed("Filed in Life: Crafts/Mask receipt\nReceipt · \"for the fencing mask\"")
        );

        record["fields"] = json!({});
        expect_eq!(
            judged(0, record.clone()),
            filed("Filed in Life: Crafts/Mask receipt\nReceipt")
        );
        record["type"] = Value::Null;
        expect_eq!(judged(0, record), filed("Filed in Life: Crafts/Mask receipt"));
    }

    #[gtest]
    fn a_record_still_in_the_inbox_waits() {
        expect_eq!(judged(0, json!({"path": "Inbox/a"})), Verdict::Waiting);
    }

    #[gtest]
    fn any_other_error_waits() {
        expect_eq!(judge("Life", Some(1), b""), Verdict::Waiting);
        expect_eq!(judge("Life", None, b""), Verdict::Waiting);
        expect_eq!(judge("Life", Some(0), b"not json"), Verdict::Waiting);
    }
}
