//! `grove suggest` and `grove suggestions`: what waits for the person, and what comes of it.

use googletest::prelude::*;
use grove_testing::{Home, git, run_with};
use serde_json::{Value, json};
use std::process::Output;

/// A home folder with a graph, `Life`, that has a bag, and a capture in its inbox.
struct Setup(Home);

grove_testing::is_a_home!(Setup, 0);

const BAG: &str = "+++\ndescription = \"A bag\"\n+++\n# Tote\n\nLeather: 2 mm\nThread: black\n";

impl Setup {
    fn new() -> Setup {
        let setup = Setup(Home::default());
        setup.graph("Life");
        setup.write(
            "Life/.tree.toml",
            "[fields]\ndescription = { kind = \"text\" }\n\n[type.template]\n",
        );
        setup.write("Life/Crafts/Bags/Tote.md", BAG);
        setup.write("Life/Inbox/scan0042.pdf", "a scan");
        setup.write("new.pdf", "another scan");
        setup
    }

    fn run(&self, args: &[&str], input: &str) -> Output {
        let mut command = self.grove(args);
        command.args(["--graph", "Life"]).current_dir(self.folder());
        run_with(&mut command, input)
    }

    /// What a command prints, which it must not refuse.
    fn json(&self, args: &[&str], input: &Value) -> Value {
        let output = self.run(args, &input.to_string());
        assert!(output.status.success(), "{args:?}: {}", said(&output));
        serde_json::from_slice(&output.stdout).unwrap_or_default()
    }

    /// The code of its refusal and its exit code.
    fn refused(&self, args: &[&str], input: &str) -> (Option<i32>, String) {
        let output = self.run(args, input);
        let refusal: Value = serde_json::from_slice(&output.stderr).unwrap_or_default();
        (
            output.status.code(),
            refusal["code"].as_str().unwrap_or_default().to_owned(),
        )
    }

    fn accept(&self, suggestion: &Value) -> Output {
        let (id, basis) = (text(&suggestion["id"]), text(&suggestion["basis"]));
        self.run(&["suggestions", "accept", id, "--basis", basis], "")
    }

