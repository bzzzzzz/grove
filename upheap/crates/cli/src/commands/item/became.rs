//! `upheap item became <item>`: close a note as became, because items were made from it with `item add --from`.
//!
//! The server owns the rules: that the item is a note, that something was made from it, and, in a run, that every
//! open task made from it is ready, which also reaches the run's turn. The CLI only says what happened.

use api_types::common::{ItemDto, StateDto};

use super::common::open_item;
use crate::commands::ItemArgs;
use crate::output::Output;
use crate::{App, CliError};

/// Closes the note as became. In a run, the turn is reached with it.
pub async fn run(args: ItemArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let (api, key) = open_item(&args.item, &args.heap, app).await?;
    let note = api
        .post_to_item(&args.item, &key, "became", &serde_json::json!({}))
        .await?;
    out.result(&note.body, Some(&note.value.key), &became_line(&note.value))?;
    say_turn_reached(&note.value, app, out)
}

/// `k3x9a "Certs are a mess" became 2 items.`
fn became_line(note: &ItemDto) -> String {
    let made = note.became.as_deref().map_or(0, <[_]>::len);
    let noun = if made == 1 { "item" } else { "items" };
    format!("{} \"{}\" became {made} {noun}.", note.key, note.title)
}

/// In a run, says that the turn is reached now that `note` became something else.
pub(super) fn say_turn_reached(note: &ItemDto, app: &App, out: &mut Output) -> Result<(), CliError> {
    if app.env.run.is_some() && note.state == StateDto::Became {
        out.human_line("The turn is reached.")?;
    }
    Ok(())
}
