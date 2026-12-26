//! `upheap item send | take-back <item>`: hand an item to an agent, and take it back.
//!
//! The server owns the rules: what may be sent, where the turn goes, and that taking back an item no agent has
//! changes nothing. Each command makes one request and says what the server answered.

use api_types::turns::{ReachDto, SendToAgentDto};
use clap::Args;

use super::common::{locate_item, open_item};
use super::show::{held_text, turn_text};
use crate::commands::heap_api::read_text_flag;
use crate::commands::{HeapArgs, ItemArgs};
use crate::lookup::ItemName;
use crate::output::Output;
use crate::{App, CliError};

#[derive(Args, Debug)]
pub struct SendArgs {
    /// The item: its key, team/heap/key, or a link to it
    #[arg(value_name = "ITEM")]
    pub item: String,
    /// Go on through the stable states until the work is done, not just to the next one
    #[arg(long)]
    pub all_the_way: bool,
    /// Something to tell the agent, or - to read it from stdin. At most 2,000 characters
    #[arg(long, value_name = "TEXT")]
    pub line: Option<String>,
    /// Add the item's heap to your default heaps if no agent of yours takes work from it
    #[arg(long)]
    pub accept_heap: bool,
    #[command(flatten)]
    pub heap: HeapArgs,
}

/// The turn the flags of `item send` and `item add --send` ask for.
pub(super) async fn turn_to_send(
    all_the_way: bool,
    line: Option<&str>,
    accept_heap: bool,
    app: &App,
) -> Result<SendToAgentDto, CliError> {
    Ok(SendToAgentDto {
        reach: if all_the_way {
            ReachDto::AllTheWay
        } else {
            ReachDto::One
        },
        goal: None,
        line: match line {
            Some(raw) => Some(read_text_flag(raw, "--line", app).await?),
            None => None,
        },
        accept_heap,
    })
}

/// Sends the item to an agent, to the item's next stable state.
pub async fn run_send(args: SendArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let name = ItemName::parse(&args.item)?;
    let at = locate_item(&args.item, name, args.heap.name.as_deref(), app)?;
    let body = turn_to_send(args.all_the_way, args.line.as_deref(), args.accept_heap, app).await?;
    let (api, key) = at.open(&args.heap.shared, app).await?;
    let sent = api.send_item(&args.item, &key, &body).await?;
    let mut line = format!("Sent {}: {}.", sent.value.key, sent.value.title);
    if let Some(turn) = &sent.value.turn {
        line = format!("{line} {}{}", turn_text(turn), held_text(&sent.value));
    }
    out.result(&sent.body, None, &line)?;
    Ok(())
}

/// Takes the item back from the agent that has it. An item no agent has is answered unchanged, so this succeeds too.
pub async fn run_take_back(args: ItemArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let (api, key) = open_item(&args.item, &args.heap, app).await?;
    let item = api.take_back_item(&args.item, &key).await?;
    let line = format!("No agent has {}: {}.", item.value.key, item.value.title);
    out.result(&item.body, None, &line)?;
    Ok(())
}
