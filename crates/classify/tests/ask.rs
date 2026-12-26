//! `grove classify ask`, run as `grove` runs it: the built executable on a graph, with a shell script as the agent.
//!
//! The `grove` is the one built next to `grove-classify`, which Bazel and `cargo test --workspace` build.

mod common;

use common::{Setup, answer, files, with};
use googletest::prelude::*;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::symlink;

#[gtest]
fn an_answer_that_fits_is_printed_and_nothing_is_written() {
    let setup = Setup::answering(&answer());
    let before = files(&setup.path("graph"));

    let output = setup.ask("Inbox/scan0042");

    expect_eq!(output.err, "");
    expect_eq!(output.code, Some(0));
    let printed: Value = serde_json::from_str(&output.out).unwrap_or_default();
    expect_eq!(printed["capture"], json!("Inbox/scan0042"));
    expect_eq!(printed["answer"]["fields"], json!({"material": "3 mm leather"}));
    expect_eq!(
        printed["form"],
        json!({"place": "Crafts/Bag Handles", "folders": [], "name": "Handle v4", "type": "template",
               "fields": {"material": "3 mm leather"}, "links": []})
    );
    expect_that!(files(&setup.path("graph")), eq(&before));
}

#[gtest]
fn the_agent_is_given_the_capture_alone_with_the_places_and_the_schema() {
    let setup = Setup::new(
        "ls -A > \"$SEEN/listed\"; cat scan0042.txt > \"$SEEN/capture\"; cat > \"$SEEN/question\"; echo \"$1\" > \"$SEEN/schema\"",
    );

    setup.ask("Inbox/scan0042");

    let seen = |name: &str| fs::read_to_string(setup.path(name)).unwrap_or_default();
    expect_eq!(seen("listed"), "scan0042.txt\n");
    expect_eq!(seen("capture"), "Bag handle v4, 3 mm leather");
    let schema: Value = serde_json::from_str(&seen("schema")).unwrap_or_default();
    expect_eq!(schema["properties"]["sure"], json!({"type": "boolean"}));
    let question = seen("question");
    let material: Value = question
        .lines()
        .find_map(|line| serde_json::from_str(line).ok())
        .unwrap_or_default();
    expect_eq!(material["capture"], json!("scan0042.txt"));
    let places: Vec<(&str, &Value)> = material["places"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|place| (place["path"].as_str().unwrap_or_default(), &place["holds"]))
        .collect();
    expect_eq!(
        places,
        vec![
            ("/", &json!(["Books", "Crafts", "Inbox"])),
            ("Books", &json!(["Meyer"])),
            ("Crafts", &json!(["Bag Handles"])),
            ("Crafts/Bag Handles", &json!(["Handle v3"])),
        ]
    );
    expect_eq!(
        material["places"][2]["declares"]["types"]["template"]["fields"]["count"]["kind"],
        json!("number")
    );
}

#[gtest]
fn the_agent_is_given_the_persons_note_on_the_capture() {
    let setup = Setup::new("cat > \"$SEEN/question\"");
    let ask = || {
        setup.ask("Inbox/scan0042");
        fs::read_to_string(setup.path("question")).unwrap_or_default()
    };

    let without = ask();
    setup.write("graph/Inbox/scan0042.txt.toml", "description = \"for the belt bag\"\n");
    let with_note = ask();

    expect_that!(without, not(contains_substring("own note")));
    expect_that!(with_note, contains_substring("own note"));
    expect_that!(
        with_note,
        contains_substring("\"known\":{\"description\":\"for the belt bag\"}")
    );
}

#[gtest]
fn a_command_is_told_to_open_a_link_in_a_capture() {
    let setup = Setup::new("cat > \"$SEEN/question\"");
    let ask = |reference: &str| {
        setup.ask(reference);
        fs::read_to_string(setup.path("question")).unwrap_or_default()
    };
    setup.write(
        "graph/Inbox/shop.md",
        "+++\ndescription = \"a couch\"\n+++\nhttps://example.com/?id=1\n",
    );
    setup.write(
        "graph/Inbox/words.md",
        "https://example.com/?a=1 - cat proof addition to the couch\n",
    );

    expect_that!(ask("Inbox/shop"), contains_substring("The capture holds a link."));
    expect_that!(ask("Inbox/words"), contains_substring("The capture holds a link."));
    expect_that!(
        ask("Inbox/scan0042"),
        not(contains_substring("The capture holds a link."))
    );
}

