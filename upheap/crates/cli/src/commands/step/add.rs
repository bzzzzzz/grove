//! `upheap step add <item> <title>`: add a step to a task.
//!
//! One `POST`, with no read before it: the server owns every rule (a task, an open item, at most 100 steps), and it
//! answers with the whole item, whose newest step, the one with the highest number, is the one added.

use api_types::steps::AddStepDto;
use clap::Args;

use crate::commands::HeapArgs;
use crate::commands::heap_api::read_context;
use crate::commands::item::common::{PartRef, locate_item};
use crate::lookup::{ItemName, PartKind};
use crate::output::{Mode, Output};
use crate::{App, CliError};

#[derive(Args, Debug)]
pub struct AddArgs {
    /// The task: its key, team/heap/key, or a link to it
    #[arg(value_name = "ITEM")]
    pub item: String,
    /// What the step is, 1 to 300 characters
    #[arg(value_name = "TITLE")]
    pub title: String,
    /// Background for the step, read from this file, or from stdin for `-`. Up to 20,000 characters
    #[arg(long, value_name = "FILE")]
    pub context_file: Option<String>,
    /// Put it right after this step, named like k3x9a.2 or by its number, 2. Left out, it goes at the end
    #[arg(long, value_name = "STEP")]
    pub after: Option<String>,
    #[command(flatten)]
    pub heap: HeapArgs,
}

/// Adds the step. Human output names it; `--quiet` prints its name and `--json` the item.
pub async fn run(args: AddArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let name = ItemName::parse(&args.item)?;
    let after = args
        .after
        .as_deref()
        .map(|raw| PartRef::parse(PartKind::Step, raw))
        .transpose()?;
    let at = locate_item(&args.item, name, args.heap.name.as_deref(), app)?;
    let after = after.map(|after| after.number_in(&args.item, &at)).transpose()?;
    let context = match &args.context_file {
        Some(path) => Some(read_context(path, app).await?),
        None => None,
    };
    let (api, key) = at.open(&args.heap.shared, app).await?;
    let body = AddStepDto {
        title: args.title,
        context,
        after,
    };
    let added = api.post_to_open_item(&args.item, &key, "steps", &body).await?;
    // Numbers only grow, so the step just added has the highest.
    let step = added.value.steps.iter().flatten().max_by_key(|step| step.number);
    match (out.mode(), step) {
        (Mode::Json, _) => out.json(&added.body)?,
        (Mode::Quiet, Some(step)) => out.line(&format!("{}.{}", added.value.key, step.number))?,
        (Mode::Human, Some(step)) => {
            out.line(&format!("Added {}.{}: {}.", added.value.key, step.number, step.title))?
        }
        (Mode::Quiet | Mode::Human, None) => {}
    }
    Ok(())
}
