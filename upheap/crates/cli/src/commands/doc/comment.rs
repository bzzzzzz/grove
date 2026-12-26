//! `upheap doc comment <doc> [--block <KEY>] [--version <N>] (<TEXT> | --file <FILE|->)`: comment on a document, on one of its
//! blocks or on the whole of it.
//!
//! One `POST`, with no read before it: the server owns every rule (the text, the version and the block existing, an
//! unarchived heap), and it answers with the number of the comment added and every comment of the document.

use api_types::documents::AddDocumentCommentDto;
use clap::Args;

use crate::commands::HeapArgs;
use crate::commands::comment::CommentTextArgs;
use crate::commands::item::common::locate_part;
use crate::lookup::{PartKind, PartName};
use crate::output::Output;
use crate::{App, CliError};

#[derive(Args, Debug)]
pub struct CommentArgs {
    /// The document: k3x9a.d1 or team/heap/k3x9a.d1
    #[arg(value_name = "DOCUMENT")]
    pub document: String,
    /// Comment on the block with this key (see `doc show --blocks`). On the whole document without it
    #[arg(long, value_name = "KEY")]
    pub block: Option<String>,
    /// The version the comment is made on, which the block must be of. The latest without it
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(std::num::NonZeroU32))]
    pub version: Option<std::num::NonZeroU32>,
    #[command(flatten)]
    pub text: CommentTextArgs,
    #[command(flatten)]
    pub heap: HeapArgs,
}

/// Adds the comment. Human output names it; `--quiet` prints its number and `--json` the server's body.
pub async fn run(args: CommentArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let name = PartName::parse(PartKind::Document, &args.document)?;
    let at = locate_part(&name, &args.heap, app)?;
    let body = args.text.read(app).await?;
    let (api, key) = at.open(&args.heap.shared, app).await?;
    let request = AddDocumentCommentDto {
        body,
        version: args.version,
        block: args.block,
    };
    let added = api.post_document_comment(&key, name.number, None, &request).await?;
    let comment = format!("c{}", added.value.added);
    let line = format!("Commented on {key}.d{} ({comment}).", name.number);
    out.result(&added.body, Some(&comment), &line)?;
    Ok(())
}
