//! What the person is told of a capture made with `grove capture --tell`.

mod common;

use common::{Setup, answer, grove, with};
use googletest::prelude::*;
use serde_json::{Value, json};
use std::fs;
use std::process::Command;
use std::time::{Duration, SystemTime};

/// A graph that is set up and classified by itself, with an empty inbox.
fn on(answer: &Value) -> Setup {
    let setup = Setup::answering(answer);
    setup.turn_on();
    fs::remove_file(setup.path("graph/Inbox/scan0042.txt")).expect("the file is there");
    let config = fs::read_to_string(setup.path("home/.config/typed-graph/config.toml")).expect("a configuration");
    let root = setup.path("graph");
    setup.configure(&format!(
        "{config}[[graphs]]\nroot = {root:?}\nextensions = [\"classify\"]\n"
    ));
    setup
}

fn capture(setup: &Setup, name: &str, options: &[&str]) {
    setup.write(name, "Bag handle v4, 3 mm leather");
    let status = Command::new(grove())
        .arg("--graph")
        .arg(setup.path("graph"))
        .arg("capture")
        .arg(setup.path(name))
        .args(options)
        .env("HOME", setup.path("home"))
        .output()
        .expect("grove runs")
        .status;
    assert!(status.success());
}

fn run(setup: &Setup) {
    let output = setup.classify_in(&["changed"], "", &[("GROVE_EXTENSION", "classify")]);
    assert_eq!(output.code, Some(0), "{}", output.err);
}

fn notices(setup: &Setup) -> Vec<Value> {
    let Ok(folder) = fs::read_dir(setup.path("home/.local/state/typed-graph/notices")) else {
        return Vec::new();
    };
    let read = |entry: std::io::Result<fs::DirEntry>| fs::read(entry.expect("an entry").path()).expect("a file");
    folder
        .map(|entry| serde_json::from_slice(&read(entry)).expect("JSON"))
        .collect()
}

fn notes(setup: &Setup) -> usize {
    fs::read_dir(setup.path("graph/.typed-graph/tell")).map_or(0, Iterator::count)
}

#[gtest]
fn a_filed_capture_is_told_with_its_file_and_only_when_asked() {
    let told = on(&answer());
    let silent = on(&answer());

    capture(&told, "scan.txt", &["--tell"]);
    run(&told);
    run(&told);
    capture(&silent, "scan.txt", &[]);
    run(&silent);

    let root = told.path("graph");
    expect_eq!(
        notices(&told),
        [json!({
            "extension": "classify",
            "title": "Filed in graph",
            "body": "Crafts/Bag Handles/Handle v4",
            "reveal": root.join("Crafts/Bag Handles/Handle v4.txt"),
        })]
    );
    expect_eq!((notes(&told), notes(&silent)), (0, 0));
    expect_eq!(notices(&silent), Vec::<Value>::new());
}

#[gtest]
fn one_that_stays_leads_to_its_place_in_the_review() {
    let unsure = on(&with(&[("sure", json!(false))]));
    let failed = on(&with(&[("place", json!("Taxes"))]));

    for setup in [&unsure, &failed] {
        capture(setup, "à 50% #1.txt", &["--tell"]);
        run(setup);
    }

    let open = "/g/graph/Inbox/%C3%A0%2050%25%20%231";
    expect_eq!(
        notices(&unsure),
        [json!({
            "extension": "classify",
            "title": "graph isn't sure where it goes",
            "body": "à 50% #1: click to go over it",
            "open": open,
        })]
    );
    expect_eq!(
        notices(&failed),
        [json!({
            "extension": "classify",
            "title": "graph couldn't file it",
            "body": "à 50% #1: \"Taxes\" is not one of the places",
            "open": open,
        })]
    );
    expect_eq!((notes(&unsure), notes(&failed)), (0, 0));
}

#[gtest]
fn a_note_goes_with_its_capture_and_when_it_is_old_but_not_while_the_agent_is_down() {
    let setup = on(&answer());
    let agent = fs::read(setup.path("agent.sh")).expect("a script");
    fs::write(setup.path("agent.sh"), "#!/bin/sh\nexit 1\n").expect("a script");
    for name in ["deleted.txt", "old.txt", "waits.txt"] {
        capture(&setup, name, &["--tell"]);
    }
    fs::remove_file(setup.path("graph/Inbox/deleted.txt")).expect("the file is there");
    let long_ago = SystemTime::now() - Duration::from_secs(4 * 24 * 3600);
    for entry in fs::read_dir(setup.path("graph/.typed-graph/tell")).expect("a folder") {
        let path = entry.expect("an entry").path();
        if fs::read_to_string(&path).expect("a note").contains("old.txt") {
            let file = fs::File::options().write(true).open(&path).expect("a note");
            file.set_modified(long_ago).expect("a time");
        }
    }

    let down = setup.classify_in(&["changed"], "", &[("GROVE_EXTENSION", "classify")]);
    let left = notes(&setup);
    fs::write(setup.path("agent.sh"), agent).expect("a script");
    fs::remove_file(setup.path("graph/Inbox/old.txt")).expect("the file is there");
    run(&setup);

    expect_eq!(down.code, Some(5));
    expect_eq!(left, 1);
    expect_eq!(notes(&setup), 0);
    expect_eq!(notices(&setup).len(), 1);
}

#[gtest]
fn two_runs_at_once_tell_of_each_capture_once() {
    // Each capture gets a name of its own, as the agent is given one.
    let setup = on(&with(&[("sure", json!(false))]));
    for number in 0..4 {
        capture(&setup, &format!("scan{number}.txt"), &["--tell"]);
    }

    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| run(&setup));
        }
    });

    let mut told: Vec<_> = notices(&setup).iter().map(|told| told["body"].to_string()).collect();
    told.sort();
    let expected: Vec<_> = (0..4).map(|n| format!("\"scan{n}: click to go over it\"")).collect();
    expect_eq!(told, expected);
    expect_eq!(notes(&setup), 0);
}

#[gtest]
fn a_graph_with_the_folder_name_of_another_is_told_of_by_the_name_the_review_has_it_by() {
    let setup = on(&with(&[("sure", json!(false))]));
    let config = fs::read_to_string(setup.path("home/.config/typed-graph/config.toml")).expect("a configuration");
    let other = setup.path("Work/graph");
    setup.configure(&format!("{config}[[graphs]]\nroot = {other:?}\n"));

    capture(&setup, "scan.txt", &["--tell"]);
    run(&setup);

    let listed = Command::new(grove())
        .arg("graphs")
        .env("HOME", setup.path("home"))
        .output()
        .expect("grove runs");
    let listed: Value = serde_json::from_slice(&listed.stdout).expect("JSON");
    let name = listed[0]["name"].as_str().expect("a name");
    expect_that!(name, starts_with("graph ("));
    let told = notices(&setup);
    expect_eq!(told[0]["title"], json!(format!("{name} isn't sure where it goes")));
    let open = told[0]["open"].as_str().expect("an address").to_owned();
    let folder = name.trim_start_matches("graph (").trim_end_matches(')');
    expect_eq!(open, format!("/g/graph%20%28{folder}%29/Inbox/scan"));
}