#[gtest]
fn a_folder_is_given_whole_without_links_out_of_it() {
    let setup = Setup::new("find . -type f -o -type l | LC_ALL=C sort > \"$SEEN/listed\"; cat > \"$SEEN/question\"");
    setup.write("secret", "the owner's");
    setup.write("graph/Inbox/Set/Set.md", "# Set");
    setup.write("graph/Inbox/Set/parts/a.svg", "a");
    setup.write("graph/Inbox/Set/.hidden", "x");
    symlink(setup.path("secret"), setup.path("graph/Inbox/Set/link.txt")).expect("a link");

    setup.ask("Inbox/Set");

    let listed = fs::read_to_string(setup.path("listed")).unwrap_or_default();
    expect_eq!(listed, "./Set/Set.md\n./Set/parts/a.svg\n");
    let question = fs::read_to_string(setup.path("question")).unwrap_or_default();
    expect_that!(question, ends_with("\n[\"Set/Set.md\",\"Set/parts/a.svg\"]\n"));
}

#[gtest]
fn a_folder_is_given_without_what_the_settings_ignore() {
    let setup = Setup::new("find . -type f | LC_ALL=C sort > \"$SEEN/listed\"");
    setup.write(
        "graph/.service/settings/.node.toml",
        "ignore = [\"**/*.psd\", \"**/builds\"]\n",
    );
    for file in [
        "my set.md",
        "a.png",
        "a.png.toml",
        "a.psd",
        "a.psd.toml",
        "builds/builds.txt",
        "builds.txt",
        "Meyer/Meyer.md",
        "Meyer.pdf",
        "parts/c",
        "parts.txt",
    ] {
        setup.write(&format!("graph/Inbox/My_Set/{file}"), "");
    }

    setup.ask("Inbox/My_Set");

    let listed = fs::read_to_string(setup.path("listed")).unwrap_or_default();
    let expected = [
        "Meyer.pdf",
        "Meyer/Meyer.md",
        "a.png",
        "a.png.toml",
        "builds.txt",
        "my set.md",
        "parts.txt",
        "parts/c",
    ];
    expect_eq!(
        listed.lines().collect::<Vec<_>>(),
        expected.map(|file| format!("./My_Set/{file}"))
    );
}

#[gtest]
fn each_kind_of_value_fits_as_the_question_says_to_write_it() {
    let mut answer = answer();
    answer["fields"] = json!({"count": 2, "made": "2026-05-16",
        "after": [{"to": {"path": "Crafts/Bag Handles/Handle v3"}}]});
    let setup = Setup::answering(&answer);

    let output = setup.ask("Inbox/scan0042");

    expect_eq!(output.err, "");
    expect_eq!(output.code, Some(0));
}

#[gtest]
fn a_link_named_like_a_folders_own_file_is_not_followed() {
    let setup = Setup::new("cat Set.md Set/Set.md > \"$SEEN/read\"");
    setup.write("secret", "the owner's");
    setup.write("graph/Inbox/Set/Set.md", "# Set");
    symlink(setup.path("secret"), setup.path("graph/Inbox/Set.md")).expect("a link");

    setup.ask("Inbox/Set");

    let read = fs::read_to_string(setup.path("read")).unwrap_or_default();
    expect_eq!(read, "# Set");
}

#[gtest]
fn an_answer_that_says_what_the_record_is_already_fits() {
    let setup = Setup::answering(
        &json!({"place": "Books", "type": null, "name": "Meyer", "fields": {}, "why": "It is.", "sure": true}),
    );

    let output = setup.ask("Books/Meyer");

    expect_eq!(output.err, "");
    expect_eq!(output.code, Some(0));
}