    fn exists(&self, path: &str) -> bool {
        self.path(path).exists()
    }
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn said(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Files the capture in a folder that isn't there, and links it from the bag.
fn filing(capture: &str) -> Value {
    json!({
        "about": capture,
        "why": "The drawing is titled Handle",
        "edits": [
            {"create": {"under": {"path": "Crafts/Bags"}, "name": "Handles", "fields": {"description": "Handles"}}},
            {"move": {"path": capture}, "to": {"path": "Crafts/Bags/Handles"}, "name": "Handle v4"},
            {"set": {"path": "Crafts/Bags/Handles/Handle v4.pdf"}, "field": "type", "value": "template"},
            {"add": {"path": "Crafts/Bags/Tote"}, "field": "related",
             "value": {"to": {"path": "Crafts/Bags/Handles/Handle v4.pdf"}, "note": "its handle"}},
        ],
    })
}

fn patch() -> Value {
    json!({"edits": [{"patch": {"path": "Crafts/Bags/Tote"}, "diff": "@@ -3 +3 @@\n-Leather: 2 mm\n+Leather: 3 mm\n"}]})
}

#[gtest]
fn a_filing_waits_and_is_then_made_whole() {
    let setup = Setup::new();

    let made = setup.json(&["suggest", "--by", "Claude"], &filing("Inbox/scan0042.pdf"));

    expect_eq!(made["id"], json!("scan0042"));
    expect_eq!(made["by"], json!("Claude"));
    expect_eq!(made["state"], json!("open"));
    expect_eq!(made["why"], json!("The drawing is titled Handle"));
    expect_eq!(made["about"]["path"], json!("Inbox/scan0042.pdf"));
    expect_eq!(made["about"]["inInbox"], json!(true));
    expect_eq!(made["about"]["changed"], json!(false));
    expect_eq!(made["problem"], Value::Null);
    let changes = &made["changes"];
    expect_eq!(changes[0]["path"], json!("Crafts/Bags/Handles"));
    expect_eq!(changes[1]["before"], json!("Inbox/scan0042.pdf"));
    expect_eq!(changes[1]["after"], json!("Crafts/Bags/Handles/Handle v4.pdf"));
    expect_eq!(changes[3]["path"], json!("Crafts/Bags/Tote.md"));
    // Nothing is touched before it is accepted.
    expect_eq!(setup.read("Life/Inbox/scan0042.pdf"), "a scan");
    expect_false!(setup.exists("Life/Inbox/scan0042.pdf.toml"));
    expect_false!(setup.exists("Life/Crafts/Bags/Handles"));
    expect_eq!(setup.read("Life/Crafts/Bags/Tote.md"), BAG);

    let output = setup.accept(&made);

    expect_eq!(said(&output), "");
    expect_eq!(setup.read("Life/Crafts/Bags/Handles/Handle v4.pdf"), "a scan");
    expect_that!(setup.read("Life/Crafts/Bags/Tote.md"), contains_substring("its handle"));
    expect_false!(setup.exists("Life/Inbox/scan0042.pdf"));
    expect_eq!(setup.json(&["suggestions"], &Value::Null), json!([]));
    let filed = setup.json(&["get", "Crafts/Bags/Handles/Handle v4"], &Value::Null);
    expect_eq!(filed["origin"]["unconfirmed"], Value::Null);
}

#[gtest]
fn a_text_is_shown_before_and_after_and_changed_in_part() {
    let setup = Setup::new();

    let made = setup.json(&["suggest"], &patch());

    expect_eq!(made["title"], json!("Suggestion"));
    let change = &made["changes"][0];
    expect_eq!(change["before"], json!("# Tote\n\nLeather: 2 mm\nThread: black\n"));
    expect_eq!(change["after"], json!("# Tote\n\nLeather: 3 mm\nThread: black\n"));
    expect_true!(setup.accept(&made).status.success());
    expect_eq!(setup.read("Life/Crafts/Bags/Tote.md"), BAG.replace("2 mm", "3 mm"));
}

#[gtest]
fn a_patch_is_an_edit_of_apply_too() {
    let setup = Setup::new();
    let edits = json!([
        {"patch": {"path": "Crafts/Bags/Tote"}, "field": "description", "diff": "@@ -1 +1 @@\n-A bag\n+A big bag\n"},
    ]);

    let applied = setup.json(&["apply"], &edits);

    expect_eq!(applied["changed"][0]["fields"]["description"], json!("A big bag"));
    expect_eq!(
        setup.refused(&["apply"], &edits.to_string()),
        (Some(3), "patch_failed".to_owned())
    );
}

#[gtest]
fn what_changed_since_it_was_read_is_not_accepted_unseen() {
    let setup = Setup::new();
    let made = setup.json(
        &["suggest"],
        &json!({"edits": [{"set": {"path": "Crafts/Bags/Tote"}, "field": "description", "value": "A tote"}]}),
    );
    setup.write("Life/Crafts/Bags/Tote.md", &BAG.replace("A bag", "My bag"));

    let args = [
        "suggestions",
        "accept",
        text(&made["id"]),
        "--basis",
        text(&made["basis"]),
    ];
    expect_eq!(setup.refused(&args, ""), (Some(3), "conflict".to_owned()));

    let now = setup.json(&["suggestions", "get", text(&made["id"])], &Value::Null);
    expect_eq!(now["changes"][0]["before"], json!("My bag"));
    expect_eq!(now["changes"][0]["stale"], json!(true));
    expect_true!(setup.accept(&now).status.success());
    expect_that!(setup.read("Life/Crafts/Bags/Tote.md"), contains_substring("A tote"));
}

#[gtest]
fn a_patch_goes_along_with_other_changes_and_says_when_it_does_not_fit() {
    let setup = Setup::new();
    setup.json(&["suggest"], &patch());
    setup.write("Life/Crafts/Bags/Tote.md", &BAG.replace("# Tote", "# Tote\n\nMine"));

    let now = &setup.json(&["suggestions"], &Value::Null)[0];
    expect_eq!(now["problem"], Value::Null);
    expect_that!(
        text(&now["changes"][0]["after"]),
        contains_substring("Mine\n\nLeather: 3 mm")
    );

    setup.write("Life/Crafts/Bags/Tote.md", &BAG.replace("2 mm", "5 mm"));
    let now = &setup.json(&["suggestions"], &Value::Null)[0];
    expect_eq!(now["problem"]["code"], json!("patch_failed"));
    expect_eq!(now["changes"][0]["path"], json!("Crafts/Bags/Tote.md"));
    expect_eq!(setup.accept(now).status.code(), Some(3));
}

#[gtest]
fn two_suggestions_share_a_new_folder_and_a_linked_record() {
    let setup = Setup::new();
    setup.write("Life/Inbox/other.pdf", "other");
    let first = setup.json(&["suggest"], &filing("Inbox/scan0042.pdf"));
    let mut second = filing("Inbox/other.pdf");
    second["edits"][1]["name"] = json!("Strap");
    second["edits"][2]["set"]["path"] = json!("Crafts/Bags/Handles/Strap.pdf");
    second["edits"][3]["value"]["to"]["path"] = json!("Crafts/Bags/Handles/Strap.pdf");
    setup.json(&["suggest"], &second);

    expect_true!(setup.accept(&first).status.success());

    let left = &setup.json(&["suggestions"], &Value::Null)[0];
    expect_eq!(left["id"], json!("other"));
    expect_eq!(left["problem"], Value::Null);
    expect_eq!(left["changes"][0]["exists"], json!(true));
    expect_eq!(said(&setup.accept(left)), "");
    expect_true!(setup.exists("Life/Crafts/Bags/Handles/Handle v4.pdf"));
    expect_true!(setup.exists("Life/Crafts/Bags/Handles/Strap.pdf"));
}

#[gtest]
fn a_rejected_capture_is_deleted_and_another_record_is_not() {
    let setup = Setup::new();
    let filing = setup.json(&["suggest"], &filing("Inbox/scan0042.pdf"));
    let mut change = patch();
    change["about"] = json!("Crafts/Bags/Tote");
    let change = setup.json(&["suggest"], &change);

    for suggestion in [&filing, &change] {
        let (id, basis) = (text(&suggestion["id"]), text(&suggestion["basis"]));
        setup.json(&["suggestions", "reject", id, "--basis", basis], &Value::Null);
    }

    expect_false!(setup.exists("Life/Inbox/scan0042.pdf"));
    expect_eq!(setup.read("Life/Crafts/Bags/Tote.md"), BAG);
    expect_eq!(setup.json(&["suggestions"], &Value::Null), json!([]));
}

#[gtest]
fn a_file_comes_with_its_suggestion() {
    let setup = Setup::new();
    // Its name is taken, so the edits have to follow it to another.
    setup.write("Life/Inbox/new.pdf", "not this");

    let mut suggestion = filing("Inbox/new.pdf");
    suggestion["about"] = Value::Null;
    let made = setup.json(&["suggest", "--file", "new.pdf"], &suggestion);

    expect_eq!(made["about"]["path"], json!("Inbox/new 2.pdf"));
    expect_true!(setup.accept(&made).status.success());
    expect_eq!(setup.read("Life/Crafts/Bags/Handles/Handle v4.pdf"), "another scan");
    expect_eq!(setup.read("Life/Inbox/new.pdf"), "not this");
    expect_eq!(setup.read("new.pdf"), "another scan");
}

#[gtest]
fn a_file_is_not_left_behind_by_a_suggestion_that_is_refused() {
    let setup = Setup::new();
    let edits = json!({"edits": [{"move": {"path": "Inbox/new.pdf"}, "to": {"path": "Nowhere"}}]}).to_string();

    let refused = setup.refused(&["suggest", "--file", "new.pdf"], &edits);

    expect_eq!(refused, (Some(4), "not_found".to_owned()));
    expect_false!(setup.exists("Life/Inbox/new.pdf"));
    expect_false!(setup.exists("Life/Inbox/Suggestions"));
}

#[gtest]
fn a_suggestion_is_commented_on_and_revised() {
    let setup = Setup::new();
    let made = setup.json(&["suggest"], &filing("Inbox/scan0042.pdf"));
    let id = text(&made["id"]);

    let output = setup.run(&["suggestions", "comment", id], " it is a strap\n");
    let asked: Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
    expect_eq!(asked["state"], json!("asked"));
    expect_eq!(asked["comments"][0]["text"], json!("it is a strap"));

    let mut better = filing("Inbox/scan0042.pdf");
    better["why"] = json!("You say it is a strap");
    let old = ["suggestions", "revise", id, "--basis", text(&made["basis"])];
    expect_eq!(
        setup.refused(&old, &better.to_string()),
        (Some(3), "conflict".to_owned())
    );
    let revised = setup.json(
        &["suggestions", "revise", id, "--basis", text(&asked["basis"])],
        &better,
    );
    expect_eq!(revised["state"], json!("open"));
    expect_eq!(revised["why"], json!("You say it is a strap"));
    expect_eq!(revised["comments"], asked["comments"]);
    expect_eq!(revised["about"]["path"], json!("Inbox/scan0042.pdf"));
}

#[gtest]
fn a_capture_has_one_suggestion_and_says_when_it_changed() {
    let setup = Setup::new();
    setup.json(&["suggest"], &filing("Inbox/scan0042.pdf"));

    let again = filing("Inbox/scan0042.pdf").to_string();
    expect_eq!(
        setup.refused(&["suggest"], &again),
        (Some(3), "already_suggested".to_owned())
    );

    setup.write("Life/Inbox/scan0042.pdf", "a better scan");
    let now = &setup.json(&["suggestions"], &Value::Null)[0];
    expect_eq!(now["about"]["changed"], json!(true));

    std::fs::remove_file(setup.path("Life/Inbox/scan0042.pdf")).expect("it is there");
    let now = &setup.json(&["suggestions"], &Value::Null)[0];
    expect_eq!(now["about"]["gone"], json!(true));
    expect_eq!(now["problem"]["code"], json!("not_found"));
}

#[gtest]
fn what_is_only_suggested_is_not_found_by_a_query_or_a_search() {
    let setup = Setup::new();
    setup.json(&["suggest"], &patch());

    expect_eq!(setup.json(&["search", "Suggestion"], &Value::Null), json!([]));
    expect_eq!(
        setup.json(&["query", "where name ~ Suggestion"], &Value::Null),
        json!([])
    );
    let asked_for = setup.json(&["search", "Suggestion", "--scope", "Inbox/Suggestions"], &Value::Null);
    expect_eq!(asked_for.as_array().map(Vec::len), Some(1));
    let problems = &setup.json(&["check"], &Value::Null)["problems"];
    expect_eq!(problems, &json!([]));
}

#[gtest]
fn only_what_is_accepted_is_committed() {
    let setup = Setup::new();
    setup.write(
        "Life/.service/settings/.node.toml",
        "type = \"settings\"\ncommit = true\n",
    );
    let life = setup.path("Life");
    git(&life, &["init", "--quiet"]);
    // Its own identity, as a computer may have none, and nothing of the person's is read.
    for (key, value) in [
        ("user.name", "Committer"),
        ("user.email", "committer@example.com"),
        ("commit.gpgsign", "false"),
    ] {
        git(&life, &["config", key, value]);
    }
    git(&life, &["add", "Crafts", ".tree.toml", "graph.toml", ".service"]);
    git(&life, &["commit", "--quiet", "-m", "start"]);

    let made = setup.json(&["suggest"], &filing("Inbox/scan0042.pdf"));
    expect_eq!(git(&life, &["rev-list", "--count", "HEAD"]).trim(), "1");

    expect_eq!(said(&setup.accept(&made)), "");
    expect_eq!(git(&life, &["log", "-1", "--format=%s"]).trim(), "Accept: scan0042");
    // The inbox stays the person's to commit.
    expect_eq!(git(&life, &["status", "--porcelain"]).trim(), "?? Inbox/");
}

#[gtest]
fn input_that_is_no_suggestion_is_refused() {
    let setup = Setup::new();

    expect_eq!(setup.run(&["suggest"], "[]").status.code(), Some(2));
    expect_eq!(
        setup.refused(&["suggest"], r#"{"edits": [{"improve": 1}]}"#),
        (Some(2), "invalid_edits".to_owned())
    );
    expect_eq!(setup.refused(&["suggest"], "{}").0, Some(3));
    expect_eq!(
        setup.refused(&["suggestions", "get", "none"], ""),
        (Some(4), "not_found".to_owned())
    );
    expect_false!(setup.exists("Life/Inbox/Suggestions"));
}
