//! `upheap comment list <item>`: the comments on an item, oldest first.
//!
//! One `GET` of the item, which carries its comments; the command prints only those.

use super::comment_lines;
use crate::commands::ItemArgs;
use crate::commands::doc::AuthorMarks;
use crate::commands::item::common::open_item;
use crate::output::{Mode, Output};
use crate::{App, CliError};

/// Prints the comments. `--quiet` prints their names, one per line, and `--json` the item as the server sent it.
pub async fn run(args: ItemArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let (api, key) = open_item(&args.item, &args.heap, app).await?;
    let item = api.get_item(&args.item, &key).await?;
    let item_key = &item.value.key;
    match out.mode() {
        Mode::Json => out.json(&item.body)?,
        Mode::Quiet => {
            for comment in item.value.comments.iter().flatten() {
                out.line(&format!("{item_key}.c{}", comment.number))?;
            }
        }
        Mode::Human => {
            if item.value.comments.as_deref().is_none_or(<[_]>::is_empty) {
                out.line(&format!("No comments on {item_key}."))?;
            }
            for line in comment_lines(&item.value, AuthorMarks::for_run(app)) {
                out.line(&line)?;
            }
        }
    }
    Ok(())
}
