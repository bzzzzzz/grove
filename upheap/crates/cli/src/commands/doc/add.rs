//! `upheap doc add <item> --file <FILE|->`: publish a document on an item, as its version 1.
//!
//! The local images the document names are uploaded first (see `images`). Then one `POST`, with no read before it:
//! the server owns every rule (the title, a source that isn't blank, an unarchived heap).

use clap::Args;

use super::{PublicationArgs, publish, read_publication};
use crate::commands::HeapArgs;
use crate::commands::item::common::locate_item;
use crate::lookup::ItemName;
use crate::output::Output;
use crate::{App, CliError};

#[derive(Args, Debug)]
pub struct AddArgs {
    /// The item: its key, team/heap/key, or a link to it
    #[arg(value_name = "ITEM")]
    pub item: String,
    #[command(flatten)]
    pub publication: PublicationArgs,
    #[command(flatten)]
    pub heap: HeapArgs,
}

/// Publishes the document. Output as for [`publish`].
pub async fn run(args: AddArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let name = ItemName::parse(&args.item)?;
    let at = locate_item(&args.item, name, args.heap.name.as_deref(), app)?;
    let publication = read_publication(args.publication, app).await?;
    let (api, key) = at.open(&args.heap.shared, app).await?;
    publish(&api, (&args.item, &key), None, publication, app, out).await
}
