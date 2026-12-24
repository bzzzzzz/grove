//! The notices that `grove notify` leaves for other computers, each in a file whose name is in the order of time.

use super::Graph;
use super::devices::Device;
use crate::api::{Notice, Notices};
use grove_local::graph_limit::encode_part;
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// Before every name of a file.
const START: &str = "0";

/// What a file holds.
#[derive(Deserialize)]
struct Left {
    graph: Option<PathBuf>,
    reveal: Option<String>,
    #[serde(flatten)]
    notice: Notice,
}

fn folder(home: &Path) -> PathBuf {
    home.join(".local/state/typed-graph/shared-notices")
}

/// Those left after the one named `after` that the device may see. Without `after`, none, and where to start.
pub fn read(home: &Path, after: Option<&str>, device: &Device, graphs: &[Graph]) -> Notices {
    let mut names: Vec<String> = std::fs::read_dir(folder(home))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| Some(entry.file_name().to_str()?.strip_suffix(".json")?.to_owned()))
        .filter(|name| !name.starts_with('.'))
        .collect();
    names.sort();
    let Some(after) = after else {
        return Notices {
            last: names.pop().unwrap_or_else(|| START.to_owned()),
            notices: Vec::new(),
        };
    };
    names.retain(|name| name.as_str() > after);
    let notices = names
        .iter()
        .filter_map(|name| std::fs::read(folder(home).join(format!("{name}.json"))).ok())
        .filter_map(|text| serde_json::from_slice(&text).ok())
        .filter_map(|left| show(left, device, graphs))
        .collect();
    Notices {
        last: names.pop().unwrap_or_else(|| after.to_owned()),
        notices,
    }
}

/// The notice as the device may see it: of a graph it has, or, without a graph, of an extension whose page it has. What
/// a click would open and the device can't is left out.
fn show(left: Left, device: &Device, graphs: &[Graph]) -> Option<Notice> {
    let Left {
        graph,
        reveal,
        mut notice,
    } = left;
    let has_page = |name: &str| device.pages.iter().any(|page| page == name);
    let graph = match graph {
        None if has_page(&notice.extension) => None,
        None => return None,
        Some(root) => {
            let real = root.canonicalize().ok()?;
            Some(
                graphs
                    .iter()
                    .find(|graph| graph.root.canonicalize().is_ok_and(|root| root == real))?,
            )
        }
    };
    if !has_page(&notice.extension) {
        notice.open = None;
    }
    // The file is on this computer, so it is shown in the reader.
    if let (Some(file), Some(graph), true) = (reveal, graph, has_page("browse")) {
        notice.open = in_reader(graph, Path::new(&file));
        if notice.open.is_some() {
            notice.extension = "browse".to_owned();
        }
    }
    Some(notice)
}

/// The path in the reader of a file of the graph.
fn in_reader(graph: &Graph, file: &Path) -> Option<String> {
    let below = match file.strip_prefix(&graph.root) {
        Ok(below) => below.to_path_buf(),
        Err(_) => {
            let (file, root) = (file.canonicalize().ok()?, graph.root.canonicalize().ok()?);
            file.strip_prefix(root).ok()?.to_path_buf()
        }
    };
    let path: String = below
        .iter()
        .map(|part| format!("/{}", encode_part(&part.to_string_lossy())))
        .collect();
    (!path.is_empty()).then(|| format!("/g/{}{path}", encode_part(&graph.name)))
}
