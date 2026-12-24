//! Changes made to the graph from outside: an editor, a sync, the classifier. An event only says that something may have
//! changed; whether it did is told by comparing the graph with what the server last read or wrote, so the server's own
//! writes need no telling apart.

use notify::{RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

/// How long a change waits for others to come with it, as one copy is many of them.
pub const GATHER: Duration = Duration::from_millis(500);

/// A graph's folder being watched: one message for each change that isn't the server's. Dropping it ends the watching.
pub struct Watched {
    _watcher: notify::RecommendedWatcher,
    pub changes: UnboundedReceiver<()>,
}

/// Watches `root`, ignoring what `grove` and this server keep in `.typed-graph/`.
pub fn watch(root: &Path) -> Result<Watched, notify::Error> {
    // Changes are told by their real paths.
    let real = root.canonicalize()?;
    let (sender, changes) = unbounded_channel();
    let watched = real.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        // An error may mean that changes were missed.
        if event.is_ok_and(|event| !is_of_interest(&event, &watched)) {
            return;
        }
        // Nobody is left to tell when the process is ending.
        let _ = sender.send(());
    })?;
    watcher.watch(&real, RecursiveMode::Recursive)?;
    Ok(Watched {
        _watcher: watcher,
        changes,
    })
}

/// Whether an event is a change to the graph: not a file being read, nor one in `.typed-graph/`.
fn is_of_interest(event: &notify::Event, root: &Path) -> bool {
    let working = root.join(".typed-graph");
    let is_aside = |path: &PathBuf| path.starts_with(&working);
    let is_only_aside = !event.paths.is_empty() && event.paths.iter().all(is_aside);
    !event.kind.is_access() && !is_only_aside
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;
    use notify::EventKind;
    use notify::event::{AccessKind, CreateKind};

    fn event(kind: EventKind, path: &str) -> notify::Event {
        notify::Event::new(kind).add_path(PathBuf::from(path))
    }

    #[gtest]
    fn a_change_in_the_graph_counts_and_one_in_the_working_folder_does_not() {
        let root = Path::new("/g");

        expect_that!(
            is_of_interest(&event(EventKind::Create(CreateKind::File), "/g/a/b.md"), root),
            eq(true)
        );
        expect_that!(
            is_of_interest(
                &event(EventKind::Create(CreateKind::File), "/g/.typed-graph/upheap.lock"),
                root
            ),
            eq(false)
        );
        expect_that!(
            is_of_interest(&event(EventKind::Access(AccessKind::Read), "/g/a/b.md"), root),
            eq(false)
        );
    }
}
