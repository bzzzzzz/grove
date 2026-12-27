//! `grove classify status`: where the captures go and how many wait.

mod common;

use common::{Output, Setup, answer, with};
use googletest::prelude::*;
use serde_json::{Value, json};

fn status(setup: &Setup) -> Value {
    let output = setup.classify(&["status"]);
    assert_eq!((output.code, output.err.as_str()), (Some(0), ""), "{}", output.out);
    serde_json::from_str(&output.out).expect("JSON")
}

#[gtest]
fn an_unsure_capture_is_counted_with_the_agent_by_its_name() {
    let setup = Setup::answering(&with(&[("sure", json!(false))]));
    setup.turn_on();
    setup.classify(&["run"]);

    expect_eq!(
        status(&setup),
        json!({"attention": 1, "line": "1 to go over", "on": true, "agent": {"command": "agent.sh"},
               "destination": {"kind": "goes", "to": "agent.sh"}, "waiting": 0, "asked": 0, "suggested": 0,
               "unsure": 1, "failed": 0, "last_run": null})
    );
}

#[gtest]
fn a_capture_is_waiting_before_a_run_and_suggested_after_one() {
    let setup = Setup::answering(&answer());
    let before = status(&setup);
    setup.turn_on();
    setup.classify(&["run"]);
    let after = status(&setup);

    expect_eq!(
        (&before["on"], &before["waiting"], &before["suggested"]),
        (&json!(false), &json!(2), &json!(0))
    );
    expect_eq!(
        (&after["on"], &after["waiting"], &after["suggested"]),
        (&json!(true), &json!(0), &json!(1))
    );
}

#[gtest]
fn a_model_of_ollama_is_named_and_not_asked() {
    let setup = Setup::new("exit 1");
    setup.configure("[classify]\nollama = \"m\"\n");

    let status = status(&setup);

    expect_eq!(status["agent"], json!({"ollama": "m"}));
    // The classifier is off, so the model gets nothing.
    expect_eq!(status["destination"], json!({"kind": "nothing"}));
}

#[gtest]
fn files_stay_on_this_computer_with_a_model_here_once_it_is_on() {
    let setup = Setup::new("exit 1");
    setup.turn_on();
    setup.configure("[classify]\nollama = \"m\"\n");
    let this = if cfg!(target_os = "macos") {
        "this Mac"
    } else {
        "this computer"
    };

    expect_eq!(status(&setup)["destination"], json!({"kind": "stays", "on": this}));
}

#[gtest]
fn no_agent_is_null_and_nothing_is_sent() {
    let setup = Setup::new("exit 1");
    setup.configure("");

    let status = status(&setup);

    expect_eq!(status["agent"], Value::Null);
    expect_eq!(status["destination"], json!({"kind": "nothing"}));
}

#[gtest]
fn a_run_that_failed_says_why() {
    let setup = Setup::new("exit 1");
    setup.turn_on();
    setup.classify(&["changed"]);

    let said: Output = setup.classify(&["status"]);
    let said: Value = serde_json::from_str(&said.out).expect("JSON");

    expect_that!(
        said["last_run"].as_str().unwrap_or_default(),
        contains_substring("the agent")
    );
    expect_eq!(said["waiting"], json!(1));
}

#[gtest]
fn a_configuration_with_the_tables_of_others_still_loads() {
    let setup = Setup::new("exit 1");
    setup.configure(
        "[classify]\nollama = \"m\"\n[telegram]\nowner = 5\ngraphs = [\"~/Life\"]\n[browse]\n[notices]\nmuted = []\n\
         [[graphs]]\nroot = \"/no/Papers\"\nallow = [\"classify\"]\n",
    );

    let status = status(&setup);

    expect_eq!(status["agent"], json!({"ollama": "m"}));
}
