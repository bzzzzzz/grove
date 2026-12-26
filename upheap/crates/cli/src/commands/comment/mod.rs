//! The comment commands: their args and flows, and what they share.

pub mod add;
pub mod list;

use api_types::common::{ItemDto, UserRefDto};
use clap::Args;
use uuid::Uuid;

use crate::commands::doc::{AuthorMarks, publisher};
use crate::commands::heap_api::read_text_file;
use crate::{App, CliError};

/// The text of a comment: an argument, or the file `--file` names.
#[derive(Args, Debug)]
pub struct CommentTextArgs {
    /// The comment: Markdown, up to 20,000 characters. Or use --file
    #[arg(value_name = "TEXT", conflicts_with = "file", required_unless_present = "file")]
    pub text: Option<String>,
    /// Read the comment from this file, or from stdin for `-`. Up to 20,000 characters
    #[arg(long, value_name = "FILE")]
    pub file: Option<String>,
}

impl CommentTextArgs {
    pub(super) async fn read(self, app: &App) -> Result<String, CliError> {
        read_comment(self.text, self.file.as_deref(), app).await
    }
}

/// The text from the argument, else from `--file`; clap requires one of the two.
pub(super) async fn read_comment(text: Option<String>, file: Option<&str>, app: &App) -> Result<String, CliError> {
    match (text, file) {
        (Some(text), _) => Ok(text),
        (None, Some(path)) => read_text_file(path, "--file", app).await,
        (None, None) => Ok(String::new()),
    }
}

/// The comments of `item` as lines, oldest first: a head line `c3  Ada, 14:02` with the author and the server's
/// time label (`c3  Ada's agent, 14:02` for one an agent wrote in a run, and `, working on m2c9d` after the time when that was another item's run), then the body's lines indented four spaces. Empty when it has none, or when `item` is a list row,
/// which doesn't carry them. `comment list` and `item show` print these.
///
/// A line break in a body stays one; a tab becomes four spaces, as the output would otherwise show it as U+FFFD. The
/// caller prints the lines with [`Output::line`](crate::output::Output::line), which makes control characters
/// harmless.
pub(crate) fn comment_lines(item: &ItemDto, marks: AuthorMarks) -> Vec<String> {
    item.comments
        .iter()
        .flatten()
        .flat_map(|comment| {
            // The key alone: a title is anyone's text, and a brief trusts the head line.
            let label = match &comment.from_item {
                Some(item) => format!("{}, working on {}", comment.created_label, item.key),
                None => comment.created_label.clone(),
            };
            entry_lines(
                comment.number,
                comment.created_by.as_ref(),
                comment.run_id,
                &label,
                &comment.body,
                marks,
            )
        })
        .collect()
}

/// One comment as lines: a head line `c3  Ada, 14:02` (`c3  Ada's agent, 14:02` for one an agent wrote in a run, as
/// the web app names it), then the body's lines indented four spaces, blank lines left empty. `comment list`,
/// `item show` and `doc comments` print these, without marks of who wrote them; a brief has them.
pub(crate) fn entry_lines(
    number: u32,
    created_by: Option<&UserRefDto>,
    run_id: Option<Uuid>,
    label: &str,
    body: &str,
    marks: AuthorMarks,
) -> Vec<String> {
    let mut lines = vec![format!("c{number}  {}, {label}", publisher(created_by, run_id, marks))];
    for line in body.lines() {
        lines.push(if line.trim().is_empty() {
            String::new()
        } else {
            format!("    {}", line.replace('\t', "    "))
        });
    }
    lines
}
