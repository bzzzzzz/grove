//! `grove capture`: what comes to be in the inbox, and under which name.

use googletest::prelude::*;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::process::{Command, Output};
use tempfile::TempDir;

/// A home folder with a graph, `Life`, and files beside it.
struct Setup {
    dir: TempDir,
}

impl Setup {
    fn new() -> Setup {
        let setup = Setup {
            dir: TempDir::new().expect("a temp dir"),
        };
        setup.write("Life/graph.toml", "format = \"0.1\"\n");
        setup.write("Life/.tree.toml", "[fields]\ndescription = { kind = \"text\" }\n");
        setup.write("scan.pdf", "a scan");
        setup
    }

    fn path(&self, path: &str) -> PathBuf {
        self.dir.path().join(path)
    }

    fn write(&self, path: &str, content: &str) {
        let path = self.path(path);
        fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
        fs::write(path, content).expect("a file");
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.path(path)).unwrap_or_default()
    }

    /// The names in a folder, sorted.
    fn list(&self, path: &str) -> Vec<String> {
        let entries = fs::read_dir(self.path(path)).into_iter().flatten().flatten();
        let mut names: Vec<_> = entries
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// Run in the home folder, which is no graph.
    fn capture(&self, args: &[&str]) -> Output {
        Command::new(grove_testing::program("grove"))
            .arg("capture")
            .args(args)
            .env("HOME", self.dir.path())
            .current_dir(self.dir.path())
            .output()
            .expect("grove runs")
    }

    /// Whether nothing is left of what was being copied.
    fn is_clean(&self) -> bool {
        self.list("Life/.typed-graph")
            .iter()
            .all(|name| name == ".gitignore" || name == "lock")
    }
}

fn record(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_default()
}

