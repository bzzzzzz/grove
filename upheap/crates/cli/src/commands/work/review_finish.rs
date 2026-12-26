//! `upheap work review-finish <RUN> [--cost-usd <n>] [--model <name>] [--failure <text>] [--link <url>]...`: finish the
//! review of a run, and record what it cost and left.

use api_types::work::ReviewFinishRequestDto;
use clap::Args;

use super::{in_run_refused, post_to_run};
use crate::commands::SharedArgs;
use crate::output::Output;
use crate::{App, CliError};

#[derive(Args, Debug)]
pub struct ReviewFinishArgs {
    /// The run that was reviewed, as `work claim` printed it
    #[arg(value_name = "RUN")]
    pub run: String,
    /// What the review cost, in US dollars
    #[arg(long, value_name = "USD")]
    pub cost_usd: Option<f64>,
    /// The model the review used
    #[arg(long, value_name = "NAME")]
    pub model: Option<String>,
    /// Why the review failed
    #[arg(long, value_name = "TEXT")]
    pub failure: Option<String>,
    /// An https address the review left, such as a pull request. Repeat for more, up to 3
    #[arg(long = "link", value_name = "URL")]
    pub links: Vec<String>,
    #[command(flatten)]
    pub shared: SharedArgs,
}

/// Finishes the review. Prints `Review finished on run <id>.` with how many links it left, `(2 links)`; `--quiet`
/// prints nothing and `--json` the run. Refused inside a run.
pub async fn run(args: ReviewFinishArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    in_run_refused(app, "review-finish")?;
    let client = app.connect(&args.shared).await?;
    let body = ReviewFinishRequestDto {
        cost_usd: args.cost_usd,
        model: args.model,
        failure: args.failure,
        links: args.links,
    };
    let finished = post_to_run(&client, &args.run, &["review", "finish"], &body).await?;
    let counted = match finished.value.review.as_ref().map_or(0, |review| review.links.len()) {
        0 => String::new(),
        1 => " (1 link)".to_owned(),
        n => format!(" ({n} links)"),
    };
    let line = format!("Review finished on run {}{counted}.", finished.value.id);
    out.result(&finished.body, None, &line)?;
    Ok(())
}
