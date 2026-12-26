//! `upheap doc list <item>`: the documents on an item, oldest first.
//!
//! One `GET` of the item's documents.

use api_types::documents::DocumentListDto;

use super::{AuthorMarks, document_rows};
use crate::commands::ItemArgs;
use crate::commands::item::common::open_item;
use crate::output::{Mode, Output};
use crate::{App, CliError};

/// Prints the documents. `--quiet` prints their names, one per line, and `--json` the server's body.
pub async fn run(args: ItemArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let (api, key) = open_item(&args.item, &args.heap, app).await?;
    let list = api.get_documents::<DocumentListDto>(&args.item, &key, None).await?;
    let marks = AuthorMarks::for_run(app);
    match out.mode() {
        Mode::Json => out.json(&list.body)?,
        Mode::Quiet => {
            for document in &list.value.documents {
                out.line(&format!("{key}.d{}", document.number))?;
            }
        }
        Mode::Human => {
            if list.value.documents.is_empty() {
                out.line(&format!("No documents on {key}."))?;
            }
            out.table(&document_rows(&key, &list.value.documents, marks))?;
        }
    }
    Ok(())
}
