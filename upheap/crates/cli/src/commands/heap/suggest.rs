//! `upheap heap suggest --why <why>`: suggest a change to a heap's context or links, as an agent in a run or a review.
//!
//! One `POST`. The heap doesn't change: the person accepts, edits or dismisses the suggestion in the web app, and the
//! run goes on meanwhile.

use api_types::heaps::HeapLinkDto;
use api_types::suggestions::{HeapSuggestionDto, SuggestHeapChangeDto};
use clap::{ArgGroup, Args};

use super::edit::parse_link;
use crate::commands::HeapArgs;
use crate::commands::heap_api::{open_named_heap, read_context_if_given};
use crate::output::{Mode, Output};
use crate::{App, CliError};

#[derive(Args, Debug)]
#[command(group(ArgGroup::new("what").args(["context_file", "link"]).required(true).multiple(true)))]
pub struct SuggestArgs {
    /// The heap's whole new context, read from this file, or from stdin for `-`: what is there now with your change in
    /// it. Up to 20,000 characters
    #[arg(long, value_name = "FILE")]
    pub context_file: Option<String>,
    /// A link to add, or a new address for the one with that name: NAME=URL (repeatable)
    #[arg(long, value_name = "NAME=URL", value_parser = parse_link)]
    pub link: Vec<(String, String)>,
    /// Why, in a line or two, for the person who decides
    #[arg(long, value_name = "WHY")]
    pub why: String,
    #[command(flatten)]
    pub heap: HeapArgs,
}

/// Suggests the change. A run has one suggestion for each heap, so another takes its place. Human output says that it
/// waits for the person; `--quiet` prints nothing and `--json` the suggestion.
pub async fn run(args: SuggestArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let context = read_context_if_given(args.context_file.as_deref(), app).await?;
    let api = open_named_heap(args.heap.name.as_deref(), &args.heap.shared, app).await?;
    let request = SuggestHeapChangeDto {
        context,
        links: args
            .link
            .into_iter()
            .map(|(name, url)| HeapLinkDto { name, url })
            .collect(),
        why: args.why,
    };
    let suggested = api.post::<HeapSuggestionDto>(&["suggestions"], &request).await?;
    match out.mode() {
        Mode::Json => out.json(&suggested.body)?,
        Mode::Quiet => {}
        Mode::Human => out.line(&format!(
            "Suggested to the person for {}. Nothing changes until they accept it, so go on.",
            api.heap
        ))?,
    }
    Ok(())
}
