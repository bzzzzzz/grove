//! `upheap item to-step <note> --task <task>`: make a note a step of an existing task in the same heap.
//!
//! The server owns the rules: that the item is a note and open, that the task is an open task of the note's heap,
//! and, in a run, that the note is the run's item, which also reaches the run's turn. The CLI resolves the task to
//! its ID and says what happened.

use api_types::common::{ItemDto, MadeStepDto};
use api_types::items::ItemToStepDto;
use clap::Args;

use super::add::item_id_of;
use super::became::say_turn_reached;
use super::common::locate_item;
use crate::commands::ItemArgs;
use crate::lookup::ItemName;
use crate::output::{Mode, Output};
use crate::{App, CliError};

#[derive(Args, Debug)]
pub struct ToStepArgs {
    #[command(flatten)]
    pub state: ItemArgs,
    /// The task that gets the step, named like ITEM. It must be an open task in the same heap
    #[arg(long, value_name = "TASK")]
    pub task: String,
}

/// Makes the note a step at the end of the task's steps, and closes the note as became. In a run, the turn is
/// reached with it.
pub async fn run(args: ToStepArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let note_args = args.state;
    let name = ItemName::parse(&note_args.item)?;
    let task_name = ItemName::parse(&args.task)?;
    let at = locate_item(&note_args.item, name, note_args.heap.name.as_deref(), app)?;
    let (api, key) = at.open(&note_args.heap.shared, app).await?;
    let task_id = item_id_of(task_name, &args.task, &api).await?;
    let note = api
        .post_to_item(&note_args.item, &key, "to-step", &ItemToStepDto { task_id })
        .await?;
    match out.mode() {
        Mode::Json => out.json(&note.body)?,
        Mode::Quiet => {
            if let Some(step) = made_step(&note.value, task_id) {
                out.line(&format!("{}.{}", step.task.key, step.number))?;
            }
        }
        Mode::Human => {
            if let Some(step) = made_step(&note.value, task_id) {
                out.line(&format!(
                    "{} \"{}\" became step {}.{} of {} \"{}\".",
                    note.value.key, note.value.title, step.task.key, step.number, step.task.key, step.task.title
                ))?;
            }
        }
    }
    say_turn_reached(&note.value, app, out)
}

/// The step the note became on the task `task_id`: its newest one there.
fn made_step(note: &ItemDto, task_id: uuid::Uuid) -> Option<&MadeStepDto> {
    note.became_steps
        .as_deref()?
        .iter()
        .rev()
        .find(|step| step.task.id == task_id)
}
