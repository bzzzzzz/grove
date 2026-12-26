//! `upheap tag add <name>`: add a tag to a heap, or with `--team` to a team.

use api_types::tags::{CreateTagDto, TagDto};
use clap::Args;
use domain::tag::TagColor;

use super::refusal::TeamTagWrite;
use super::{TagScope, color_parser};
use crate::commands::HeapArgs;
use crate::commands::heap_api::{TeamApi, open_heap, read_description};
use crate::output::Output;
use crate::{App, CliError};

#[derive(Args, Debug)]
pub struct AddArgs {
    /// The tag's name, 1 to 50 characters, not used by another tag of the heap, or with --team of the team, ignoring
    /// case
    #[arg(id = "tag_name", value_name = "NAME")]
    pub name: String,
    /// What the tag is for. `-` reads all of stdin
    #[arg(long, value_name = "TEXT")]
    pub description: Option<String>,
    /// The tag's colour. Left out, the least used one among the tags the new tag sits among
    #[arg(long, value_name = "COLOR", value_parser = color_parser())]
    pub color: Option<TagColor>,
    /// Add a team tag, which every heap of the team has: the team's slug. Heap tags of the team with this name merge
    /// into it
    #[arg(long, value_name = "TEAM", conflicts_with = "name")]
    pub team: Option<String>,
    /// With --team, confirm the merge a refusal named: the token from its command line
    #[arg(long, value_name = "TOKEN", requires = "team")]
    pub confirm: Option<String>,
    #[command(flatten)]
    pub heap: HeapArgs,
}

/// Adds the tag, with the name as typed: the server checks it. Human output and `--quiet` give the name the
/// server kept, and `--json` the created tag.
pub async fn run(args: AddArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let scope = TagScope::find(args.team.as_deref(), &args.heap, app)?;
    let description = match &args.description {
        Some(raw) => Some(read_description(raw, app).await?),
        None => None,
    };
    let client = app.connect(&args.heap.shared).await?;
    let body = CreateTagDto {
        name: args.name.clone(),
        description,
        color: args.color.map(Into::into),
    };
    let (added, line) = match scope {
        TagScope::Team(team) => {
            let api = TeamApi { client: &client, team };
            let write = TeamTagWrite::Add {
                team,
                name: &args.name,
                description: args.description.as_deref(),
                color: args.color,
            };
            let confirm = args.confirm.as_deref();
            let added = match api.post_confirming::<TagDto>(&["tags"], &body, confirm).await {
                Ok(added) => added,
                Err(err) => return Err(write.refused(err, &api, app).await),
            };
            let line = format!("Added team tag \"{}\" to {team}.", added.value.name);
            (added, line)
        }
        TagScope::Heap(name) => {
            let api = open_heap(name, client).await?;
            let added = api.post::<TagDto>(&["tags"], &body).await?;
            let line = format!("Added tag \"{}\".", added.value.name);
            (added, line)
        }
    };
    out.result(&added.body, Some(&added.value.name), &line)?;
    Ok(())
}