#[gtest]
fn an_answer_the_graph_cannot_take_is_refused_with_why() {
    let with = |key: &str, value: Value| {
        let mut answer = answer();
        answer[key] = value;
        answer
    };
    let cases = [
        (json!("I think it is a handle"), "invalid type"),
        (with("place", json!("Taxes")), "\"Taxes\" is not one of the places"),
        (with("place", json!("Inbox")), "\"Inbox\" is not one of the places"),
        // The type is declared under Crafts.
        (
            json!({"place": "Books", "type": "template", "name": null, "fields": {}, "why": "", "sure": true}),
            "\"template\" is declared nowhere above",
        ),
        (
            with("fields", json!({"colour": "red"})),
            "\"colour\" is neither built in nor declared",
        ),
        (
            with("fields", json!({"title": "Handle"})),
            "\"title\" is not a field of the type",
        ),
        (with("fields", json!({"count": "two"})), "count takes a number"),
        (
            json!({"place": "Crafts/Bag Handles", "type": "drawing", "name": null, "fields": {}, "why": "", "sure": true}),
            "drawing",
        ),
        (
            json!({"place": "Crafts/Bag Handles", "type": "part", "name": null, "fields": {}, "why": "", "sure": true}),
            "part",
        ),
        (with("name", json!("a/b")), "\"a/b\" holds a character"),
    ];
    for (answer, why) in &cases {
        let setup = Setup::answering(answer);

        let output = setup.ask("Inbox/scan0042");

        expect_eq!(output.code, Some(3), "{answer}");
        expect_that!(output.err, contains_substring(*why));
    }
}

#[gtest]
fn a_place_written_from_the_root_is_the_same_place() {
    let mut answer = answer();
    answer["place"] = json!("/Crafts/Bag Handles");
    let setup = Setup::answering(&answer);

    let output = setup.ask("Inbox/scan0042");

    expect_eq!(output.code, Some(0));
    expect_that!(output.out, contains_substring("\"place\": \"Crafts/Bag Handles\""));
}

#[gtest]
fn without_a_place_the_answer_is_not_sure() {
    let mut answer = answer();
    answer["place"] = Value::Null;
    let setup = Setup::answering(&answer);

    let output = setup.ask("Inbox/scan0042");

    expect_eq!(output.code, Some(0));
    let printed: Value = serde_json::from_str(&output.out).unwrap_or_default();
    expect_eq!(printed["answer"]["sure"], json!(false));
}

#[gtest]
fn an_agent_that_cannot_answer_is_told_apart_from_a_bad_answer() {
    let failing = Setup::new("echo 'Not logged in'; exit 1");
    let missing = Setup::new("");
    missing.configure("[classify]\nagent = [\"/no/such/agent\"]\n");

    let failed = failing.ask("Inbox/scan0042");
    let not_found = missing.ask("Inbox/scan0042");

    expect_eq!(failed.code, Some(5));
    expect_that!(failed.err, contains_substring("Not logged in"));
    expect_eq!(not_found.code, Some(5));
    expect_that!(not_found.err, contains_substring("/no/such/agent"));
}

#[gtest]
fn without_an_agent_it_says_where_to_name_one() {
    let setup = Setup::new("");
    setup.configure("");

    let output = setup.ask("Inbox/scan0042");

    expect_eq!(output.code, Some(6));
    expect_that!(output.err, contains_substring("home/.config/typed-graph/config.toml"));
    expect_that!(output.err, contains_substring("agent = ["));
}

#[gtest]
fn a_record_that_is_not_there_ends_as_tg_does() {
    let setup = Setup::answering(&answer());

    let output = setup.ask("Inbox/nothing");

    expect_eq!(output.code, Some(4));
    expect_that!(output.err, contains_substring("not_found"));
}

