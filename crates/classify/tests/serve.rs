//! The classifier run by `grove serve`.

mod common;

use common::{Setup, grove};
use googletest::prelude::*;
use grove_testing::{free_port, keep_secrets_in};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

#[gtest]
fn an_agent_that_is_down_is_asked_once_for_a_drop() {
    let setup = Setup::new("echo asked >> \"$SEEN/asked\"; echo 'Not logged in'; exit 1");
    setup.turn_on();
    fs::remove_file(setup.path("graph/Inbox/scan0042.txt")).expect("the file is there");
    let config = fs::read_to_string(setup.path("home/.config/typed-graph/config.toml")).expect("a configuration");
    let root = setup.path("graph");
    setup.configure(&format!(
        "{config}port = {}\n[[graphs]]\nroot = {root:?}\nextensions = [\"classify\"]\n",
        free_port()
    ));
    let program = grove_testing::program("grove-classify");
    let programs = Path::new(&program).parent().expect("a folder");
    let path = std::env::var("PATH").unwrap_or_default();
    let out = fs::File::create(setup.path("out")).expect("a file");
    let failures = || {
        let said = fs::read_to_string(setup.path("out")).unwrap_or_default();
        said.matches("ended with").count()
    };

    let mut command = Command::new(grove());
    command.env("PATH", format!("{}:{path}", programs.display()));
    let mut service = keep_secrets_in(&setup.path("home"), &mut command)
        .arg("serve")
        .env("SEEN", setup.dir.path())
        .stdout(out)
        .spawn()
        .expect("grove runs");
    // The first run finds nothing.
    sleep(Duration::from_secs(2));
    setup.write("graph/Inbox/dropped.txt", "x");
    let start = Instant::now();
    while failures() == 0 && start.elapsed() < Duration::from_secs(20) {
        sleep(Duration::from_millis(50));
    }
    // Long enough for a run that this one led to: a second of gathering, three of settling.
    sleep(Duration::from_secs(8));
    let said = fs::read_to_string(setup.path("out")).unwrap_or_default();
    // Asked, so that it ends the page's server too.
    let _ = Command::new("kill").arg(service.id().to_string()).status();
    service.wait().expect("it ends");

    expect_eq!(failures(), 1);
    // The page is kept beside the runs on the graph.
    expect_that!(said, contains_substring("serving the review on http://127.0.0.1:"));
}
