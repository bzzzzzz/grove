//! A graph, a configuration and an agent to run `grove-classify` with.

// Each test file uses a part of it.
#![allow(dead_code)]

use googletest::prelude::*;
use grove_testing::{Home, keep_secrets_in};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A graph with a capture in its inbox, and a home folder whose configuration names the agent.
pub struct Setup(Home);

grove_testing::is_a_home!(Setup, 0);

pub struct Output {
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

impl Setup {
    /// `agent` is the body of the script, run by `sh` in the capture's folder.
    pub fn new(agent: &str) -> Setup {
        let setup = Setup(Home::default());
        setup.graph("graph");
        setup.write(
            "graph/Crafts/.tree.toml",
            "[type.template]\ndescription = \"A pattern to cut from\"\n[type.template.fields]\n\
             material = { kind = \"text\" }\ncount = { kind = \"number\" }\nmade = { kind = \"date\" }\nafter = { kind = \"link\", many = true }\ntags = { kind = \"text\", many = true }\n\
             [type.drawing]\nmedia = [\"image/svg+xml\"]\n[type.part]\nunder = [\"template\"]\n",
        );
        setup.write("graph/Crafts/Bag Handles/Handle v3.pdf", "v3");
        setup.write("graph/Books/Meyer.txt", "Meyer");
        setup.write("graph/Inbox/scan0042.txt", "Bag handle v4, 3 mm leather");
        setup.write("graph/Inbox/another.txt", "not for the agent");
        setup.program("agent.sh", agent);
        let script = setup.path("agent.sh");
        setup.configure(&format!("[classify]\nagent = [{script:?}, \"{{schema}}\"]\n"));
        setup
    }

    /// An agent that gives this answer.
    pub fn answering(answer: &Value) -> Setup {
        Setup::new(&format!("cat <<'END'\n{answer}\nEND"))
    }

    pub fn configure(&self, config: &str) {
        self.write("home/.config/typed-graph/config.toml", config);
    }

    pub fn ask(&self, reference: &str) -> Output {
        self.classify(&["ask", reference])
    }

    /// Runs `grove classify` with the arguments.
    pub fn classify(&self, args: &[&str]) -> Output {
        self.classify_with(args, "")
    }

    /// Runs `grove classify` with the arguments and this typed. `edit.sh` is the editor.
    pub fn classify_with(&self, args: &[&str], typed: &str) -> Output {
        self.classify_in(args, typed, &[])
    }

    /// The same, with more in the environment.
    pub fn classify_in(&self, args: &[&str], typed: &str, environment: &[(&str, &str)]) -> Output {
        self.write("typed", typed);
        let program = grove_testing::program("grove-classify");
        let output = keep_secrets_in(&self.path("home"), &mut Command::new(program))
            .args(args)
            .env("GROVE_ROOT", self.path("graph"))
            .env("GROVE_BIN", grove())
            .envs(environment.iter().copied())
            .env("SEEN", self.folder())
            .env_remove("VISUAL")
            .env("EDITOR", format!("sh {:?}", self.path("edit.sh")))
            .stdin(fs::File::open(self.path("typed")).expect("the file is there"))
            .output()
            .expect("grove-classify runs");
        Output {
            code: output.status.code(),
            out: String::from_utf8(output.stdout).expect("text"),
            err: String::from_utf8(output.stderr).expect("text"),
        }
    }

    /// Sets the graph up, with `Inbox/scan0042.txt` the only capture.
    pub fn turn_on(&self) {
        fs::remove_file(self.path("graph/Inbox/another.txt")).expect("the file is there");
        let agent = fs::read(self.path("agent.sh")).expect("a script");
        self.write("agent.sh", &format!("#!/bin/sh\ncat <<'END'\n{}\nEND\n", answer()));
        let output = self.classify(&["on"]);
        assert_eq!(output.code, Some(0), "{}", output.err);
        fs::write(self.path("agent.sh"), agent).expect("a script");
    }

    /// Has the service run the classifier on the graph, whose inbox is empty. `more` goes in the classifier's table.
    pub fn serve_empty(&self, more: &str) {
        self.turn_on();
        fs::remove_file(self.path("graph/Inbox/scan0042.txt")).expect("the file is there");
        let config = self.read("home/.config/typed-graph/config.toml");
        let root = self.path("graph");
        self.configure(&format!(
            "{config}{more}[[graphs]]\nroot = {root:?}\nextensions = [\"classify\"]\n"
        ));
    }

    /// Goes over what there is with this typed.
    pub fn review(&self, typed: &str) -> Output {
        let output = self.classify_with(&["review"], typed);
        assert_eq!((output.code, output.err.as_str()), (Some(0), ""), "{}", output.out);
        output
    }

    /// Applies edits with `grove`.
    pub fn apply(&self, edits: &Value, options: &[&str]) {
        self.write("edits.json", &edits.to_string());
        let output = Command::new(grove())
            .arg("--graph")
            .arg(self.path("graph"))
            .arg("apply")
            .args(options)
            .stdin(fs::File::open(self.path("edits.json")).expect("the file is there"))
            .output()
            .expect("grove runs");
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    }

    /// The record as `grove get` prints it.
    pub fn get(&self, reference: &str) -> Value {
        let output = Command::new(grove())
            .arg("--graph")
            .arg(self.path("graph"))
            .args(["get", reference])
            .output()
            .expect("grove runs");
        serde_json::from_slice(&output.stdout).unwrap_or_default()
    }
}

pub fn grove() -> PathBuf {
    grove_testing::program("grove").into()
}

/// The usual answer with some of it changed.
pub fn with(changes: &[(&str, Value)]) -> Value {
    let mut answer = answer();
    for (key, value) in changes {
        answer[*key] = value.clone();
    }
    answer
}

/// The suggestions there are, as `grove suggestions` prints them.
pub fn suggestions(setup: &Setup) -> Vec<Value> {
    let output = Command::new(grove())
        .arg("--graph")
        .arg(setup.path("graph"))
        .arg("suggestions")
        .output()
        .expect("grove runs");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    serde_json::from_slice(&output.stdout).expect("JSON")
}

/// Says something about a suggestion, as the person does. `""` only has it tried again.
pub fn comment(setup: &Setup, id: &str, said: &str) {
    setup.write("said", said);
    let output = Command::new(grove())
        .arg("--graph")
        .arg(setup.path("graph"))
        .args(["suggestions", "comment", id])
        .stdin(fs::File::open(setup.path("said")).expect("the file is there"))
        .output()
        .expect("grove runs");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

/// Every file below a folder with its content.
pub fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(dir).expect("a folder") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            found.insert(path.clone(), fs::read(&path).expect("a file"));
        }
    }
    found
}

pub fn answer() -> Value {
    json!({"place": "Crafts/Bag Handles", "type": "template", "name": "Handle v4",
        "fields": {"material": "3 mm leather", "count": null}, "why": "It says so.", "sure": true})
}

/// The record is a template of 3 mm leather, as the agent's answer says, with nothing else in its fields.
pub fn expect_template(record: &Value) {
    expect_eq!(record["type"], json!("template"));
    expect_eq!(record["fields"], json!({"material": "3 mm leather"}));
}
