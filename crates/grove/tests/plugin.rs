//! The Claude Code plugin in `plugins/grove`: what its hook tells a session, and that the edits its skills show work.

use googletest::prelude::*;
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tempfile::TempDir;

fn plugin() -> PathBuf {
    grove_testing::repository("plugins/grove").into()
}

/// A home folder with these graphs, each with a folder `Books`, and what more its entry says.
fn home_with(graphs: &[(&str, &str)]) -> TempDir {
    let home = TempDir::new().expect("a temp dir");
    let mut config = String::new();
    for (name, more) in graphs {
        let books = home.path().join(name).join("Books");
        fs::create_dir_all(&books).expect("a folder");
        fs::write(home.path().join(name).join("graph.toml"), "format = \"0.1\"\n").expect("a file");
        fs::write(
            books.join(".node.toml"),
            format!("description = \"What {name} has to read\"\n"),
        )
        .expect("a file");
        config += &format!("[[graphs]]\nroot = \"~/{name}\"\n{more}\n");
    }
    fs::create_dir_all(home.path().join(".config/typed-graph")).expect("a folder");
    fs::write(home.path().join(".config/typed-graph/config.toml"), config).expect("a file");
    home
}

/// What the hook prints, with `grove` on the PATH or without, and with this variable set.
fn start(home: &TempDir, has_grove: bool, variable: Option<&str>) -> String {
    let program = grove_testing::program("grove");
    let bin = Path::new(&program).parent().expect("its folder");
    let path = if has_grove {
        format!("{}:/usr/bin:/bin", bin.display())
    } else {
        "/usr/bin:/bin".to_owned()
    };
    let mut command = Command::new(plugin().join("hooks/session-start.sh"));
    command
        .env_clear()
        .env("HOME", home.path())
        .env("PATH", path)
        .current_dir(home.path());
    if let Some(name) = variable {
        command.env(name, "x");
    }
    let output = command.output().expect("the hook runs");
    expect_eq!(output.status.code(), Some(0));
    expect_eq!(String::from_utf8_lossy(&output.stderr), "");
    String::from_utf8(output.stdout).expect("UTF-8")
}

#[gtest]
fn a_session_is_told_the_rules_and_what_each_graph_holds_but_not_of_a_private_one() {
    let home = home_with(&[("Life", ""), ("Private", "models = \"local\"")]);

    let told = start(&home, true, None);

    expect_that!(told, starts_with("# Grove"));
    let graphs = &told[told.find("\n[\n").expect("the graphs")..];
    let graphs: Value = serde_json::from_str(graphs).expect("JSON");
    expect_eq!(graphs[0]["name"], "Life");
    expect_eq!(graphs[0]["folders"][0]["description"], "What Life has to read");
    expect_eq!(graphs[1]["name"], "Private");
    expect_eq!(graphs[1]["models"], "local");
    expect_eq!(graphs[1].get("folders"), None);
    expect_that!(told, not(contains_substring("What Private has to read")));
}

#[gtest]
fn a_session_is_told_nothing_where_there_is_nothing_to_read() {
    let life = home_with(&[("Life", "")]);

    expect_eq!(start(&life, false, None), "", "no grove");
    expect_eq!(start(&life, true, Some("GROVE_EXTENSION")), "", "run by an extension");
    expect_eq!(start(&life, true, Some("UPHEAP_RUN")), "", "run by Upheap");
    expect_eq!(start(&home_with(&[]), true, None), "", "no graph");
    let private = home_with(&[("Private", "models = \"local\"")]);
    expect_eq!(start(&private, true, None), "", "only a private graph");
    fs::remove_dir_all(life.path().join("Life")).expect("removed");
    expect_eq!(start(&life, true, None), "", "a graph that is gone");
}

#[gtest]
fn the_edits_the_setup_skill_shows_make_a_graph_without_problems() {
    let skill = fs::read_to_string(plugin().join("skills/setup/SKILL.md")).expect("the skill");
    let edits = skill
        .split("```json")
        .nth(1)
        .and_then(|rest| rest.split("```").next())
        .expect("the edits");
    let home = home_with(&[]);
    let grove = |args: &[&str], input: &str| -> Value {
        let mut child = Command::new(grove_testing::program("grove"))
            .args(args)
            .env("HOME", home.path())
            .current_dir(home.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("grove runs");
        let mut stdin = child.stdin.take().expect("stdin");
        stdin.write_all(input.as_bytes()).expect("written");
        drop(stdin);
        let output = child.wait_with_output().expect("grove ends");
        serde_json::from_slice(&output.stdout).unwrap_or_default()
    };
    fs::create_dir(home.path().join("G")).expect("a folder");
    grove(&["init", "G"], "");

    let applied = grove(&["--graph", "G", "apply", "--as", "agent"], edits);
    fs::create_dir(home.path().join("G/Trips/2026-08 Lake")).expect("a folder");
    let trip = grove(&["--graph", "G", "get", "Trips/2026-08 Lake"], "");
    let report = grove(&["--graph", "G", "check"], "");

    expect_eq!(applied["problems"].as_array().map(Vec::len), Some(0));
    expect_eq!(trip["resolved"]["name"], "trip");
    expect_eq!(report["problems"].as_array().map(Vec::len), Some(0));
}
