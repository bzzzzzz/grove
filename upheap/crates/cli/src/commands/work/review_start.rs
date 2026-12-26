//! `upheap work review-start <RUN>`: start the review of a run that ended.
//!
//! What a loop calls after the run ended: the items the review adds are then written with `UPHEAP_REVIEW` set to the
//! run.

use clap::Args;

use super::{in_run_refused, post_to_run};
use crate::commands::SharedArgs;
use crate::output::Output;
use crate::{App, CliError};

#[derive(Args, Debug)]
pub struct ReviewStartArgs {
    /// The run to review, as `work claim` printed it
    #[arg(value_name = "RUN")]
    pub run: String,
    #[command(flatten)]
    pub shared: SharedArgs,
}

/// Starts the review. Prints `Review started on run <id> (<key>).`; `--quiet` prints nothing and `--json` the run.
/// Refused inside a run.
pub async fn run(args: ReviewStartArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    in_run_refused(app, "review-start")?;
    let client = app.connect(&args.shared).await?;
    let started = post_to_run(&client, &args.run, &["review"], &serde_json::json!({})).await?;
    out.result(
        &started.body,
        None,
        &format!(
            "Review started on run {} ({}).",
            started.value.id, started.value.item.key
        ),
    )?;
    Ok(())
}
