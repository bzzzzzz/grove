//! `upheap doc revise <doc> --file <FILE|->`: publish the next version of a document.
//!
//! The local images the document names are uploaded first (see `images`). Then one `POST`, with no read before it:
//! the server owns every rule, and a `404` is the item or the document not being there.

use clap::Args;

use super::{PublicationArgs, publish, read_publication};
use crate::commands::HeapArgs;
use crate::commands::item::common::locate_part;
use crate::lookup::{PartKind, PartName};
use crate::output::Output;
use crate::{App, CliError};

#[derive(Args, Debug)]
pub struct ReviseArgs {
    /// The document: k3x9a.d1 or team/heap/k3x9a.d1
    #[arg(value_name = "DOCUMENT")]
    pub document: String,
    #[command(flatten)]
    pub publication: PublicationArgs,
    #[command(flatten)]
    pub heap: HeapArgs,
}

/// Publishes the version. Output as for [`publish`].
pub async fn run(args: ReviseArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let name = PartName::parse(PartKind::Document, &args.document)?;
    let at = locate_part(&name, &args.heap, app)?;
    let publication = read_publication(args.publication, app).await?;
    let (api, key) = at.open(&args.heap.shared, app).await?;
    let item = (name.item_typed.as_str(), key.as_str());
    publish(&api, item, Some(name.number), publication, app, out).await
}
