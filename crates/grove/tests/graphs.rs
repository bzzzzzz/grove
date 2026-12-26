//! `grove graphs`: the graphs of the configuration, and whether each can be used. And `grove guide`, which needs none.

use googletest::prelude::*;
use serde_json::{Value, json};
use std::fs;
use std::process::Command;
use tempfile::TempDir;

/// Runs `grove graphs` with this home folder, from a folder that is no graph.
fn graphs(home: &TempDir) -> (Option<i32>, Value, String) {
    let output = Command::new(grove_testing::program("grove"))
        .arg("graphs")
        .env("HOME", home.path())
        .current_dir(home.path())
        .output()
        .expect("grove runs");
    let out = serde_json::from_slice(&output.stdout).unwrap_or_default();
    (
        output.status.code(),
        out,
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[gtest]
fn the_graphs_come_in_the_order_of_the_configuration_with_what_is_wrong_with_one() {
    let home = TempDir::new().expect("a temp dir");
    fs::create_dir_all(home.path().join("Life")).expect("a folder");
    fs::write(home.path().join("Life/graph.toml"), "format = \"0.1\"\n").expect("a file");
    fs::create_dir_all(home.path().join(".config/typed-graph")).expect("a folder");
    let old = home.path().join("Old");
    let config = format!(
        "[[graphs]]\nroot = \"~/Life\"\nextensions = [\"classify\"]\n[[graphs]]\nroot = {old:?}\nextensions = []\n"
    );
    fs::write(home.path().join(".config/typed-graph/config.toml"), config).expect("a file");

    let (code, out, err) = graphs(&home);

    let life = home.path().join("Life");
    expect_eq!((code, err.as_str()), (Some(0), ""));
    expect_eq!(
        out,
        json!([
            {"name": "Life", "root": life, "usable": true, "extensions": ["classify"]},
            {"name": "Old", "root": old, "usable": false,
             "problem": format!("there is no graph.toml in {}", old.display()), "extensions": []},
        ])
    );
}

#[gtest]
fn graphs_whose_folders_have_one_name_are_told_apart_and_found_by_the_names_given() {
    let home = TempDir::new().expect("a temp dir");
    let roots = ["Work/Notes", "Home/notes", "A/Old/Plans", "B/Old/Plans", "Life"];
    let mut config = String::new();
    for root in roots {
        fs::create_dir_all(home.path().join(root)).expect("a folder");
        fs::write(home.path().join(root).join("graph.toml"), "format = \"0.1\"\n").expect("a file");
        config += &format!("[[graphs]]\nroot = \"~/{root}\"\n");
    }
    // The same folder again is the same graph, not another of its name.
    config += "[[graphs]]\nroot = \"~/Life/\"\n";
    fs::create_dir_all(home.path().join(".config/typed-graph")).expect("a folder");
    fs::write(home.path().join(".config/typed-graph/config.toml"), config).expect("a file");
    fs::write(home.path().join("Home/notes/Mine.md"), "x").expect("a file");
    let finds_mine = |graph: &str| {
        let output = Command::new(grove_testing::program("grove"))
            .args(["--graph", graph, "get", "Mine"])
            .env("HOME", home.path())
            .current_dir(home.path())
            .output()
            .expect("grove runs");
        output.status.success()
    };

    let (_, out, err) = graphs(&home);

    let names: Vec<_> = out
        .as_array()
        .into_iter()
        .flatten()
        .map(|graph| &graph["name"])
        .collect();
    expect_eq!(
        names,
        [
            "Notes (Work)",
            "notes (Home)",
            "Plans (Old, A)",
            "Plans (Old, B)",
            "Life",
            "Life"
        ],
        "{err}"
    );
    expect_true!(finds_mine("notes (Home)"));
    expect_false!(finds_mine("Notes (Work)"));
    expect_false!(finds_mine("Notes"));
}

#[gtest]
fn without_a_configuration_there_are_no_graphs() {
    let home = TempDir::new().expect("a temp dir");

    let (code, out, err) = graphs(&home);

    expect_eq!((code, out, err.as_str()), (Some(0), json!([]), ""));
}

#[gtest]
fn a_telegram_table_in_the_configuration_is_left_to_the_bot() {
    let home = TempDir::new().expect("a temp dir");
    fs::create_dir_all(home.path().join(".config/typed-graph")).expect("a folder");
    let config = "[[graphs]]\nroot = \"~/Life\"\n[telegram]\nowner = 5\ngraphs = [\"~/Life\"]\n";
    fs::write(home.path().join(".config/typed-graph/config.toml"), config).expect("a file");

    let (code, out, err) = graphs(&home);

    expect_eq!((code, err.as_str()), (Some(0), ""));
    expect_eq!(out[0]["name"], json!("Life"));
}

#[gtest]
fn the_guide_needs_no_graph_and_no_configuration_that_can_be_read() {
    let home = TempDir::new().expect("a temp dir");
    fs::create_dir_all(home.path().join(".config/typed-graph")).expect("a folder");
    fs::write(
        home.path().join(".config/typed-graph/config.toml"),
        "not a configuration",
    )
    .expect("a file");

    let output = Command::new(grove_testing::program("grove"))
        .arg("guide")
        .env("HOME", home.path())
        .current_dir(home.path())
        .output()
        .expect("grove runs");

    let guide = String::from_utf8_lossy(&output.stdout);
    expect_eq!(output.status.code(), Some(0));
    expect_eq!(String::from_utf8_lossy(&output.stderr), "");
    expect_that!(guide, starts_with("grove "));
    expect_that!(guide, contains_substring("\nFor agents\n"));
    expect_eq!(graphs(&home).0, Some(6));
}