fn error(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[gtest]
fn a_file_is_copied_with_the_note_as_its_description() {
    let setup = Setup::new();

    let output = setup.capture(&["scan.pdf", "--note", " for the fencing mask ", "--graph", "Life"]);

    expect_eq!(error(&output), "");
    expect_eq!(record(&output)["path"], json!("Inbox/scan"));
    expect_eq!(
        record(&output)["fields"],
        json!({"description": "for the fencing mask"})
    );
    expect_eq!(setup.read("Life/Inbox/scan.pdf"), "a scan");
    expect_eq!(setup.read("scan.pdf"), "a scan");
    expect_true!(setup.is_clean());
}

#[gtest]
fn a_taken_name_gets_a_number() {
    let setup = Setup::new();
    // What is left of a capture that was moved out by hand.
    setup.write("Life/Inbox/scan 2.pdf.toml", "description = \"another\"\n");

    for _ in 0..2 {
        setup.capture(&["scan.pdf", "--graph", "Life"]);
    }

    expect_eq!(
        setup.list("Life/Inbox"),
        vec!["scan 2.pdf.toml", "scan 3.pdf", "scan.pdf"]
    );
}

#[gtest]
fn a_capture_is_told_from_what_is_there() {
    let setup = Setup::new();
    setup.write("Life/Inbox/model.zip", "zipped");
    setup.write("Life/Inbox/parts/a.stl", "a");
    setup.write("model/lid.stl", "lid");
    setup.write("model.zip.toml", "title = \"not about the zip\"\n");
    setup.write("Parts.zip", "parts");
    setup.write("model.stl", "another extension");

    for name in ["model", "model.zip.toml", "Parts.zip", "model.stl"] {
        let output = setup.capture(&[name, "--note", "- mine", "--graph", "Life"]);
        expect_eq!(error(&output), "");
        expect_eq!(record(&output)["fields"], json!({"description": "- mine"}));
    }

    let mut names = setup.list("Life/Inbox");
    names.retain(|name| !setup.read(&format!("Life/Inbox/{name}")).contains("- mine"));
    expect_eq!(
        names,
        vec![
            "Parts 2.zip",
            "model 2",
            "model.stl",
            "model.zip",
            "model.zip 2.toml",
            "parts"
        ]
    );
}

#[gtest]
fn a_folder_comes_with_all_in_it() {
    let setup = Setup::new();
    setup.write("v1.2/parts/lid.stl", "lid");
    setup.write("v1.2/box.stl", "box");
    symlink("box.stl", setup.path("v1.2/latest")).expect("a link");

    for note in ["first", "second"] {
        let output = setup.capture(&["v1.2", "--note", note, "--graph", "Life"]);
        expect_eq!(record(&output)["fields"], json!({"description": note}));
    }

    expect_eq!(setup.list("Life/Inbox"), vec!["v1.2", "v1.2 2"]);
    expect_eq!(setup.read("Life/Inbox/v1.2 2/parts/lid.stl"), "lid");
    expect_eq!(setup.read("Life/Inbox/v1.2 2/latest"), "box");
}

#[gtest]
fn a_text_is_a_note_named_by_its_first_words() {
    let setup = Setup::new();
    let long = "A jig for punching belt holes at an even distance, held by the edge of the bench";
    for text in [
        "# Idea: a jig?\n\nFor belts.",
        long,
        "https://example.com/thing:12",
        "...\n",
        "- buy milk",
        "Inbox",
    ] {
        let output = setup.capture(&["--text", text, "--graph", "Life"]);
        expect_eq!(error(&output), "");
    }

    expect_eq!(
        setup.list("Life/Inbox"),
        vec![
            "A jig for punching belt holes at an even distance, held by.md",
            "Idea a jig.md",
            // The inbox's own content would be in `Inbox.md`.
            "Inbox 2.md",
            "Note.md",
            "buy milk.md",
            "https example.com thing 12.md",
        ]
    );
    expect_eq!(setup.read("Life/Inbox/Idea a jig.md"), "# Idea: a jig?\n\nFor belts.\n");
}

#[gtest]
fn a_capture_that_cant_be_whole_leaves_nothing() {
    let setup = Setup::new();
    setup.write("Life/.tree.toml", "[fields]\ndescription = { kind = \"number\" }\n");
    setup.write(".hidden", "x");

    for (args, why) in [
        (vec!["scan.pdf", "--note", "a note"], "description"),
        (vec![".hidden"], "files.path_ignored"),
        (vec!["missing.pdf"], "missing.pdf"),
        // It would be copied into itself.
        (vec!["."], "files.holds_graph"),
    ] {
        let output = setup.capture(&[&args[..], &["--graph", "Life"]].concat());
        expect_ne!(output.status.code(), Some(0), "{args:?}");
        expect_that!(error(&output), contains_substring(why));
    }

    expect_eq!(setup.list("Life/Inbox"), Vec::<String>::new());
    expect_true!(setup.is_clean());
}

#[gtest]
fn a_graph_is_found_by_the_name_of_its_folder() {
    let setup = Setup::new();
    setup.write("docs/Papers/graph.toml", "format = \"0.1\"\n");
    let graph = |root: &str| format!("[[graphs]]\nroot = \"~/{root}\"\nextensions = []\n");
    let configure = |roots: &[&str]| {
        let config: String = roots.iter().map(|root| graph(root)).collect();
        setup.write(".config/typed-graph/config.toml", &config);
    };

    configure(&["Life", "docs/Papers"]);
    let found = setup.capture(&["--text", "one", "--graph", "papers"]);
    let unknown = setup.capture(&["--text", "two", "--graph", "Work"]);
    // Two of the name: neither is guessed.
    configure(&["docs/Papers", "old/Papers"]);
    let unclear = setup.capture(&["--text", "three", "--graph", "Papers"]);

    expect_eq!(error(&found), "");
    expect_eq!(unknown.status.code(), Some(6));
    expect_eq!(unclear.status.code(), Some(6));
    expect_eq!(setup.list("docs/Papers/Inbox"), vec!["one.md"]);
    // Nothing is made for a name that isn't known.
    expect_eq!(setup.list(""), vec![".config", "Life", "docs", "scan.pdf"]);
}

#[gtest]
fn what_becomes_of_a_capture_is_asked_for_only_where_an_extension_runs() {
    let setup = Setup::new();
    let configure = |extensions: &str| {
        setup.write(
            ".config/typed-graph/config.toml",
            &format!("[[graphs]]\nroot = \"~/Life\"\nextensions = [{extensions}]\n"),
        );
    };
    let tell = |text: &str| {
        setup
            .capture(&["--text", text, "--tell", "--graph", "Life"])
            .status
            .code()
    };

    configure("");
    let without = (tell("one"), setup.list("Life/.typed-graph/tell"));
    configure("\"probe\"");
    let with = tell("two");
    let notes = setup.list("Life/.typed-graph/tell");

    expect_eq!(without, (Some(0), vec![]));
    expect_eq!((with, notes.len()), (Some(0), 1));
    let note = format!("Life/.typed-graph/tell/{}", notes[0]);
    expect_eq!(setup.read(&note), r#"{"path":"Inbox/two.md"}"#);

    // Nobody read it.
    let file = fs::File::options()
        .write(true)
        .open(setup.path(&note))
        .expect("the note");
    file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(4 * 24 * 3600))
        .expect("a time");
    setup.capture(&["--text", "three", "--graph", "Life"]);
    expect_eq!(setup.list("Life/.typed-graph/tell"), Vec::<String>::new());
}
