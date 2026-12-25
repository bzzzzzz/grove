//! Watching a graph's folder, for the service and for `grove watch`.

use crate::Failure;
use notify::{RecursiveMode, Watcher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;
use typed_graph_core::SERVICE;
use typed_graph_files::Ignored;

/// How long `grove watch` waits for the changes that come with one: an editor's save is several.
const GATHER: Duration = Duration::from_millis(50);

/// Calls `on_change` at each change to the graph, until what is returned is dropped.
pub fn watch(root: &Path, on_change: impl Fn() + Send + 'static) -> Result<notify::RecommendedWatcher, String> {
    // Changes are told by their real paths.
    let real = root.canonicalize().map_err(|e| e.to_string())?;
    let watched = real.clone();
    // When the settings can't be read, every change counts: a run too many does no harm.
    let mut ignored = Ignored::read(&real).unwrap_or_default();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        // An error may mean that changes were missed, of the settings too.
        let may_change_settings = event.as_ref().map_or(true, |event| touches_settings(event, &watched));
        if may_change_settings {
            ignored = Ignored::read(&watched).unwrap_or_default();
        }
        if event.is_ok_and(|event| !is_of_interest(&event, &watched, &ignored)) {
            return;
        }
        on_change();
    })
    .map_err(|e| e.to_string())?;
    watcher
        .watch(&real, RecursiveMode::Recursive)
        .map_err(|e| e.to_string())?;
    Ok(watcher)
}

/// Whether an event is a change to the graph: not a file being read, nor one in what isn't part of it. The folders
/// `grove` and git work in aren't: a run writes there too, and would lead to the next.
fn is_of_interest(event: &notify::Event, root: &Path, ignored: &Ignored) -> bool {
    let is_outside = |path: &PathBuf| path.strip_prefix(root).is_ok_and(|below| ignored.is_outside(below));
    let is_aside = !event.paths.is_empty() && event.paths.iter().all(is_outside);
    !event.kind.is_access() && !is_aside
}

/// Whether an event may have changed the settings: it is in the service tree, or says only that something in the root
/// or nowhere in particular did.
fn touches_settings(event: &notify::Event, root: &Path) -> bool {
    let is_there = |path: &PathBuf| path.starts_with(root.join(SERVICE)) || path == root;
    !event.kind.is_access() && (event.paths.is_empty() || event.paths.iter().any(is_there))
}

/// Prints `{"watching":true}` once it watches, then `{"changed":true}` after each change, until it is stopped or nobody
/// reads it. What changed isn't said.
pub fn print_changes(root: &Path, out: &mut dyn Write) -> Result<(), Failure> {
    let (sender, changes) = mpsc::channel();
    let _watcher = watch(root, move || {
        // Nobody is left to tell when the process is ending.
        let _ = sender.send(());
    })
    .map_err(|why| Failure::Unwatched { why })?;
    let mut say = |line: &str| {
        writeln!(out, "{line}")
            .and_then(|()| out.flush())
            .map_err(Failure::Output)
    };
    say(r#"{"watching":true}"#)?;
    while changes.recv().is_ok() {
        std::thread::sleep(GATHER);
        while changes.try_recv().is_ok() {}
        say(r#"{"changed":true}"#)?;
    }
    Ok(())
}
