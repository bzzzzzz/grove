//! A graph that is kept answers as one that is read anew, whatever happened to its files.

use googletest::prelude::*;
use std::fs::{self, File, FileTimes};
use std::path::Path;
use std::time::{Duration, SystemTime};
use tempfile::TempDir;
use typed_graph_core::Ref;
use typed_graph_files::{KeptGraph, SETTLES_WITHIN};

fn graph(files: &[(&str, &str)]) -> TempDir {
    let dir = TempDir::new().expect("a temp dir");
    write(dir.path(), "graph.toml", "format = \"0.1\"\n");
    for (path, content) in files {
        write(dir.path(), path, content);
    }
    dir
}

fn write(root: &Path, path: &str, content: &str) {
    let full = root.join(path);
    fs::create_dir_all(full.parent().expect("a parent")).expect("created folders");
    fs::write(full, content).expect("written file");
}

/// The graph's paths, titles and content hashes, as the kept graph has them.
fn seen(kept: &mut KeptGraph) -> Vec<String> {
    let graph = &kept.read().expect("a readable graph").graph;
    let root = graph.resolve(&Ref::parse("")).expect("the root");
    let mut lines = Vec::new();
    list(
        &serde_json::to_value(graph.tree(root, None, true)).expect("JSON"),
        &mut lines,
    );
    lines
}

fn list(node: &serde_json::Value, lines: &mut Vec<String>) {
    let record = &node["record"];
    lines.push(format!(
        "{} {} {}",
        record["path"], record["title"], record["content"]["hash"]
    ));
    for child in node["children"].as_array().into_iter().flatten() {
        list(child, lines);
    }
}

#[gtest]
fn every_kind_of_change_is_seen_at_the_next_use() {
    let dir = graph(&[
        ("a.md", "one"),
        ("scan.pdf", "12345"),
        ("Old/b.md", "b"),
        ("skipped/x.md", "x"),
    ]);
    let root = dir.path().canonicalize().expect("a real path");
    let mut kept = KeptGraph::new(&root);
    let mut expect_fresh = |what: &str| {
        expect_eq!(seen(&mut kept), seen(&mut KeptGraph::new(&root)), "{what}");
    };
    expect_fresh("at first");
    std::thread::sleep(SETTLES_WITHIN + Duration::from_millis(100));
    expect_fresh("once settled");
    expect_fresh("again");

    // The same size, and the time set back: only the hash and the stamp's `changed` tell.
    let before = fs::metadata(root.join("scan.pdf"))
        .and_then(|found| found.modified())
        .expect("a time");
    write(&root, "scan.pdf", "54321");
    let file = File::options()
        .write(true)
        .open(root.join("scan.pdf"))
        .expect("the file");
    file.set_times(FileTimes::new().set_modified(before)).expect("set");
    expect_fresh("other bytes of the same size and time");
    write(&root, "a.md.toml", "title = \"Named\"\n");
    expect_fresh("metadata beside a file");
    fs::rename(root.join("Old"), root.join("New")).expect("renamed");
    expect_fresh("a renamed folder");
    fs::remove_file(root.join("a.md")).expect("removed");
    expect_fresh("a removed file");
    write(&root, ".service/settings.toml", "ignore = [\"skipped\"]\n");
    write(&root, ".service/settings/.node.toml", "ignore = [\"skipped\"]\n");
    expect_fresh("the settings");
}

#[gtest]
fn two_changes_at_once_are_both_seen() {
    let dir = graph(&[("a.pdf", "0")]);
    let mut kept = KeptGraph::new(dir.path());
    for n in 0..50 {
        let digit = (n % 10).to_string();
        write(dir.path(), "a.pdf", &digit);
        expect_eq!(seen(&mut kept), seen(&mut KeptGraph::new(dir.path())), "change {n}");
    }
}

#[gtest]
fn a_graph_that_was_unreadable_is_read_once_it_can_be() {
    let dir = graph(&[("a.md", "one")]);
    let mut kept = KeptGraph::new(dir.path());
    fs::rename(dir.path().join("graph.toml"), dir.path().join("away")).expect("renamed");
    expect_true!(kept.read().is_err());
    fs::rename(dir.path().join("away"), dir.path().join("graph.toml")).expect("renamed");
    expect_that!(seen(&mut kept).len(), eq(2));
}

/// For the time it takes on a real graph: `KEPT_GRAPH=<root> cargo test --release -p typed-graph-files --test kept -- --ignored --nocapture`.
#[test]
#[ignore = "measures a graph of the person who runs it"]
fn how_long_it_takes() {
    let root = std::env::var_os("KEPT_GRAPH").expect("KEPT_GRAPH");
    let mut kept = KeptGraph::new(&Path::new(&root).canonicalize().expect("a real path"));
    for _ in 0..4 {
        let start = SystemTime::now();
        kept.read().expect("a readable graph");
        println!("{:?}", start.elapsed().unwrap_or_default());
    }
}
