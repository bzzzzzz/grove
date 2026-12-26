//! The question commands: their args and flows, and what they share.

pub mod ask;
pub mod list;
pub mod reply;

use api_types::common::ItemDto;
use serde::Serialize;

use crate::CliError;
use crate::client::Fetched;
use crate::commands::heap_api::HeapApi;

impl HeapApi {
    /// `PATCH` of `body` to question `number` of the item with `key`, which is at `version`. A `404` is the question
    /// not being there. `question_withdrawn`, and `item_closed` (a question withdrawn when its item closed, or an
    /// answered one on an item that is closed now), are reported as the server sent them, problem body included, with
    /// no reopen hint. A stale or answered refusal names the item as `team/heap/key`.
    pub async fn patch_question(
        &self,
        key: &str,
        number: u32,
        version: u32,
        body: &(impl Serialize + ?Sized),
    ) -> Result<Fetched<ItemDto>, CliError> {
        self.client
            .patch(
                &self.path(&["items", key, "questions", &number.to_string()]),
                body,
                version,
            )
            .await
            .map_err(|err| match err {
                err if err.is_not_found() => self.no_such_question(key, number),
                // `item_closed` and `question_withdrawn` aren't among these, so they stay as the server sent them.
                err => self.refused_item(key, err, &["version_conflict", "question_answered"]),
            })
    }

    /// The failure for a question number the item `key` doesn't have.
    pub fn no_such_question(&self, key: &str, number: u32) -> CliError {
        CliError::NoSuchQuestion {
            name: format!("{key}.q{number}"),
            heap: self.heap.to_string(),
        }
    }
}
