//! `upheap step move <step> (--after <step> | --first)`: move a step to another place in its task.
//!
//! The server owns the rules, among them that the step to go after is one of the item's. The CLI reads the step
//! for its version, as the other step commands do, and sends the place in a patch.

use api_types::steps::StepPatchDto;
use clap::{ArgGroup, Args};

use super::{ReadStep, step_name};
use crate::commands::HeapArgs;
use crate::commands::item::common::{PartRef, locate_part};
use crate::lookup::{PartKind, PartName};
use crate::output::Output;
use crate::{App, CliError};

#[derive(Args, Debug)]
#[command(group = ArgGroup::new("place").required(true).args(["after", "first"]))]
pub struct MoveArgs {
    /// The step: its item's key and its number, such as k3x9a.3. The item may be team/heap/key or a link
    #[arg(value_name = "STEP")]
    pub step: String,
    /// Put it right after this step, named like k3x9a.2 or by its number, 2
    #[arg(long, value_name = "STEP")]
    pub after: Option<String>,
    /// Put it before every other step
    #[arg(long)]
    pub first: bool,
    #[command(flatten)]
    pub heap: HeapArgs,
}

/// Moves the step. Human output says where it went; `--quiet` prints its name and `--json` the item.
pub async fn run(args: MoveArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let name = PartName::parse(PartKind::Step, &args.step)?;
    let after = args
        .after
        .as_deref()
        .map(|raw| PartRef::parse(PartKind::Step, raw))
        .transpose()?;
    let at = locate_part(&name, &args.heap, app)?;
    let after = after.map(|after| after.number_in(&name.item_typed, &at)).transpose()?;
    let read = ReadStep::read(&name, at, &args.heap.shared, app).await?;
    let patch = StepPatchDto {
        after: Some(after),
        ..StepPatchDto::default()
    };
    let moved = read.patch(&patch).await?;
    let now = read.now(&moved.value);
    let label = step_name(&moved.value, now);
    let line = match after {
        _ if now.version == read.step.version => format!("No change to {label}: it is there already."),
        Some(after) => format!("Moved {label} after {}.{after}.", moved.value.key),
        None => format!("Moved {label} to the top."),
    };
    out.result(&moved.body, Some(&label), &line)?;
    Ok(())
}
