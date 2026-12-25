//! The commands that only read: what each prints, from a graph that is loaded.

use crate::cli::Command;
use crate::finding::{Finder, Meant};
use crate::{Failure, print_json};
use serde_json::json;
use std::io::Write;
use std::path::Path;
use typed_graph_core::{Graph, QueryOptions, RecordView, Ref, SearchOptions};
use typed_graph_files::{Loaded, read_folder};

/// Whether the command only reads the graph.
pub fn is_reading(command: &Command) -> bool {
    matches!(
        command,
        Command::Get { .. }
            | Command::Tree { .. }
            | Command::Describe { .. }
            | Command::Check { .. }
            | Command::Query { .. }
            | Command::Search { .. }
    )
}

/// Reads the graph at `root` and prints what the command asks of it.
pub fn read(
    home: &Path,
    root: &Path,
    command: Command,
    now: jiff::ZonedDateTime,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), Failure> {
    let meant = ask_meaning(home, &command);
    let loaded = Loaded::new(read_folder(root)?);
    answer(&loaded, &mut Finder::new(home, root), command, meant, now, out, err)
}

/// What the text of a search means, by the model that is named for it.
pub fn ask_meaning(home: &Path, command: &Command) -> Meant {
    match command {
        Command::Search { text, by, .. } => Meant::ask(home, text, *by),
        _ => Meant::Unasked,
    }
}

/// Prints what the command asks of the graph. `now` is what a query's relative dates are counted from. What a search's
/// answer lacks goes to `err`.
pub fn answer(
    loaded: &Loaded,
    finder: &mut Finder,
    command: Command,
    meant: Meant,
    now: jiff::ZonedDateTime,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), Failure> {
    let graph = &loaded.graph;
    match command {
        Command::Get { reference, service } => {
            let idx = graph.resolve(&Ref::parse(&reference))?;
            let mut view = serde_json::to_value(graph.view(idx, service)).map_err(|e| Failure::Output(e.into()))?;
            view["file"] = json!(loaded.files[idx]);
            print_json(out, &view)
        }
        Command::Tree {
            reference,
            depth,
            service,
        } => {
            let idx = graph.resolve(&Ref::parse(&reference.unwrap_or_default()))?;
            print_json(out, &graph.tree(idx, depth, service))
        }
        Command::Describe { reference } => {
            let idx = graph.resolve(&Ref::parse(&reference.unwrap_or_default()))?;
            print_json(out, &graph.describe(idx))
        }
        Command::Check { reference, service } => {
            let idx = graph.resolve(&Ref::parse(&reference.unwrap_or_default()))?;
            print_json(out, &graph.check(idx, service))
        }
        Command::Query { query, scope, service } => {
            let options = QueryOptions {
                scope: resolve_scope(graph, scope)?,
                service,
                now,
            };
            let found = graph.query(&query, &options)?;
            print_json(out, &views(graph, &found, service))
        }
        Command::Search {
            text,
            scope,
            types,
            service,
            replaced,
            by,
        } => {
            let options = SearchOptions {
                scope: resolve_scope(graph, scope)?,
                types,
                service,
                replaced,
            };
            let found = finder.search(loaded, &text, &options, by, meant)?;
            if let Some(lacks) = found.lacks {
                // The answer is there, whether this can be said or not.
                let _ = writeln!(err, "grove: {lacks}");
            }
            let views: Result<Vec<_>, _> = found
                .records
                .into_iter()
                .map(|(idx, is_by_meaning)| {
                    let mut view = serde_json::to_value(graph.view(idx, service))?;
                    if is_by_meaning {
                        view["foundBy"] = json!("meaning");
                    }
                    Ok(view)
                })
                .collect();
            print_json(out, &views.map_err(|e: serde_json::Error| Failure::Output(e.into()))?)
        }
        _ => unreachable!("only the commands that read come here"),
    }
}

/// The record `--scope` names, if given.
fn resolve_scope(graph: &Graph, scope: Option<String>) -> Result<Option<usize>, Failure> {
    Ok(scope.map(|scope| graph.resolve(&Ref::parse(&scope))).transpose()?)
}

fn views(graph: &Graph, found: &[usize], service: bool) -> Vec<RecordView> {
    found.iter().map(|&idx| graph.view(idx, service)).collect()
}
