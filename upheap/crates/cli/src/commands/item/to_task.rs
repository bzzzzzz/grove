//! `upheap item to-task <item>`: make a note or a reminder a task, in place.
//!
//! The server owns the rule that a task never goes back. The CLI only notices an item that is already a task, which
//! it has in hand from the read that gives it the version, and then makes no write.

use api_types::common::KindDto;
use api_types::items::ItemPatchDto;

use super::common::open_item;
use crate::commands::ItemArgs;
use crate::output::Output;
use crate::{App, CliError};

/// Makes the item a task, or says it is one already.
pub async fn run(args: ItemArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let (api, key) = open_item(&args.item, &args.heap, app).await?;
    let item = api.get_item(&args.item, &key).await?;
    if item.value.kind == KindDto::Task {
        out.result(&item.body, None, &format!("{} is already a task.", item.value.key))?;
        return Ok(());
    }
    let patch = ItemPatchDto {
        kind: Some(KindDto::Task),
        ..ItemPatchDto::default()
    };
    let made = api.patch_item(&key, item.value.version, &patch).await?;
    let line = format!("Made {} a task: {}.", made.value.key, made.value.title);
    out.result(&made.body, None, &line)?;
    Ok(())
}
