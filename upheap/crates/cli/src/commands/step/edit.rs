//! `upheap step edit <step>`: change a step's title or context.

use api_types::steps::StepPatchDto;
use clap::Args;

use super::{ReadStep, step_name};
use crate::commands::HeapArgs;
use crate::commands::heap_api::read_context;
use crate::commands::item::common::locate_part;
use crate::lookup::{PartKind, PartName};
use crate::output::Output;
use crate::{App, CliError};

#[derive(Args, Debug)]
pub struct EditArgs {
    /// The step: its item's key and its number, such as k3x9a.3. The item may be team/heap/key or a link
    #[arg(value_name = "STEP")]
    pub step: String,
    /// A new title, 1 to 300 characters
    #[arg(long, value_name = "TEXT")]
    pub title: Option<String>,
    /// New background for the step, read from this file, or from stdin for `-`. Up to 20,000 characters
    #[arg(long, value_name = "FILE", conflicts_with = "no_context")]
    pub context_file: Option<String>,
    /// Clear the context
    #[arg(long)]
    pub no_context: bool,
    #[command(flatten)]
    pub heap: HeapArgs,
}

/// Changes the fields given and leaves the rest. `--quiet` prints nothing and `--json` the item.
pub async fn run(args: EditArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let name = PartName::parse(PartKind::Step, &args.step)?;
    if args.title.is_none() && args.context_file.is_none() && !args.no_context {
        out.human_line("Nothing to change: give --title, --context-file or --no-context.")?;
        return Ok(());
    }
    let at = locate_part(&name, &args.heap, app)?;
    let context = match (&args.context_file, args.no_context) {
        (Some(path), _) => Some(Some(read_context(path, app).await?)),
        (None, true) => Some(None),
        (None, false) => None,
    };
    let read = ReadStep::read(&name, at, &args.heap.shared, app).await?;
    let patch = StepPatchDto {
        title: args.title,
        context,
        ..StepPatchDto::default()
    };
    let edited = read.patch(&patch).await?;
    let now = read.now(&edited.value);
    let label = step_name(&edited.value, now);
    let line = if now.version == read.step.version {
        format!("No change to {label}.")
    } else {
        format!("Edited {label}: {}.", now.title)
    };
    out.result(&edited.body, None, &line)?;
    Ok(())
}