#[gtest]
fn a_graph_is_asked_about_with_its_own_agent_and_others_with_the_one_for_all() {
    let setup = Setup::answering(&with(&[("why", json!("for all"))]));
    let own = with(&[("why", json!("its own"))]);
    setup.write("own.sh", &format!("cat <<'END'\n{own}\nEND\n"));
    let for_all = fs::read_to_string(setup.path("home/.config/typed-graph/config.toml")).expect("a configuration");
    let ask_with = |graphs: &str| {
        setup.configure(&format!("{for_all}{graphs}"));
        setup.ask("Inbox/scan0042")
    };
    // The same folder, written another way than `grove` names it.
    std::os::unix::fs::symlink(setup.path("graph"), setup.path("home/papers")).expect("a symlink");
    setup.write("home/other/graph.toml", "");
    let agent = format!("classify.agent = [\"sh\", {:?}]\n", setup.path("own.sh"));

    let its_own = ask_with(&format!(
        "[[graphs]]\nroot = \"~/other\"\n[[graphs]]\nroot = \"~/papers\"\n{agent}"
    ));
    let of_another = ask_with(&format!(
        "[[graphs]]\nroot = \"~/other\"\n{agent}[[graphs]]\nroot = \"~/papers\"\n"
    ));
    let none = ask_with("[[graphs]]\nroot = \"~/papers\"\nclassify.agent = []\n");
    let faults = [
        (
            "[[graphs]]\nroot = \"~/papers\"\nclassify.agnet = [\"sh\"]\n".to_owned(),
            "agnet",
        ),
        (
            "[[graphs]]\nroot = \"~/papers\"\nclasify.agent = [\"sh\"]\n".to_owned(),
            "clasify",
        ),
        (
            "[[graphs]]\nroot = \"~/papers\"\nagent = [\"sh\"]\n".to_owned(),
            "agent isn't a key of [[graphs]]",
        ),
        (format!("[[graphs]]\nroot = \"~/moved\"\n{agent}"), "isn't a full path"),
        (format!("[[graphs]]\nroot = \"papers\"\n{agent}"), "neither a full path"),
        (format!("[[graphs]]\nroot = \"~/\"\n{agent}"), "isn't a full path"),
        (
            format!("[[graph]]\nroot = \"~/papers\"\n{agent}"),
            "[[graph]] isn't known",
        ),
        (
            format!("[[graphs]]\nroot = \"~/papers\"\nextensions = []\n[[graphs]]\nroot = \"~/papers\"\n{agent}"),
            "named twice",
        ),
    ]
    .map(|(graphs, fault)| (ask_with(&graphs), fault));
    let beside_a_lost_one = ask_with(&format!(
        "[[graphs]]\nroot = \"~/moved\"\n{agent}[[graphs]]\nroot = \"~/papers\"\n"
    ));

    expect_that!(its_own.out, contains_substring("its own"));
    expect_that!(of_another.out, contains_substring("for all"));
    expect_that!(beside_a_lost_one.out, contains_substring("for all"));
    // None of these falls back to the agent for all.
    expect_eq!(none.code, Some(6));
    for (output, fault) in &faults {
        expect_eq!((output.code, output.out.as_str()), (Some(6), ""));
        expect_that!(output.err, contains_substring(*fault));
    }
}

#[gtest]
fn a_graph_for_local_models_ends_a_run_and_marks_nothing() {
    let setup = Setup::new("touch \"$SEEN/asked\"");
    setup.turn_on();
    let config = fs::read_to_string(setup.path("home/.config/typed-graph/config.toml")).expect("a configuration");
    setup.configure(&format!(
        "{config}[[graphs]]\nroot = \"~/../graph\"\nmodels = \"local\"\n"
    ));

    let run = setup.classify(&["run"]);
    let status = setup.classify(&["status"]);

    for output in [&run, &status] {
        expect_eq!(output.code, Some(6));
        expect_that!(output.err, starts_with("grove classify: "));
        expect_that!(output.err, contains_substring("only by a model on this computer"));
    }
    expect_eq!(setup.path("asked").exists(), false);
    expect_eq!(setup.get("Inbox/scan0042")["fields"]["classify"], Value::Null);
}

#[gtest]
fn what_the_agent_says_beside_its_answer_is_shown() {
    let setup = Setup::new("echo 'a warning' >&2; printf 'no end' >&2; echo 'Not logged in'; exit 1");

    let output = setup.ask("Inbox/scan0042");

    let script = setup.path("agent.sh");
    expect_eq!(
        output.err,
        format!("a warning\nno endgrove classify: the agent {script:?} failed: exit status: 1\nNot logged in\n")
    );
}
