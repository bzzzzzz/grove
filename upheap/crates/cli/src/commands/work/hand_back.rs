//! `upheap work hand-back --reason <text>`: the run found nothing to do for the turn's goal and gives the turn back.
//!
//! It takes no item: the run knows it. The item's stage doesn't change and nothing opens after it; the item is the
//! person's again, and the run isn't counted as a failure.

use api_types::work::HandBackRequestDto;
use clap::Args;

use super::{current_run, post_to_run};
use crate::commands::SharedArgs;
use crate::output::Output;
use crate::{App, CliError};

#[derive(Args, Debug)]
pub struct HandBackArgs {
    /// Why there was nothing to do, in a line or two
    #[arg(long, value_name = "TEXT")]
    pub reason: String,
    #[command(flatten)]
    pub shared: SharedArgs,
}

/// Hands the turn back. Prints `Handed back: k3x9a is yours again.`; `--quiet` prints nothing and `--json` the run.
/// Needs `UPHEAP_RUN`.
pub async fn run(args: HandBackArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let run = current_run(app, "hand-back")?.to_owned();
    let client = app.connect(&args.shared).await?;
    let body = HandBackRequestDto { reason: args.reason };
    let handed = post_to_run(&client, &run, &["hand-back"], &body).await?;
    out.result(
        &handed.body,
        None,
        &format!("Handed back: {} is yours again.", handed.value.item.key),
    )?;
    Ok(())
}
