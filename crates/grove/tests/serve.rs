//! `grove serve`: which extensions run, and when.

mod common;

use common::make_executable;
use googletest::prelude::*;
use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};
use tempfile::TempDir;

/// Longer than a change waits for others.
const LONG_ENOUGH: Duration = Duration::from_secs(3);

/// A home folder with a configuration, a folder of programs and some graphs.
struct Setup {
    dir: TempDir,
}

/// Stopped when dropped, so a failing test leaves nothing running.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        // Asked, so that it ends what it runs.
        if self.0.try_wait().is_ok_and(|status| status.is_none()) {
            let _ = Command::new("kill").arg(self.0.id().to_string()).status();
        }
        let _ = self.0.wait();
    }
}

impl Setup {
    /// `probe` is the body of the extension `grove-probe` for a graph, run by `sh`. `$HOME/runs` is there for it to write to.
    fn new(graphs: &[&str], probe: &str) -> Setup {
        let setup = Setup {
            dir: TempDir::new().expect("a temp dir"),
        };
        let mut config = "[classify]\nagent = [\"true\"]\n".to_owned();
        for graph in graphs {
            setup.write(&format!("{graph}/graph.toml"), "format = \"0.1\"\n");
            config += &format!("[[graphs]]\nroot = \"~/{graph}\"\nextensions = [\"probe\"]\n");
        }
        setup.write(".config/typed-graph/config.toml", &config);
        setup.extension("probe", r#""scope": "graph""#, probe);
        // For the table above, as the service names an extension that isn't there.
        setup.extension("classify", r#""scope": "graph""#, "");
        setup
    }

    /// An extension that says this of itself, and else does what `body` says.
    fn extension(&self, name: &str, says: &str, body: &str) {
        let about = format!(r#"{{"api": 1, "title": "The {name}", "about": "x", {says}}}"#);
        self.program(
            &format!("grove-{name}"),
            &format!("if [ \"$1\" = --describe ]; then echo '{about}'; exit; fi\n{body}"),
        );
    }

    /// One that is kept running outside graphs: it writes `start` and `end` to `$HOME/<name>`, and runs until stopped.
    fn server(&self, name: &str) {
        self.extension(
            name,
            r#""scope": "person", "serves": true"#,
            &format!(
                "echo start >> \"$HOME/{name}\"\ntrap 'echo end >> \"$HOME/{name}\"; exit 0' TERM\n\
                 while :; do sleep 0.1; done"
            ),
        );
    }

    fn configure(&self, config: &str) {
        self.write(".config/typed-graph/config.toml", config);
    }

    /// Waits until the service said this, or for long enough.
    fn wait_said(&self, line: &str) {
        let start = Instant::now();
        while !self.said().iter().any(|said| said.contains(line)) && start.elapsed() < Duration::from_secs(20) {
            sleep(Duration::from_millis(50));
        }
    }

    fn path(&self, path: &str) -> PathBuf {
        self.dir.path().join(path)
    }

    fn write(&self, path: &str, content: &str) {
        let path = self.path(path);
        fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
        fs::write(path, content).expect("a file");
    }

    fn program(&self, name: &str, body: &str) {
        let path = format!("bin/{name}");
        self.write(&path, &format!("#!/bin/sh\n{body}\n"));
        make_executable(&self.path(&path));
    }

    fn grove(&self, args: &[&str]) -> Command {
        let mut command = Command::new(grove_testing::program("grove"));
        let path = std::env::var("PATH").unwrap_or_default();
        command
            .args(args)
            .env("HOME", self.dir.path())
            .env("PATH", format!("{}:{path}", self.path("bin").display()));
        command
    }

    fn serve(&self) -> Running {
        let out = fs::File::create(self.path("out")).expect("a file");
        Running(self.grove(&["serve"]).stdout(out).spawn().expect("grove runs"))
    }

    fn lines(&self, path: &str) -> Vec<String> {
        let text = fs::read_to_string(self.path(path)).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    /// What the service said, without the time in front.
    fn said(&self) -> Vec<String> {
        let without_time = |line: &String| line.splitn(3, "  ").skip(1).collect::<Vec<_>>().join("  ");
        self.lines("out").iter().map(without_time).collect()
    }

    /// Waits until a file has this many lines, or for long enough.
    fn wait_for(&self, path: &str, count: usize) {
        let start = Instant::now();
        while self.lines(path).len() < count && start.elapsed() < Duration::from_secs(20) {
            sleep(Duration::from_millis(50));
        }
    }
}

#[gtest]
fn an_extension_runs_at_the_start_and_after_a_change_to_the_graph() {
    let setup = Setup::new(
        &["crafts"],
        "echo \"$@\" >> \"$HOME/runs\"; echo work > \"$GROVE_ROOT/.typed-graph/state\"; echo one; echo two >&2",
    );
    setup.write("crafts/.typed-graph/lock", "");

    let running = setup.serve();
    setup.wait_for("runs", 1);
    // Neither what the run wrote in `grove`'s own folder nor what git writes is a change to the graph.
    setup.write("crafts/.git/index", "x");
    sleep(LONG_ENOUGH);
    let at_start = setup.lines("runs");
    setup.write("crafts/Inbox/Deep/scan.txt", "x");
    setup.wait_for("runs", 2);
    sleep(LONG_ENOUGH);
    drop(running);

    expect_that!(at_start, elements_are![eq("changed")]);
    expect_that!(setup.lines("runs"), elements_are![eq("changed"), eq("changed")]);
    let serving = format!("crafts  serving {}: probe", setup.path("crafts").display());
    let (one, two) = ("crafts  one", "crafts  two");
    expect_eq!(setup.said(), vec![serving.as_str(), one, two, one, two]);
}

#[gtest]
fn changes_during_a_run_lead_to_one_more_after_it() {
    let setup = Setup::new(
        &["crafts"],
        "echo start >> \"$HOME/runs\"; sleep 3; echo end >> \"$HOME/runs\"",
    );

    let _running = setup.serve();
    setup.wait_for("runs", 1);
    for name in ["a", "b", "c"] {
        setup.write(&format!("crafts/{name}.txt"), "x");
        sleep(Duration::from_millis(400));
    }
    setup.wait_for("runs", 4);
    sleep(LONG_ENOUGH);

    expect_eq!(setup.lines("runs"), vec!["start", "end", "start", "end"]);
}

#[gtest]
fn graphs_are_served_apart_and_one_that_cannot_be_stops_no_other() {
    let setup = Setup::new(
        &["gone", "crafts", "documents"],
        "echo \"$GROVE_ROOT\" >> \"$HOME/runs\"; exit 5",
    );
    fs::remove_dir_all(setup.path("gone")).expect("the folder is there");

    let running = setup.serve();
    setup.wait_for("runs", 2);
    setup.write("documents/contract.txt", "x");
    setup.wait_for("runs", 3);
    sleep(LONG_ENOUGH);
    drop(running);

    let runs = setup.lines("runs");
    let count = |graph: &str| {
        runs.iter()
            .filter(|run| **run == setup.path(graph).display().to_string())
            .count()
    };
    expect_eq!((count("crafts"), count("documents"), runs.len()), (1, 2, 3));
    let gone = format!(
        "gone  not served: there is no graph.toml in {}",
        setup.path("gone").display()
    );
    expect_that!(setup.said(), contains(eq(&gone)));
    expect_that!(setup.said(), contains(eq("crafts  probe: ended with exit status: 5")));
}

#[gtest]
fn nothing_to_serve_is_an_error() {
    let setup = Setup::new(&["crafts"], "");
    let run = |config: &str| {
        setup.write(".config/typed-graph/config.toml", config);
        let output = setup
            .grove(&["serve"])
            .stdin(Stdio::null())
            .output()
            .expect("grove runs");
        (
            output.status.code(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    };

    let (none, none_err) = run("[classify]\nagent = [\"true\"]\n");
    let (relative, relative_err) = run("[[graphs]]\nroot = \"crafts\"\nextensions = []\n");
    let (missing, missing_err) = run("[[graphs]]\nroot = \"/no/such/folder\"\nextensions = []\n");

    expect_eq!((none, relative, missing), (Some(6), Some(6), Some(6)));
    expect_that!(none_err, contains_substring("no graphs to serve"));
    expect_that!(relative_err, contains_substring("\"crafts\" is neither a full path"));
    expect_eq!(missing_err, "grove: none of the graphs can be served\n");
}

#[cfg(target_os = "macos")]
#[gtest]
fn status_says_whether_the_service_runs_and_writes_nothing() {
    let setup = Setup::new(&["crafts"], "");
    // As launchd: `print` finds the service only while `$HOME/loaded` is there, and says what that holds.
    setup.program(
        "launchctl",
        "test -e \"$HOME/loaded\" && printf 'grove.serve = {\\n\\tstate = %s\\n}\\n' \"$(cat \"$HOME/loaded\")\"",
    );
    let status = || {
        let output = setup.grove(&["serve", "status"]).output().expect("grove runs");
        expect_eq!(output.status.code(), Some(0));
        serde_json::from_slice::<serde_json::Value>(&output.stdout).expect("JSON")
    };

    let off = status();
    setup.write("loaded", "not running");
    let ended = status();
    setup.write("loaded", "running");
    let on = status();

    expect_eq!(off, serde_json::json!({"running": false}));
    expect_eq!(ended, serde_json::json!({"running": false}));
    expect_eq!(on, serde_json::json!({"running": true}));
    expect_that!(setup.path("Library").exists(), eq(false));
}

#[cfg(target_os = "macos")]
#[gtest]
fn it_is_turned_on_and_off_at_sign_in() {
    let setup = Setup::new(&["crafts"], "");
    // As launchd: `print` finds the service only while it is loaded.
    setup.program(
        "launchctl",
        "echo \"$1\" >> \"$HOME/calls\"\ncase $1 in\nbootstrap) touch \"$HOME/loaded\";;\n\
         bootout) rm \"$HOME/loaded\";;\nprint) test -e \"$HOME/loaded\";;\nesac",
    );
    let run = |args: &[&str]| {
        let output = setup.grove(args).output().expect("grove runs");
        expect_eq!(output.status.code(), Some(0));
        String::from_utf8_lossy(&output.stdout).into_owned()
    };
    let plist = setup.path("Library/LaunchAgents/grove.serve.plist");

    let on = run(&["serve", "on"]);
    run(&["serve", "on"]);
    let is_valid = Command::new("plutil")
        .arg("-lint")
        .arg(&plist)
        .output()
        .expect("plutil runs")
        .status
        .success();
    let written = fs::read_to_string(&plist).unwrap_or_default();
    fs::remove_file(setup.path("crafts/graph.toml")).expect("the file is there");
    let calls = setup.lines("calls");
    let no_graph = setup.grove(&["serve", "on"]).output().expect("grove runs");
    let calls_then = setup.lines("calls");
    let off = run(&["serve", "off"]);
    let again = run(&["serve", "off"]);

    expect_eq!(no_graph.status.code(), Some(6));
    expect_that!(
        String::from_utf8_lossy(&no_graph.stdout),
        contains_substring("there is no graph.toml in")
    );
    expect_eq!(calls_then, calls);
    expect_that!(on, contains_substring("Library/Logs/grove.log"));
    expect_that!(is_valid, eq(true));
    expect_that!(written, contains_substring(grove_testing::program("grove")));
    expect_that!(written, contains_substring(setup.path("bin").display().to_string()));
    expect_eq!(
        (off.as_str(), again.as_str()),
        ("The service is off.\n", "The service wasn't on.\n")
    );
    expect_that!(plist.exists(), eq(false));
    let start = ["bootout", "print", "bootstrap"];
    let stop = ["bootout", "print"];
    expect_eq!(setup.lines("calls"), [&start[..], &start, &stop, &stop].concat());
}

#[gtest]
fn an_extension_with_a_table_is_kept_running_with_no_graph_and_its_end_is_told() {
    let setup = Setup::new(&[], "");
    fs::copy(grove_testing::program("grove"), setup.path("bin/grove")).expect("a copy of grove");
    make_executable(&setup.path("bin/grove"));
    let says = r#""scope": "person", "serves": true"#;
    setup.extension("bot", says, "echo \"$@\" >> \"$HOME/bot\"; echo captured a text");
    // Beside `grove`, and with no table.
    setup.extension("other", says, "echo run >> \"$HOME/other\"");
    setup.configure("[bot]\nowner = 1\nsomething_new = true\n");
    let out = fs::File::create(setup.path("out")).expect("a file");

    let mut running = Running(
        Command::new(setup.path("bin/grove"))
            .arg("serve")
            .env("HOME", setup.dir.path())
            .stdout(out)
            .spawn()
            .expect("grove runs"),
    );
    setup.wait_for("out", 4);
    sleep(Duration::from_millis(500));

    expect_that!(running.0.try_wait().expect("a status"), none());
    expect_eq!(setup.lines("bot"), vec!["serve"]);
    expect_eq!(setup.lines("other"), Vec::<String>::new());
    expect_eq!(
        setup.said(),
        vec![
            "bot  serving The bot",
            "bot  captured a text",
            "bot  ended with exit status: 0",
            "bot  starting again in 1 minute"
        ]
    );
}

#[gtest]
fn a_changed_configuration_starts_restarts_and_stops_only_what_changed() {
    let setup = Setup::new(&[], "");
    setup.server("one");
    setup.server("two");
    setup.configure("[one]\n");

    let _running = setup.serve();
    setup.wait_for("one", 1);
    setup.configure("[one]\n[two]\n");
    setup.wait_for("two", 1);
    let after_adding = setup.lines("one");
    setup.configure("[one]\n[two]\nport = 2\n");
    setup.wait_for("two", 3);
    let restarted = setup.lines("two");
    // Not TOML: what was said before holds.
    setup.configure("[one]\n[two\n");
    setup.wait_said("can't be used");
    let after_a_mistake = (setup.lines("one"), setup.lines("two").len());
    setup.configure("[one]\n[two]\nenabled = false\nport = 2\n");
    setup.wait_for("two", 4);
    sleep(LONG_ENOUGH);

    expect_eq!(after_adding, vec!["start"]);
    expect_eq!(restarted, vec!["start", "end", "start"]);
    expect_eq!(after_a_mistake, (vec!["start".to_owned()], 3));
    expect_eq!(setup.lines("two"), vec!["start", "end", "start", "end"]);
    expect_eq!(setup.lines("one"), vec!["start"]);
    expect_that!(setup.said(), contains(eq("two  turned off")));
}

#[gtest]
fn a_run_on_a_graph_ends_before_its_extension_is_turned_off() {
    let setup = Setup::new(
        &["crafts"],
        "echo start >> \"$HOME/runs\"; sleep 4; echo end >> \"$HOME/runs\"",
    );
    setup.server("one");

    let _running = setup.serve();
    setup.wait_for("runs", 1);
    setup.configure("[one]\n");
    setup.wait_for("one", 1);
    let during = setup.lines("runs");
    setup.wait_for("runs", 2);
    setup.write("crafts/a.txt", "x");
    sleep(LONG_ENOUGH);

    expect_eq!(during, vec!["start"]);
    expect_eq!(setup.lines("runs"), vec!["start", "end"]);
    expect_that!(setup.said(), contains(eq("crafts  not served any more")));
}

#[gtest]
fn a_service_that_is_stopped_leaves_nothing_running() {
    let setup = Setup::new(&["crafts"], "echo $$ >> \"$HOME/pids\"; exec sleep 60");
    let says = r#""scope": "person", "serves": true"#;
    // One that ends when asked, and one that doesn't.
    setup.extension("one", says, "echo $$ >> \"$HOME/pids\"; exec sleep 60");
    setup.extension(
        "two",
        says,
        "trap '' TERM; echo $$ >> \"$HOME/pids\"; while :; do sleep 0.1; done",
    );
    let config = fs::read_to_string(setup.path(".config/typed-graph/config.toml")).expect("a configuration");
    setup.configure(&format!("{config}[one]\n[two]\n"));

    let mut running = setup.serve();
    setup.wait_for("pids", 3);
    let start = Instant::now();
    Command::new("kill")
        .args(["-TERM", &running.0.id().to_string()])
        .status()
        .expect("kill runs");
    running.0.wait().expect("it ends");
    let took = start.elapsed();

    let is_there = |pid: &String| {
        let found = Command::new("kill").args(["-0", pid]).stderr(Stdio::null()).status();
        found.expect("kill runs").success()
    };
    let pids = setup.lines("pids");
    expect_eq!(pids.len(), 3);
    expect_that!(setup.said(), not(contains(contains_substring("ended with"))));
    expect_that!(pids.iter().filter(|pid| is_there(pid)).count(), eq(0));
    // `grove serve off` waits for ten.
    expect_that!(took, lt(Duration::from_secs(6)));
}

#[gtest]
fn what_cannot_be_run_is_said_and_stops_nothing_else() {
    let setup = Setup::new(&["crafts", "papers"], "echo \"$GROVE_ROOT\" >> \"$HOME/runs\"");
    setup.program("grove-new", "echo '{\"api\": 2}'");
    setup.extension(
        "bot",
        r#""scope": "person", "serves": true, "needs": [{"config": "owner", "title": "an owner"}], "setup": ["setup"]"#,
        "echo run >> \"$HOME/bot\"",
    );
    setup.configure(
        "[bot]\n[brwose]\n[ask]\n[notices]\nmuted = []\n\
         [[graphs]]\nroot = \"~/crafts\"\nextensions = [\"new\", \"gone\", \"bot\", \"probe\"]\n\
         [[graphs]]\nroot = \"~/papers\"\nextensions = [\"probe\"]\nallow = [\"other\"]\n",
    );

    let _running = setup.serve();
    setup.wait_for("runs", 1);
    sleep(Duration::from_millis(500));

    expect_eq!(setup.lines("runs"), vec![setup.path("crafts").display().to_string()]);
    expect_eq!(setup.lines("bot"), Vec::<String>::new());
    let said = setup.said();
    for line in [
        "crafts  new: not run: it needs a newer grove: its description is of version 2, and this grove knows version 1",
        "crafts  gone: not run: there is no grove-gone beside grove or on the PATH",
        "crafts  bot: not run: it runs outside graphs; it is turned on by a table of its own",
        "papers  probe: not run: the graph's allow doesn't have it",
        "bot  not served: it needs an owner. Run grove bot setup",
        "brwose  not served: there is no grove-brwose beside grove or on the PATH",
    ] {
        expect_that!(said, contains(eq(line)));
    }
    expect_that!(said, not(contains(contains_substring("notices"))));
    expect_that!(said, not(contains(contains_substring("grove-ask"))));
}

#[gtest]
fn what_runs_goes_on_when_it_cannot_say_what_it_is_or_the_configuration_is_gone() {
    let setup = Setup::new(&["crafts"], "echo run >> \"$HOME/runs\"");
    setup.server("one");
    let graph = fs::read_to_string(setup.path(".config/typed-graph/config.toml")).expect("a configuration");
    let config = format!("{graph}[one]\n");
    setup.configure(&config);
    let _running = setup.serve();
    setup.wait_for("one", 1);
    setup.wait_for("runs", 1);

    for name in ["one", "probe"] {
        let program = fs::read_to_string(setup.path(&format!("bin/grove-{name}"))).expect("a program");
        setup.write(
            &format!("bin/grove-{name}"),
            &program.replace(
                "if [ \"$1\" = --describe ]; then echo",
                "if [ \"$1\" = --describe ]; then exit 1; echo",
            ),
        );
    }
    setup.configure(&format!("{config}[ask]\n"));
    setup.wait_said("one  it goes on as it was, though it doesn't describe itself");
    setup.wait_said("probe  it goes on as it was");
    fs::remove_file(setup.path(".config/typed-graph/config.toml")).expect("a file");
    setup.wait_said("config.toml is gone");
    setup.write("crafts/a.txt", "x");
    setup.wait_for("runs", 2);
    let while_it_failed = (setup.lines("one"), setup.lines("runs").len());
    // It is stopped when it is turned off, and when it needs a newer `grove`.
    setup.configure(&format!("{config}enabled = false\n"));
    setup.wait_for("one", 2);

    expect_eq!(while_it_failed, (vec!["start".to_owned()], 2));
    expect_eq!(setup.lines("one"), vec!["start", "end"]);
    setup.program("grove-probe", "echo '{\"api\": 2}'");
    setup.configure(&config);
    setup.wait_said("crafts  probe: not run: it needs a newer grove");
    setup.wait_said("crafts  not served any more");
    expect_that!(setup.said(), contains(eq("crafts  not served any more")));
}

#[gtest]
fn a_second_service_waits_for_the_first_to_end() {
    let setup = Setup::new(&[], "");
    setup.server("one");
    setup.configure("[one]\n");

    let first = setup.serve();
    setup.wait_for("one", 1);
    let out = fs::File::create(setup.path("second")).expect("a file");
    let _second = Running(setup.grove(&["serve"]).stdout(out).spawn().expect("grove runs"));
    setup.wait_for("second", 1);
    let while_waiting = setup.lines("one");
    Command::new("kill")
        .args(["-TERM", &first.0.id().to_string()])
        .status()
        .expect("kill runs");
    setup.wait_for("one", 3);

    expect_that!(setup.lines("second")[0], contains_substring("another grove serve runs"));
    expect_eq!(while_waiting, vec!["start"]);
    expect_eq!(setup.lines("one"), vec!["start", "end", "start"]);
}

#[cfg(target_os = "macos")]
#[gtest]
fn stop_keeps_the_service_set_to_start_and_start_needs_it_to_be() {
    let setup = Setup::new(&["crafts"], "");
    // As launchd: `print` finds the service only while it is loaded.
    setup.program(
        "launchctl",
        "echo \"$1\" >> \"$HOME/calls\"\ncase $1 in\nbootstrap) touch \"$HOME/loaded\";;\n\
         bootout) rm -f \"$HOME/loaded\";;\nprint) test -e \"$HOME/loaded\";;\nesac",
    );
    let plist = setup.path("Library/LaunchAgents/grove.serve.plist");

    let without = setup.grove(&["serve", "start"]).output().expect("grove runs");
    let on = setup.grove(&["serve", "on"]).output().expect("grove runs");
    let stop = setup.grove(&["serve", "stop"]).output().expect("grove runs");
    let stopped = (plist.exists(), setup.path("loaded").exists());
    let start = setup.grove(&["serve", "start"]).output().expect("grove runs");

    expect_eq!(without.status.code(), Some(1));
    expect_eq!(
        String::from_utf8_lossy(&without.stderr),
        "grove: The service isn't on. Turn it on with grove serve on.\n"
    );
    expect_eq!(
        (on.status.code(), stop.status.code(), start.status.code()),
        (Some(0), Some(0), Some(0))
    );
    expect_eq!(stopped, (true, false));
    expect_that!(setup.path("loaded").exists(), eq(true));
}

#[gtest]
fn nothing_runs_for_what_is_not_in_the_graph() {
    let setup = Setup::new(&["crafts"], "echo run >> \"$HOME/runs\"");
    setup.write("crafts/Code/README.md", "x");

    let _running = setup.serve();
    setup.wait_for("runs", 1);
    setup.write("crafts/Code/.workspaces/a/main.rs", "x");
    sleep(LONG_ENOUGH);
    let after_dot_name = setup.lines("runs").len();
    // A changed setting holds at once, and is a change itself.
    setup.write(
        "crafts/.service/settings/.node.toml",
        "ignore = [\"Code/builds\", \"**/*.toml\"]\n",
    );
    setup.wait_for("runs", 2);
    sleep(LONG_ENOUGH);
    let after_settings = setup.lines("runs").len();
    setup.write("crafts/Code/builds/a/main.rs", "x");
    sleep(LONG_ENOUGH);
    let after_ignored = setup.lines("runs").len();
    // Metadata isn't ignored, whatever the patterns say.
    setup.write("crafts/Code/README.md.toml", "title = \"Code\"\n");
    setup.wait_for("runs", 3);

    expect_eq!((after_dot_name, after_settings, after_ignored), (1, 2, 2));
    expect_eq!(setup.lines("runs").len(), 3);
}
