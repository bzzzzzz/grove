//! The records the agent is being asked about again. An answer may take minutes, longer than a browser waits for one
//! request, so the page asks for it and then looks at the list until it is there.

use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// How asking again ended.
#[derive(Default)]
pub struct End {
    /// The path of a capture that was filed.
    pub to: Option<String>,
    /// Why nothing came of it, when that isn't on the record.
    pub why: Option<String>,
}

struct Question {
    /// Of the record when it was asked about.
    revision: String,
    /// `None` while the agent is being asked.
    end: Option<End>,
}

/// The last question about each record, by its graph and the path the page has it by. In memory: what came of one is on
/// the record too.
#[derive(Default)]
pub struct Asked(Mutex<HashMap<(PathBuf, String), Question>>);

impl Asked {
    fn questions(&self) -> MutexGuard<'_, HashMap<(PathBuf, String), Question>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes that the agent is asked about the record. False when it is being asked already.
    pub fn begin(&self, root: &Path, path: &str, revision: &str) -> bool {
        let mut questions = self.questions();
        let key = (root.to_path_buf(), path.to_owned());
        if questions.get(&key).is_some_and(|question| question.end.is_none()) {
            return false;
        }
        let revision = revision.to_owned();
        questions.insert(key, Question { revision, end: None });
        true
    }

    pub fn end(&self, root: &Path, path: &str, end: End) {
        if let Some(question) = self.questions().get_mut(&(root.to_path_buf(), path.to_owned())) {
            question.end = Some(end);
        }
    }

    /// The paths in the graph that the agent is being asked about.
    pub fn open(&self, root: &Path) -> Vec<String> {
        let questions = self.questions();
        let open = questions
            .iter()
            .filter(|((at, _), question)| at == root && question.end.is_none());
        open.map(|((_, path), _)| path.clone()).collect()
    }

    /// Says on each item of the list whether the agent is being asked about it, and why nothing came of the last time
    /// while the record is as it was then. Returns where the captures went that were filed, as `{from, to}`.
    pub fn tell(&self, root: &Path, items: &mut [Value]) -> Vec<Value> {
        let questions = self.questions();
        for item in items {
            let path = item["path"].as_str().unwrap_or_default().to_owned();
            let Some(question) = questions.get(&(root.to_path_buf(), path)) else {
                continue;
            };
            match &question.end {
                None => item["asking"] = json!(true),
                Some(End { why: Some(why), .. }) if item["revision"] == question.revision.as_str() => {
                    item["refusal"] = json!(why);
                }
                Some(_) => {}
            }
        }
        let here = questions.iter().filter(|((at, _), _)| at == root);
        here.filter_map(|((_, from), question)| {
            let to = question.end.as_ref()?.to.as_ref()?;
            Some(json!({"from": from, "to": to}))
        })
        .collect()
    }
}
