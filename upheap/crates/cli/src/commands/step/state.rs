//! `upheap step tick | drop | reopen <step>`: move a step to ticked, dropped or back to open.
//!
//! The server owns the rules. The CLI only notices a step that is already where it's asked to go, which it has in
//! hand from the read that gives it the step's version, and then makes no write.

use api_types::common::StepStateDto;
use api_types::steps::StepPatchDto;
use clap::Args;

use super::{ReadStep, step_name};
use crate::commands::HeapArgs;
use crate::commands::item::common::locate_part;
use crate::lookup::{PartKind, PartName};
use crate::output::Output;
use crate::{App, CliError};

#[derive(Args, Debug)]
pub struct StepArgs {
    /// The step: its item's key and its number, such as k3x9a.3. The item may be team/heap/key or a link
    #[arg(value_name = "STEP")]
    pub step: String,
    #[command(flatten)]
    pub heap: HeapArgs,
}

/// The state a command moves a step to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepVerb {
    Tick,
    Drop,
    Reopen,
}

impl StepVerb {
    const fn target(self) -> StepStateDto {
        match self {
            Self::Tick => StepStateDto::Ticked,
            Self::Drop => StepStateDto::Dropped,
            Self::Reopen => StepStateDto::Open,
        }
    }

    const fn past(self) -> &'static str {
        match self {
            Self::Tick => "ticked",
            Self::Drop => "dropped",
            Self::Reopen => "open",
        }
    }
}

/// Moves the step to the verb's state, or says it's there already.
pub async fn run_verb(verb: StepVerb, args: StepArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let name = PartName::parse(PartKind::Step, &args.step)?;
    let at = locate_part(&name, &args.heap, app)?;
    let read = ReadStep::read(&name, at, &args.heap.shared, app).await?;
    if read.step.state == verb.target() {
        let name = step_name(&read.item.value, &read.step);
        out.result(&read.item.body, None, &format!("{name} is already {}.", verb.past()))?;
        return Ok(());
    }
    let patch = StepPatchDto {
        state: Some(verb.target()),
        ..StepPatchDto::default()
    };
    let moved = read.patch(&patch).await?;
    let verb_text = match verb {
        StepVerb::Tick => "Ticked",
        StepVerb::Drop => "Dropped",
        StepVerb::Reopen => "Reopened",
    };
    let now = read.now(&moved.value);
    let line = format!("{verb_text} {}: {}.", step_name(&moved.value, now), now.title);
    out.result(&moved.body, None, &line)?;
    Ok(())
}
