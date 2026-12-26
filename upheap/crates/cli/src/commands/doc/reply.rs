//! `upheap doc reply <doc> <comment> (<TEXT> | --file <FILE|->)`: reply in the thread of a comment on a document.
//!
//! One `POST`, with no read before it. The server answers with the number of the reply and every comment of the
//! document; a reply to a reply goes in the root's thread, which the new comment's `reply_to` says.

use api_types::documents::AddDocumentReplyDto;
use clap::Args;

use super::parse_comment_number;
use crate::commands::HeapArgs;
use crate::commands::comment::read_comment;
use crate::commands::item::common::locate_part;
use crate::lookup::{PartKind, PartName};
use crate::output::Output;
use crate::{App, CliError};

#[derive(Args, Debug)]
pub struct ReplyArgs {
    /// The document: k3x9a.d1 or team/heap/k3x9a.d1
    #[arg(value_name = "DOCUMENT")]
    pub document: String,
    /// The comment to reply to: c3 or 3. A reply to a reply goes in the same thread
    #[arg(value_name = "COMMENT", value_parser = parse_comment_number)]
    pub comment: u32,
    /// The reply: Markdown, up to 20,000 characters. Or use --file
    #[arg(value_name = "TEXT", conflicts_with = "file", required_unless_present = "file")]
    pub text: Option<String>,
    /// Read the reply from this file, or from stdin for `-`. Up to 20,000 characters
    #[arg(long, value_name = "FILE")]
    pub file: Option<String>,
    #[command(flatten)]
    pub heap: HeapArgs,
}

/// Adds the reply. Human output names it and its thread; `--quiet` prints its number and `--json` the server's body.
pub async fn run(args: ReplyArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let name = PartName::parse(PartKind::Document, &args.document)?;
    let at = locate_part(&name, &args.heap, app)?;
    let body = read_comment(args.text, args.file.as_deref(), app).await?;
    let (api, key) = at.open(&args.heap.shared, app).await?;
    let added = api
        .post_document_comment(&key, name.number, Some(args.comment), &AddDocumentReplyDto { body })
        .await?;
    let number = added.value.added;
    let reply = added.value.comments.iter().find(|comment| comment.number == number);
    let thread = reply.and_then(|reply| reply.reply_to).unwrap_or(number);
    let line = format!("Replied on {key}.d{} (c{number}, in c{thread}'s thread).", name.number);
    out.result(&added.body, Some(&format!("c{number}")), &line)?;
    Ok(())
}
