//! Following what was captured until the classifier has sorted it, and saying where it went.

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

/// A capture that waits to be sorted, and the message to answer when it is.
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

/// What `grove get` told about a capture.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// It is gone: nothing more to say.
    Gone,
    /// Not sorted yet.
    Waiting,
    /// Sorted, with what to say.
    /// `path` is the record's, when `grove get` found it.
    Notice {
        text: String,
        filed: bool,
        path: Option<String>,
    },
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
    classify: Option<Classify>,
}

#[derive(Deserialize)]
struct Classify {
    state: Option<String>,
    why: Option<String>,
}

/// What to do about a capture, from the exit code of `grove get` and what it printed: as Grove decides it.
pub fn judge(graph: &str, code: Option<i32>, out: &[u8]) -> Verdict {
    match code {
        Some(4) => return Verdict::Gone,
        Some(3) => {
            return Verdict::Notice {
                text: format!("Filed in {graph}"),
                filed: true,
                path: None,
            };
        }
        Some(0) => {}
        _ => return Verdict::Waiting,
    }
    let Ok(record) = serde_json::from_slice::<Record>(out) else {
        return Verdict::Waiting;
    };
    if !record.path.starts_with("Inbox/") {
        let mut text = format!("Filed in {graph}: {}", record.path);
        if let Some(r#type) = &record.r#type {
            text.push_str(&format!("\n{}", r#type));
            let description = record
                .fields
                .as_ref()
                .and_then(|fields| fields.description.as_ref())
                .and_then(Value::as_str)
                .filter(|description| !description.is_empty());
            if let Some(description) = description {
                text.push_str(&format!(" · \"{description}\""));
            }
        }
        return Verdict::Notice {
            text,
            filed: true,
            path: Some(record.path),
        };
    }
    let classify = record.fields.and_then(|fields| fields.classify);
    let why = classify
        .as_ref()
        .and_then(|classify| classify.why.as_deref())
        .and_then(|why| why.lines().next())
        .unwrap_or_default();
    match classify.as_ref().and_then(|classify| classify.state.as_deref()) {
        Some("unsure") => {
            let mut text = format!("{graph} isn't sure where it goes");
            if !why.is_empty() {
                text.push_str(&format!("\n{why}"));
            }
            text.push_str(GO_OVER);
            Verdict::Notice {
                text,
                filed: false,
                path: Some(record.path),
            }
        }
        Some("failed") => {
            let mut text = format!("{graph} couldn't file it");
            if !why.is_empty() {
                text.push_str(&format!(": {why}"));
            }
            text.push_str(GO_OVER);
            Verdict::Notice {
                text,
                filed: false,
                path: Some(record.path),
            }
        }
        _ => Verdict::Waiting,
    }
}

/// The notice's last line when it has no buttons to go over it with.
const GO_OVER: &str = "\nGo over it on the Mac";

/// The notice of a record that has buttons: what they don't do is left to the Mac.
fn with_buttons(text: &str, filed: bool) -> String {
    match text.strip_suffix(GO_OVER) {
        Some(text) if !filed => format!("{text}\nOr correct it on the Mac"),
        _ => text.to_owned(),
    }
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
    let verdict = match Command::new(grove)
        .arg("--graph")
        .arg(&capture.root)
        .arg("get")
        .arg(&capture.path)
        .output()
    {
        Ok(output) => judge(&capture.graph, output.status.code(), &output.stdout),
        Err(_) => Verdict::Waiting,
    };
    match verdict {
        Verdict::Gone => true,
        Verdict::Waiting => Instant::now() >= capture.until,
        Verdict::Notice { text, filed, path } => {
            // The step is done in the chat when the record offers one.
            let item = path.and_then(|path| {
                let items = review::list(grove, &capture.root).ok()?;
                items.into_iter().find(|item| review::is_at(item, &path))
            });
            let item = item.filter(|item| !review::steps(item).is_empty());
            let sent = match &item {
                Some(item) => {
                    let target = Target {
                        root: &capture.root,
                        graph: &capture.graph,
                        chat: capture.chat,
                        reply_to: Some(capture.message),
                        capture: Some(capture.message),
                        review: false,
                    };
                    review::send(api, registry, &target, item, &with_buttons(&text, filed))
                }
                None => api.send_message(capture.chat, &text, Some(capture.message), &[]),
            };
            match sent {
                Ok(_) if filed => println!("told where a capture went"),
                Ok(_) => println!("told that a capture wasn't sorted"),
                // A passing network fault is tried again at the next tick, while the capture is still followed.
                Err(ApiError::Network(_)) if Instant::now() < capture.until => return false,
                Err(_) => println!("notice not sent"),
            }
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;
    use serde_json::json;

    fn judged(code: i32, record: Value) -> Verdict {
        judge("Life", Some(code), record.to_string().as_bytes())
    }

    fn notice(text: &str, filed: bool, path: Option<&str>) -> Verdict {
        Verdict::Notice {
            text: text.to_owned(),
            filed,
            path: path.map(str::to_owned),
        }
    }

    #[gtest]
    fn not_found_is_gone() {
        expect_eq!(judge("Life", Some(4), b""), Verdict::Gone);
    }

    #[gtest]
    fn ambiguous_is_filed_somewhere() {
        expect_eq!(judge("Life", Some(3), b""), notice("Filed in Life", true, None));
    }

    #[gtest]
    fn a_record_out_of_the_inbox_is_filed_with_its_type_and_description() {
        let record = json!({"path": "Crafts/Mask receipt", "type": "Receipt", "fields": {"description": "for the fencing mask"}});

        expect_eq!(
            judged(0, record),
            notice(
                "Filed in Life: Crafts/Mask receipt\nReceipt · \"for the fencing mask\"",
                true,
                Some("Crafts/Mask receipt")
            )
        );
    }

    #[gtest]
    fn a_filed_record_without_a_description_has_its_type_alone() {
        let record = json!({"path": "Crafts/Mask receipt", "type": "Receipt"});

        expect_eq!(
            judged(0, record),
            notice(
                "Filed in Life: Crafts/Mask receipt\nReceipt",
                true,
                Some("Crafts/Mask receipt")
            )
        );
    }

    #[gtest]
    fn a_filed_record_without_a_type_has_no_second_line() {
        let record = json!({"path": "Crafts/Mask receipt", "fields": {"description": "x"}});

        expect_eq!(
            judged(0, record),
            notice("Filed in Life: Crafts/Mask receipt", true, Some("Crafts/Mask receipt"))
        );
    }

    #[gtest]
    fn an_unsure_record_gives_the_first_line_of_why() {
        let record = json!({"path": "Inbox/a", "fields": {"classify": {"state": "unsure", "why": "Two places fit.\nSecond line."}}});

        expect_eq!(
            judged(0, record),
            notice(
                "Life isn't sure where it goes\nTwo places fit.\nGo over it on the Mac",
                false,
                Some("Inbox/a")
            )
        );
    }

    #[gtest]
    fn a_failed_record_gives_the_first_line_of_why() {
        let record = json!({"path": "Inbox/a", "fields": {"classify": {"state": "failed", "why": "The agent timed out.\nMore."}}});

        expect_eq!(
            judged(0, record),
            notice(
                "Life couldn't file it: The agent timed out.\nGo over it on the Mac",
                false,
                Some("Inbox/a")
            )
        );
    }

    #[gtest]
    fn a_notice_with_buttons_leaves_correcting_to_the_mac() {
        let text = "Life isn't sure where it goes\nTwo places fit.\nGo over it on the Mac";

        expect_eq!(
            with_buttons(text, false),
            "Life isn't sure where it goes\nTwo places fit.\nOr correct it on the Mac"
        );
    }

    #[gtest]
    fn a_filed_notice_keeps_its_text() {
        expect_eq!(with_buttons("Filed in Life: Crafts/a", true), "Filed in Life: Crafts/a");
    }

    #[gtest]
    fn a_record_still_in_the_inbox_waits() {
        expect_eq!(judged(0, json!({"path": "Inbox/a"})), Verdict::Waiting);
        let other = json!({"path": "Inbox/a", "fields": {"classify": {"state": "filed"}}});
        expect_eq!(judged(0, other), Verdict::Waiting);
    }

    #[gtest]
    fn any_other_error_waits() {
        expect_eq!(judge("Life", Some(1), b""), Verdict::Waiting);
        expect_eq!(judge("Life", None, b""), Verdict::Waiting);
        expect_eq!(judge("Life", Some(0), b"not json"), Verdict::Waiting);
    }
}
