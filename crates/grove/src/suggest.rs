//! `grove suggest` and `grove suggestions`: changes that wait for the person's yes.

use crate::access::Chain;
use crate::cli::Settle;
use crate::{Failure, kept, print_json, print_written};
use std::io::{Read, Write};
use std::path::Path;
use typed_graph_core::ApplyOptions;
use typed_graph_files::{Draft, accept, comment, find, reject, revise, suggest as keep, suggestions};

pub fn suggest(
    home: &Path,
    root: &Path,
    chain: &Chain,
    file: Option<&Path>,
    by: Option<String>,
    input: &mut dyn Read,
    out: &mut dyn Write,
) -> Result<(), Failure> {
    let mut draft = read_draft(input)?;
    draft.by = chain.last().map(str::to_owned).or(by).or(draft.by);
    let made = keep(root, draft, file, &now(), &mut kept::hashes(home, root))?;
    print_json(out, &made)
}

/// Prints all suggestions without a step.
pub fn settle(
    home: &Path,
    root: &Path,
    step: Option<Settle>,
    input: &mut dyn Read,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), Failure> {
    let hashes = &mut kept::hashes(home, root);
    let one = match step {
        None => return print_json(out, &suggestions(root, hashes)?),
        Some(Settle::Accept { id, basis, author }) => {
            let options = ApplyOptions {
                author,
                ..Default::default()
            };
            return print_written(&accept(root, &id, &basis, &options, hashes)?, out, err);
        }
        Some(Settle::Get { id }) => find(root, &id, hashes),
        Some(Settle::Reject { id, basis }) => reject(root, &id, &basis, hashes),
        Some(Settle::Revise { id, basis }) => revise(root, &id, &basis, read_draft(input)?, hashes),
        Some(Settle::Comment { id }) => comment(root, &id, &read_text(input)?, &now(), hashes),
    }?;
    print_json(out, &one)
}

fn now() -> String {
    jiff::Timestamp::now().to_string()
}

fn read_text(input: &mut dyn Read) -> Result<String, Failure> {
    let mut text = String::new();
    input.read_to_string(&mut text).map_err(Failure::Input)?;
    Ok(text)
}

fn read_draft(input: &mut dyn Read) -> Result<Draft, Failure> {
    serde_json::from_str(&read_text(input)?).map_err(Failure::Suggestion)
}
