//! The graphs `grove serve` keeps: a command asked of it says what one that reads the folder itself says.

use googletest::prelude::*;
use grove_testing::Running;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::ops::Deref;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::process::{Output, Stdio};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};

struct Home(grove_testing::Home);

impl Deref for Home {
    type Target = grove_testing::Home;

    fn deref(&self) -> &grove_testing::Home {
        &self.0
    }
}

impl Home {
    /// With a graph `notes` that the configuration names and lets only the extension `reader` use.
    fn new() -> Home {
        let home = Home(grove_testing::Home::default());
        home.graph("notes");
        home.write("notes/Plan.md", "The plan, with [a scan](scan.pdf).\n");
        home.write("notes/scan.pdf", "%PDF");
        home.write("notes/Old/Plan.md", "The old plan.\n");
        home.configure("[[graphs]]\nroot = \"~/notes\"\nallow = [\"reader\"]\nextensions = [\"probe\"]\n");
        home.extension("bin/grove-probe", r#""scope": "graph""#, "");
        home
    }

    fn run(&self, args: &[&str]) -> Output {
        let args = [&["--graph", "notes"], args].concat();
        self.grove(&args).output().expect("grove runs")
    }

    fn socket(&self) -> PathBuf {
        self.path(".local/state/typed-graph/ask.sock")
    }

    fn serve(&self) -> Running {
        let running = Running(
            self.grove(&["serve"])
                .stdout(Stdio::null())
                .spawn()
                .expect("grove runs"),
        );
        let start = Instant::now();
        while !self.socket().exists() {
            assert!(start.elapsed() < Duration::from_secs(20), "the service keeps no graphs");
            sleep(Duration::from_millis(20));
        }
        running
    }

    /// Answers every question at the socket with this line, in place of a service.
    fn answer_with(&self, line: &'static str) {
        fs::create_dir_all(self.path(".local/state/typed-graph")).expect("a folder");
        let listener = UnixListener::bind(self.socket()).expect("a socket");
        spawn(move || {
            for stream in listener.incoming().map_while(std::result::Result::ok) {
                let mut question = String::new();
                let _ = BufReader::new(&stream).read_line(&mut question);
                let _ = (&stream).write_all(line.as_bytes());
            }
        });
    }
}

const READS: &[&[&str]] = &[
    &["get", "Plan"],
    &["get", ""],
    &["get", "Nothing"],
    &["get", "scan", "--service"],
    &["tree"],
    &["tree", "Old", "--depth", "1"],
    &["describe", "Old"],
    &["check"],
    &["query", "where name = \"Plan\" limit 5"],
    &["query", "where where"],
    &["search", "plan", "--scope", "Old"],
];

#[gtest]
fn the_service_says_what_the_folder_says() {
    let home = Home::new();
    let own: Vec<Output> = READS.iter().map(|args| home.run(args)).collect();

    let _service = home.serve();

    for (args, own) in READS.iter().zip(own) {
        expect_eq!(home.run(args), own, "{args:?}");
    }
}

#[gtest]
fn a_command_asks_the_service() {
    let home = Home::new();
    home.answer_with("{\"Printed\":{\"code\":3,\"out\":\"\",\"err\":\"from the service\\n\"}}\n");

    let asked = home.run(&["get", "Plan"]);

    expect_eq!(asked.status.code(), Some(3));
    expect_eq!(String::from_utf8_lossy(&asked.stderr), "from the service\n");
}

#[gtest]
fn without_an_answer_a_command_reads_the_folder() {
    for line in ["", "nonsense\n", "\"Unable\"\n"] {
        let home = Home::new();
        let own = home.run(&["get", "Plan"]);
        home.answer_with(line);

        expect_eq!(home.run(&["get", "Plan"]), own, "{line:?}");
    }
}

#[gtest]
fn what_was_written_just_before_is_read() {
    let home = Home::new();
    let _service = home.serve();
    for n in 0..10 {
        home.write("notes/Plan.md", &format!("+++\ntitle = \"Plan {n}\"\n+++\n"));
        let got = home.run(&["get", "Plan"]);
        expect_that!(
            String::from_utf8_lossy(&got.stdout),
            contains_substring(format!("Plan {n}"))
        );

        let mut apply = home.grove(&["--graph", "notes", "apply"]);
        let mut apply = apply
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .expect("grove runs");
        let edits = format!("[{{\"set\": {{\"path\": \"scan\"}}, \"field\": \"title\", \"value\": \"Scan {n}\"}}]");
        apply
            .stdin
            .take()
            .expect("its input")
            .write_all(edits.as_bytes())
            .expect("written");
        expect_true!(apply.wait().expect("it ends").success());
        let got = home.run(&["get", "scan"]);
        expect_that!(
            String::from_utf8_lossy(&got.stdout),
            contains_substring(format!("Scan {n}"))
        );
    }
}

#[gtest]
fn an_extension_that_isnt_allowed_gets_nothing_from_the_service() {
    let home = Home::new();
    let _service = home.serve();
    let as_extension = |name: &str| {
        let mut command = home.grove(&["--graph", "notes", "get", "Plan"]);
        command.env("GROVE_EXTENSION", name).output().expect("grove runs")
    };

    expect_true!(as_extension("reader").status.success());
    let refused = as_extension("other");
    expect_eq!(refused.status.code(), Some(3));
    expect_that!(
        String::from_utf8_lossy(&refused.stderr),
        contains_substring("not_allowed")
    );
}

#[gtest]
fn only_the_person_can_ask_and_nothing_is_left_when_the_service_ends() {
    let home = Home::new();
    let mut service = home.serve();
    // It is made, and then closed to others.
    sleep(Duration::from_millis(200));
    let mode = fs::metadata(home.socket()).expect("the socket").permissions().mode();
    expect_eq!(mode & 0o777, 0o600);

    service.stop();

    expect_false!(home.socket().exists());
    expect_true!(home.run(&["get", "Plan"]).status.success());
}

#[gtest]
fn watch_says_that_the_graph_changed_and_no_more() {
    let home = Home::new();
    let mut watching = Running(
        home.grove(&["--graph", "notes", "watch"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("grove runs"),
    );
    let mut lines = BufReader::new(watching.0.stdout.take().expect("its output")).lines();
    let mut next = || lines.next().and_then(std::result::Result::ok);
    expect_that!(next(), some(eq("{\"watching\":true}")));

    home.write("notes/Plan.md", "Another plan.\n");

    expect_that!(next(), some(eq("{\"changed\":true}")));
}
