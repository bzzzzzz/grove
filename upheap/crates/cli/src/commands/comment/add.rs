//! `upheap comment add <item> <text>`: add a comment to an item.
//!
//! One `POST`, with no read before it: the server owns every rule (the text, at most 200 comments, an unarchived
//! heap), and it answers with the whole item, whose newest comment, the one with the highest number, is the one
//! added. The text is sent as given; the server trims it and refuses a blank one.

use api_types::comments::AddCommentDto;
use api_types::common::ItemDto;
use api_types::turns::AgentStateDto;
use clap::Args;

use super::CommentTextArgs;
use crate::commands::HeapArgs;
use crate::commands::item::common::locate_item;
use crate::lookup::ItemName;
use crate::output::{Mode, Output};
use crate::{App, CliError};

#[derive(Args, Debug)]
pub struct AddArgs {
    /// The item: its key, team/heap/key, or a link to it
    #[arg(value_name = "ITEM")]
    pub item: String,
    #[command(flatten)]
    pub text: CommentTextArgs,
    #[command(flatten)]
    pub heap: HeapArgs,
}

/// Adds the comment. Human output names it; `--quiet` prints its name and `--json` the item.
pub async fn run(args: AddArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let name = ItemName::parse(&args.item)?;
    let at = locate_item(&args.item, name, args.heap.name.as_deref(), app)?;
    let body = args.text.read(app).await?;
    let (api, key) = at.open(&args.heap.shared, app).await?;
    let added = api
        .post_to_item(&args.item, &key, "comments", &AddCommentDto { body })
        .await?;
    report(&added.value, &added.body, app.env.run.is_none(), out)
}

/// Says what was added: human output names the comment, `--quiet` prints its name and `--json` the item.
fn report(item: &ItemDto, body: &str, by_person: bool, out: &mut Output) -> Result<(), CliError> {
    // Numbers only grow, so the comment just added has the highest.
    let comment = item.comments.iter().flatten().max_by_key(|comment| comment.number);
    match (out.mode(), comment) {
        (Mode::Json, _) => out.json(body)?,
        (Mode::Quiet, Some(comment)) => out.line(&format!("{}.c{}", item.key, comment.number))?,
        (Mode::Human, Some(comment)) => {
            out.line(&format!(
                "Commented on {} ({}.c{}).",
                item.key, item.key, comment.number
            ))?;
            if by_person && item.agent_state == AgentStateDto::Running {
                out.line("The agent working on it sees this at its next upheap command.")?;
            }
        }
        (Mode::Quiet | Mode::Human, None) => {}
    }
    Ok(())
}
