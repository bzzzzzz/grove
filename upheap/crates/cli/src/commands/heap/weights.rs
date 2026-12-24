//! `upheap heap weights [<heap>]`: change a heap's ranking weights in one save.

use api_types::heaps::{HeapDto, HeapWeightsPatchDto, HeapWeightsResultDto};
use api_types::tags::TagListDto;
use clap::Args;
use domain::parameter::Weight;

use crate::client::NO_QUERY;
use crate::commands::SharedArgs;
use crate::commands::heap::show::{render_weights, tag_order_names};
use crate::commands::heap_api::{HeapApi, named_heap, resolve_heap_handle};
use crate::lookup::resolve_tags;
use crate::output::{Mode, Output};
use crate::{App, CliError};

#[derive(Args, Debug)]
pub struct WeightsArgs {
    /// team/heap, or a heap slug only one of your teams has. Without it, the default heap
    #[arg(value_name = "HEAP")]
    pub heap: Option<String>,
    /// The weight of need, 0 to 100
    #[arg(long, value_name = "N", value_parser = parse_weight)]
    pub need: Option<u16>,
    /// The weight of how long an item has waited, 0 to 100
    #[arg(long, value_name = "N", value_parser = parse_weight)]
    pub age: Option<u16>,
    /// The weight of the due date, 0 to 100
    #[arg(long, value_name = "N", value_parser = parse_weight)]
    pub deadline: Option<u16>,
    /// The weight of value per effort (impact and effort together), 0 to 100
    #[arg(long, value_name = "N", value_parser = parse_weight)]
    pub value: Option<u16>,
    /// The weight of the heap's tag order, 0 to 100
    #[arg(long, value_name = "N", value_parser = parse_weight)]
    pub tags: Option<u16>,
    /// A tag to rank, by name or ID. Repeat for more, the highest first; they replace the heap's tag order
    #[arg(long = "tag-order", value_name = "NAME")]
    pub tag_order: Vec<String>,
    #[command(flatten)]
    pub shared: SharedArgs,
}

/// Reads a weight: a whole number from 0 to 100.
fn parse_weight(raw: &str) -> Result<u16, String> {
    match raw.trim().parse::<u16>() {
        Ok(weight) if weight <= Weight::MAX => Ok(weight),
        _ => Err(format!("`{raw}` isn't a whole number from 0 to {}", Weight::MAX)),
    }
}

/// Sends one save with the weights given, and says whether anything changed. `--json` prints the server's body and
/// `--quiet` nothing. The server decides who may change weights.
pub async fn run(args: WeightsArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let nothing_given = args.need.is_none()
        && args.age.is_none()
        && args.deadline.is_none()
        && args.value.is_none()
        && args.tags.is_none()
        && args.tag_order.is_empty();
    if nothing_given {
        if out.mode() == Mode::Human {
            out.line("Nothing to change: give --need, --age, --deadline, --value, --tags or --tag-order.")?;
        }
        return Ok(());
    }
    let name = named_heap(args.heap.as_deref(), app)?;
    let client = app.client(app.server(&args.shared)?)?;
    let token = app.access_token(&client).await?;
    let handle = resolve_heap_handle(name, &client, &token).await?;
    let api = HeapApi {
        client: &client,
        token: &token,
        heap: &handle,
    };
    let current = api.get::<HeapDto>(&[], NO_QUERY).await?;
    let tag_order = if args.tag_order.is_empty() {
        None
    } else {
        let tags = api.get::<TagListDto>(&["tags"], NO_QUERY).await?;
        Some(resolve_tags(&args.tag_order, &tags.value, &handle)?)
    };
    let patch = HeapWeightsPatchDto {
        need: args.need.map(i64::from),
        age: args.age.map(i64::from),
        deadline: args.deadline.map(i64::from),
        value: args.value.map(i64::from),
        tags: args.tags.map(i64::from),
        tag_order,
    };
    let saved = api
        .patch::<HeapWeightsResultDto>(&["weights"], current.value.version, &patch)
        .await?;
    match out.mode() {
        Mode::Json => out.json(&saved.body)?,
        Mode::Quiet => {}
        Mode::Human if saved.value.heap.version == current.value.version => {
            out.line(&format!("No change to {handle}."))?;
        }
        Mode::Human => {
            out.line(&format!("Updated the weights of {handle}."))?;
            out.line("")?;
            let tag_order = tag_order_names(&saved.value.heap, &api).await?;
            render_weights(&saved.value.heap.weights, &tag_order, out)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use googletest::prelude::*;

    use super::*;

    #[gtest]
    fn a_flag_weight_is_a_whole_number_from_0_to_100() {
        expect_that!(parse_weight("0"), ok(eq(&0)));
        expect_that!(parse_weight("100"), ok(eq(&100)));
        for raw in ["101", "-1", "", "x", "2.5"] {
            expect_that!(parse_weight(raw), err(anything()));
        }
    }
}
