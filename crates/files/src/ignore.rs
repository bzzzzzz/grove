//! What is in a graph's folder but not in the graph: the settings' `ignore` (files-design.md, "The service tree").

use crate::error::ReadError;
use crate::read::{GRAPH_FILE, NODE_FILE, TREE_FILE, read_service};
use std::path::{Component, Path, PathBuf};
use typed_graph_core::{FieldValue, RecordInput, SERVICE, path_matches};

/// The patterns of the settings' `ignore`.
#[derive(Debug, Default)]
pub struct Ignored {
    root: PathBuf,
    patterns: Vec<String>,
}

impl Ignored {
    /// Reads the settings of the graph at `root`, and nothing else of it.
    pub fn read(root: &Path) -> Result<Ignored, ReadError> {
        let records = read_service(root)?;
        let patterns = match setting(&records, "ignore") {
            Some(FieldValue::Many(values)) => values
                .iter()
                .filter_map(|value| match value {
                    FieldValue::Text(pattern) => Some(pattern.clone()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        Ok(Ignored {
            root: root.to_path_buf(),
            patterns,
        })
    }

    /// Whether a pattern matches the path, relative to the root, or a folder it is in. The service tree is never
    /// matched, as the settings are in it.
    pub fn matches(&self, path: &Path) -> bool {
        if self.patterns.is_empty() || path.starts_with(SERVICE) {
            return false;
        }
        let names: Vec<String> = names(path).collect();
        (1..=names.len()).any(|depth| {
            self.patterns
                .iter()
                .any(|pattern| path_matches(pattern, &names[..depth]))
        })
    }

    /// Whether what is at the path, relative to the root, can't matter to the graph: it is matched, or it has a dot
    /// name that isn't one the graph reads, or is in such a folder. Metadata is read whatever the patterns say, and so
    /// is judged by what it is about.
    pub fn is_outside(&self, path: &Path) -> bool {
        let has_dot_name = names(path).enumerate().any(|(depth, name)| {
            let is_read = name == NODE_FILE || name == TREE_FILE || (depth == 0 && name == SERVICE);
            name.starts_with('.') && !is_read
        });
        has_dot_name || self.matches(&self.subject(path))
    }

    /// The file or folder a file of metadata is about, or the path itself when it isn't one.
    fn subject(&self, path: &Path) -> PathBuf {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let home = path.parent().unwrap_or(path);
        if name == NODE_FILE || name == TREE_FILE || path == Path::new(GRAPH_FILE) {
            return home.to_path_buf();
        }
        let beside = name.strip_suffix(".toml").map(|file| home.join(file));
        beside
            .filter(|file| self.root.join(file).is_file())
            .unwrap_or_else(|| path.to_path_buf())
    }
}

fn names(path: &Path) -> impl Iterator<Item = String> {
    path.components().filter_map(|part| match part {
        Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
        _ => None,
    })
}

/// A field of the settings record.
pub(crate) fn setting<'a>(records: &'a [RecordInput], name: &str) -> Option<&'a FieldValue> {
    let settings = records.iter().find(|record| {
        record.name == "settings"
            && record
                .home
                .is_some_and(|home| records[home].name == SERVICE && records[home].home == Some(0))
    })?;
    settings.fields.get(name)
}
