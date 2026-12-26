//! `upheap work next [--heap <heap>]...`: the item an agent would work on next, without taking it.
//!
//! No claim and no run: a script that wants to look before it takes uses this, and a person can check that what is
//! "next" follows the heap's ranking.

use api_types::work::WorkNextDto;

use super::{QueueArgs, journey, nothing_to_do_text, read_queue};
use crate::output::{Cell, Mode, Output, Tone};
use crate::{App, CliError};

/// Prints the first item of the queue: `k3x9a  Rotate the certs   Work   note → with context`, with `started, ready
/// to go on` when a run has already worked on its send. Nothing to do prints how many items wait for you. `--quiet`
/// prints the key, or nothing; `--json` the server's answer. Exit 0 either way.
pub async fn run(args: QueueArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let next = read_queue::<WorkNextDto>("next", &args, app).await?;
    match (out.mode(), &next.value.item) {
        (Mode::Json, _) => out.json(&next.body)?,
        (Mode::Quiet, Some(item)) => out.line(&item.key)?,
        (Mode::Quiet, None) => {}
        (Mode::Human, Some(item)) => {
            let mut row = vec![
                Cell::toned(item.key.clone(), Tone::Strong),
                Cell::new(item.title.clone()),
                Cell::new(item.heap.name.clone()),
                Cell::new(journey(item)),
            ];
            if item.started {
                row.push(Cell::toned("started, ready to go on", Tone::Dim));
            }
            out.table(&[row])?;
        }
        (Mode::Human, None) => out.line(&nothing_to_do_text(next.value.waiting_count))?,
    }
    Ok(())
}
