//! `grove extensions`, `grove secret`, and which extensions may use a graph.

mod common;

use common::make_executable;
use googletest::prelude::*;
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};
use tempfile::TempDir;

const SAYS: &str = r#""api": 1, "title": "T", "about": "A""#;

/// A home with the graphs Life and Papers, a copy of `grove` in `bin`, and a folder `path` that is on the PATH.
struct Home(TempDir);

struct Answer {
    code: Option<i32>,
    out: String,
    err: String,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_str(&self.out).unwrap_or_else(|e| panic!("{e}: {}{}", self.out, self.err))
    }

    /// The exit code and the code of the refusal.
    fn refusal(&self) -> (Option<i32>, String) {
        let refusal: Value = serde_json::from_str(&self.err).unwrap_or_default();
        (self.code, refusal["code"].as_str().unwrap_or_default().to_owned())
    }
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

impl Home {
    fn new(config: &str) -> Home {
        let home = Home(TempDir::new().expect("a temp dir"));
        for graph in ["Life", "Papers"] {
            home.write(&format!("{graph}/graph.toml"), "format = \"0.1\"\n");
        }
        home.write("bin/x", "");
        home.write("path/x", "");
        fs::copy(grove_testing::program("grove"), home.path("bin/grove")).expect("a copy of grove");
        make_executable(&home.path("bin/grove"));
        home.configure(config);
        // As `security`, with an item in a file: its name is `<service>.<account>`.
        home.program(
            "security",
            r#"if [ "$1" = -i ]; then read -r command; set -- $command
  [ "$1 $2 $3 $5 $7" = "add-generic-password -U -s -a -X" ] || exit 2
  printf %s "$8" | perl -ne 'print pack(q(H*), $_)' > "$HOME/$4.$6"; exit; fi
echo "$@" >> "$HOME/security-calls"
[ -e "$HOME/$3.$5" ] || exit 44
[ "$6" = -w ] && cat "$HOME/$3.$5" && echo; exit 0"#,
        );
        home
    }

    fn path(&self, path: &str) -> PathBuf {
        self.0.path().join(path)
    }

    fn write(&self, path: &str, content: &str) {
        let path = self.path(path);
        fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
        fs::write(path, content).expect("a file");
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.path(path)).unwrap_or_default()
    }

    fn configure(&self, config: &str) {
        self.write(".config/typed-graph/config.toml", config);
    }

    fn config(&self) -> String {
        self.read(".config/typed-graph/config.toml")
    }

    fn program(&self, path: &str, body: &str) {
        self.write(path, &format!("#!/bin/sh\n{body}\n"));
        make_executable(&self.path(path));
    }

    /// An extension at `path`, which says this of itself and else does what `body` says.
    fn extension(&self, path: &str, says: &str, body: &str) {
        self.program(
            path,
            &format!("if [ \"$1\" = --describe ]; then echo '{{{SAYS}, {says}}}'; exit; fi\n{body}"),
        );
    }

    fn command(&self, args: &[&str], chain: Option<&str>) -> Command {
        let mut command = Command::new(self.path("bin/grove"));
        command
            .args(args)
            .current_dir(self.0.path())
            .env("HOME", self.0.path())
            .env("PATH", format!("{}:/usr/bin:/bin", self.path("path").display()))
            .env("GROVE_SECURITY", self.path("security"))
            .env_remove("GROVE_EXTENSION")
            .stdin(Stdio::null());
        if let Some(chain) = chain {
            command.env("GROVE_EXTENSION", chain);
        }
        command
    }

    fn run(&self, args: &[&str]) -> Answer {
        self.run_as(args, None, "")
    }

    fn run_as(&self, args: &[&str], chain: Option<&str>, input: &str) -> Answer {
        let mut child = self
            .command(args, chain)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("grove runs");
        // It may refuse without reading it.
        let _ = child.stdin.take().expect("piped").write_all(input.as_bytes());
        let output = child.wait_with_output().expect("grove ends");
        Answer {
            code: output.status.code(),
            out: String::from_utf8_lossy(&output.stdout).into_owned(),
            err: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }

    /// What `grove extensions` says of this one.
    fn listed(&self, name: &str) -> Value {
        let all = self.run(&["extensions"]).json();
        let found = all.as_array().into_iter().flatten().find(|one| one["name"] == name);
        found.cloned().unwrap_or_default()
    }

    fn wait_for_state(&self, name: &str, state: &str) -> Value {
        let start = Instant::now();
        loop {
            let listed = self.listed(name);
            if listed["state"] == state || start.elapsed() > Duration::from_secs(20) {
                return listed;
            }
            sleep(Duration::from_millis(100));
        }
    }

    fn serve(&self) -> Running {
        let log = fs::File::create(self.path("log")).expect("a file");
        Running(self.command(&["serve"], None).stdout(log).spawn().expect("grove runs"))
    }
}

const ALLOWING: &str = "[[graphs]]\nroot = \"~/Life\"\n[[graphs]]\nroot = \"~/Papers\"\nallow = [\"classify\"]\n";

#[gtest]
fn every_command_on_a_graph_is_refused_to_a_chain_it_does_not_allow() {
    let home = Home::new(ALLOWING);
    home.extension("bin/grove-classify", r#""scope": "graph""#, "echo ran");
    let commands: &[&[&str]] = &[
        &["get", ""],
        &["tree"],
        &["describe"],
        &["check"],
        &["query", "where name = a"],
        &["search", "a"],
        &["apply"],
        &["capture", "--text", "a thought"],
        &["classify", "changed"],
        &["init"],
    ];
    let run = |graph: &str, command: &[&str], chain| home.run_as(&[&["--graph", graph], command].concat(), chain, "[]");

    for command in commands {
        let refused = run("Papers", command, Some("telegram,classify"));
        expect_eq!(refused.refusal(), (Some(3), "not_allowed".to_owned()), "{command:?}");
        expect_eq!(refused.out, "", "{command:?}");
    }
    for command in commands.iter().filter(|command| **command != ["init"]) {
        for (graph, chain) in [
            ("Papers", None),
            ("Papers", Some("classify")),
            ("Life", Some("telegram,classify")),
        ] {
            let done = run(graph, command, chain);
            expect_eq!(done.code, Some(0), "{graph} {chain:?} {command:?}: {}", done.err);
        }
    }
    expect_that!(
        home.read("Papers/Inbox/a thought.md"),
        eq("a thought\n").or(eq("a thought"))
    );
}

#[gtest]
fn another_way_to_write_the_graphs_folder_is_no_way_past_its_rule() {
    let home = Home::new(ALLOWING);
    std::os::unix::fs::symlink(home.path("Papers"), home.path("link")).expect("a link");
    home.write("Papers/Sub/graph.toml", "format = \"0.1\"\n");
    let get = |graph: &str| home.run_as(&["--graph", graph, "get", ""], Some("telegram"), "");

    let real = home.path("Papers").canonicalize().expect("a graph");
    let by_volume = format!("/System/Volumes/Data{}", real.display());
    let mut ways = vec!["./link", "./Life/../Papers", "./Papers/Sub", "papers"];
    if cfg!(target_os = "macos") {
        ways.push("./PAPERS");
        // The same folder, by the volume it is on.
        ways.push(&by_volume);
    }
    for way in ways {
        expect_eq!(get(way).refusal(), (Some(3), "not_allowed".to_owned()), "{way}");
    }
    fs::create_dir(home.path("New")).expect("a folder");
    let new = home.run_as(&["init", "New"], Some("telegram"), "");
    expect_eq!(new.code, Some(0), "{}", new.err);
    expect_eq!(get("./New").code, Some(0));
}

#[gtest]
fn a_configuration_that_cannot_be_read_allows_an_extension_nothing_and_a_person_all() {
    let home = Home::new("[[graphs]]\nroot = \"~/Papers\"\nallow = \"classify\"\n");
    let get = |chain| home.run_as(&["--graph", "./Life", "get", ""], chain, "");

    expect_eq!(get(Some("classify")).code, Some(6));
    expect_eq!(get(None).code, Some(0));
    home.configure("[[graphs]]\nroot = \"~/Papers\"\nallows = [\"classify\"]\n");
    expect_eq!(get(Some("telegram")).code, Some(6));
    let config = home.path(".config/typed-graph/config.toml");
    fs::remove_file(&config).expect("a file");
    expect_eq!(get(Some("telegram")).code, Some(0));
    std::os::unix::fs::symlink(home.path("nowhere"), &config).expect("a link");
    expect_eq!(get(Some("telegram")).code, Some(6));
}

#[gtest]
fn the_graphs_are_told_only_as_far_as_the_chain_may_use_them() {
    let home = Home::new(ALLOWING);
    let names = |chain| -> Vec<Value> {
        let graphs = home.run_as(&["graphs"], chain, "").json();
        graphs
            .as_array()
            .into_iter()
            .flatten()
            .map(|graph| graph["name"].clone())
            .collect()
    };

    expect_eq!(names(None), vec!["Life", "Papers"]);
    expect_eq!(names(Some("classify")), vec!["Life", "Papers"]);
    expect_eq!(names(Some("telegram,classify")), vec!["Life"]);
}

#[gtest]
fn an_extension_run_by_another_gets_the_chain_of_both() {
    let home = Home::new("[outer]\n");
    let tell = "echo \"$GROVE_EXTENSION [${GROVE_ROOT-unset}]\"";
    home.extension(
        "path/grove-outer",
        r#""scope": "person""#,
        &format!("{tell}\n\"$GROVE_BIN\" --graph Life inner x"),
    );
    home.extension("bin/grove-inner", r#""scope": "graph""#, tell);

    let ran = home.run(&["outer", "x"]);

    expect_that!(ran.out, starts_with("outer [unset]\nouter,inner ["), "{}", ran.err);
    expect_that!(ran.out, ends_with("Life]\n"));
}

#[gtest]
fn where_an_extension_runs_is_as_it_says_and_a_stranger_on_the_path_is_not_asked() {
    let home = Home::new("");
    let tell = "echo \"[${GROVE_ROOT:+graph}] $1\"";
    home.extension("bin/grove-person", r#""scope": "person""#, tell);
    home.extension("bin/grove-graph", r#""scope": "graph""#, tell);
    home.program(
        "path/grove-stranger",
        &format!("echo \"$1\" >> \"$HOME/asked\"; {tell}"),
    );
    home.extension("bin/grove-paged", r#""scope": "graph", "page": true"#, tell);
    home.program("bin/grove-newer", "echo '{\"api\": 2}'");
    // From a folder that is no graph.
    let outside = |args: &[&str]| {
        let answer = home.run(args);
        (answer.code, answer.out)
    };

    expect_eq!(outside(&["person", "x"]), (Some(0), "[] x\n".to_owned()));
    expect_eq!(outside(&["graph", "x"]).0, Some(6));
    expect_eq!(outside(&["graph", "serve"]), (Some(0), "[] serve\n".to_owned()));
    // What opens a page is about no graph; without a page it is a command like any other.
    expect_eq!(outside(&["paged", "open"]), (Some(0), "[] open\n".to_owned()));
    expect_eq!(outside(&["paged", "x"]).0, Some(6));
    expect_eq!(outside(&["graph", "open"]).0, Some(6));
    expect_eq!(outside(&["stranger", "serve"]).0, Some(6));
    expect_eq!(
        outside(&["--graph", "./Life", "stranger", "x"]),
        (Some(0), "[graph] x\n".to_owned())
    );
    expect_eq!(home.run(&["newer", "x"]).refusal(), (Some(3), "unsupported".to_owned()));
    home.run(&["extensions"]);
    expect_eq!(home.read("asked"), "x\n");
    expect_eq!(home.listed("stranger"), Value::Null);
}

#[gtest]
fn the_list_says_what_each_is_and_how_it_stands() {
    let home = Home::new(
        "[bot]\nowner = \"\"\n[newer]\n[other]\n[notices]\nmuted = [\"files\"]\n\
         [[graphs]]\nroot = \"~/Life\"\nextensions = [\"files\", \"gone\"]\n\
         [[graphs]]\nroot = \"~/Papers\"\nextensions = [\"files\"]\nallow = []\n",
    );
    let needs = r#"[{"config": "owner", "title": "An owner"}, {"secret": "token", "title": "A token"}]"#;
    home.extension(
        "path/grove-bot",
        &format!(r#""scope": "person", "serves": true, "needs": {needs}, "setup": ["setup"], "later": 1"#),
        "",
    );
    home.extension(
        "bin/grove-files",
        r#""scope": "graph", "status": true"#,
        "echo '{\"attention\": 4, \"line\": \"4 to go over\", \"more\": 1}'",
    );
    home.extension("bin/grove-reader", r#""scope": "person", "serves": true"#, "");
    home.program("bin/grove-newer", "echo '{\"api\": 2}'");

    let listed = home.run(&["extensions", "--status"]).json();

    let described = |scope: &str, more: Value| {
        let mut all = json!({"api": 1, "title": "T", "about": "A", "scope": scope, "serves": false, "page": false,
                             "shareable": false,
                             "status": false, "needs": [], "setup": [], "actions": []});
        all.as_object_mut()
            .expect("an object")
            .extend(more.as_object().expect("an object").clone());
        all
    };
    let needs: Value = serde_json::from_str(needs).expect("JSON");
    expect_eq!(
        listed,
        json!([
            {"name": "bot", "on": true, "state": "needs_setup", "missing": needs, "muted": false,
             "description": described("person", json!({"serves": true, "needs": needs, "setup": ["setup"]}))},
            {"name": "files", "on": true, "state": "stopped", "muted": true,
             "description": described("graph", json!({"status": true})),
             "graphs": [
                 {"name": "Life", "root": home.path("Life"), "status": {"attention": 4, "line": "4 to go over"}},
                 {"name": "Papers", "root": home.path("Papers"), "problem": "the graph's allow doesn't have it"},
             ]},
            {"name": "gone", "on": true, "state": "unusable", "muted": false,
             "why": "there is no grove-gone beside grove or on the PATH",
             "graphs": [{"name": "Life", "root": home.path("Life")}]},
            {"name": "newer", "on": true, "state": "unusable", "muted": false,
             "why": "it needs a newer grove: its description is of version 2, and this grove knows version 1"},
            {"name": "reader", "on": false, "state": "off", "muted": false,
             "description": described("person", json!({"serves": true}))},
        ])
    );
}

#[gtest]
fn one_that_does_not_answer_in_time_is_unusable() {
    let home = Home::new("");
    home.program("bin/grove-slow", "exec sleep 60");
    let start = Instant::now();

    let listed = home.listed("slow");

    expect_that!(start.elapsed(), lt(Duration::from_secs(10)));
    expect_eq!(listed["state"], "unusable");
    expect_eq!(listed["why"], "it doesn't describe itself: no answer in 5 seconds");
}

#[gtest]
fn what_a_late_one_started_ends_with_it() {
    let home = Home::new("");
    let started = |name: &str| home.path(&format!("{name}.pid")).display().to_string();
    // One waits for its child; the other is gone, and its child holds the answer open.
    let waits = format!("sleep 60 & echo $! > '{}'; wait", started("waits"));
    let leaves = format!("sleep 60 & echo $! > '{}'", started("leaves"));
    home.program("bin/grove-waits", &waits);
    home.program("bin/grove-leaves", &leaves);

    home.run(&["extensions"]);

    for name in ["waits", "leaves"] {
        let pid = fs::read_to_string(started(name)).expect("it started a child");
        let is_alive = || {
            let asked = Command::new("/bin/kill")
                .args(["-0", pid.trim()])
                .stderr(Stdio::null())
                .status();
            asked.expect("kill runs").success()
        };
        let start = Instant::now();
        while is_alive() && start.elapsed() < Duration::from_secs(5) {
            sleep(Duration::from_millis(20));
        }
        expect_that!(is_alive(), eq(false), "the child of {name}");
    }
}

#[gtest]
fn the_running_service_is_believed_and_one_that_is_gone_is_not() {
    let home = Home::new("[good]\n[bad]\n[[graphs]]\nroot = \"~/Life\"\nextensions = [\"files\"]\n");
    let says = r#""scope": "person", "serves": true"#;
    home.extension("bin/grove-good", says, "exec sleep 60");
    home.extension("bin/grove-bad", says, "exit 3");
    home.extension("bin/grove-files", r#""scope": "graph""#, "exit 5");
    let before = home.listed("good");

    let mut service = home.serve();
    let good = home.wait_for_state("good", "running");
    let bad = home.wait_for_state("bad", "failing");
    let files = home.wait_for_state("files", "failing");
    // Killed, so it can't take its file away.
    service.0.kill().expect("it runs");
    service.0.wait().expect("it ends");
    let has_file = home.path(".local/state/typed-graph/service.json").is_file();

    expect_eq!(before["state"], "stopped");
    expect_eq!(good["state"], "running");
    expect_eq!(bad["why"], "ended with exit status: 3");
    expect_that!(
        bad["retry_at"].as_str().unwrap_or_default(),
        matches_regex("^20.*T.*[+-].*$")
    );
    expect_eq!(files["why"], "Life: ended with exit status: 5");
    expect_eq!(files.get("retry_at"), None);
    expect_that!(has_file, eq(true));
    expect_eq!(home.listed("good")["state"], "stopped");
}

#[gtest]
fn one_for_a_graph_that_serves_too_is_kept_once_while_a_graph_lists_it() {
    let two = "[[graphs]]\nroot = \"~/Life\"\nextensions = [\"files\"]\n\
               [[graphs]]\nroot = \"~/Papers\"\nextensions = [\"files\"]\n";
    let home = Home::new(two);
    home.extension(
        "bin/grove-files",
        r#""scope": "graph", "serves": true"#,
        "echo \"$1\" >> \"$HOME/ran\"\nif [ \"$1\" = serve ]; then trap 'echo ended >> \"$HOME/ran\"; exit 0' TERM\n\
         while [ ! -e \"$HOME/fail\" ]; do sleep 0.1; done; exit 3; fi",
    );
    let count = |what: &str| home.read("ran").lines().filter(|line| *line == what).count();
    let wait_for = |what: &str, times: usize| {
        let start = Instant::now();
        while count(what) < times && start.elapsed() < Duration::from_secs(20) {
            sleep(Duration::from_millis(50));
        }
        count(what)
    };
    let _service = home.serve();

    let running = home.wait_for_state("files", "running");
    expect_eq!(running["graphs"].as_array().map(Vec::len), Some(2));
    expect_eq!((wait_for("changed", 2), wait_for("serve", 1)), (2, 1));

    // Taken off one graph it goes on for the other, and with the last it ends.
    home.run(&["extensions", "disable", "files", "--graph", "Papers"]);
    expect_eq!(
        home.wait_for_state("files", "running")["graphs"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    sleep(Duration::from_secs(2));
    expect_eq!((count("serve"), count("ended")), (1, 0));
    home.run(&["extensions", "disable", "files", "--graph", "Life"]);
    expect_eq!(wait_for("ended", 1), 1);
    home.wait_for_state("files", "off");

    // A `serve` that fails is told over runs that went well.
    home.run(&["extensions", "enable", "files", "--graph", "Life"]);
    expect_eq!(wait_for("serve", 2), 2);
    home.write("fail", "");
    let failing = home.wait_for_state("files", "failing");
    expect_that!(failing["why"].as_str(), some(contains_substring("exit status: 3")));
    expect_that!(failing["retry_at"].as_str(), some(anything()));
}

#[gtest]
fn turning_one_on_needs_what_it_needs_and_the_service_follows() {
    let home = Home::new("# mine\n[bot]\nowner = 1 # me\nenabled = false\n[reader]\n");
    let says = r#""scope": "person", "serves": true"#;
    home.extension("bin/grove-reader", says, "exec sleep 60");
    home.extension(
        "bin/grove-bot",
        &format!(r#"{says}, "needs": [{{"secret": "token", "title": "a token"}}], "setup": ["setup"]"#),
        "exec sleep 60",
    );

    let refused = home.run(&["extensions", "enable", "bot"]);
    let config_then = home.config();
    home.write("grove-bot.token", "s");
    let _service = home.serve();
    home.wait_for_state("reader", "running");
    let on = home.run(&["extensions", "enable", "bot"]);
    let running = home.wait_for_state("bot", "running");
    let off = home.run(&["extensions", "disable", "reader"]);

    expect_eq!(refused.refusal(), (Some(3), "needs_setup".to_owned()));
    expect_that!(refused.err, contains_substring("it needs a token. Run grove bot setup"));
    expect_that!(config_then, contains_substring("enabled = false"));
    expect_eq!(
        (on.json()["name"].clone(), on.json()["on"].clone()),
        (json!("bot"), json!(true))
    );
    expect_eq!(running["state"], "running");
    expect_eq!(off.json()["state"], "off");
    expect_eq!(
        home.config(),
        "# mine\n[bot]\nowner = 1 # me\nenabled = true\n[reader]\nenabled = false\n"
    );
    expect_eq!(home.run(&["extensions", "enable", "no-such"]).code, Some(2));
}

#[gtest]
fn one_for_a_graph_is_turned_on_for_the_graph_that_is_named() {
    let home = Home::new(ALLOWING);
    home.extension("bin/grove-files", r#""scope": "graph""#, "");
    let turn = |args: &[&str]| home.run(&[&["extensions"], args].concat());

    let on = turn(&["enable", "files", "--graph", "Life"]);
    let config = home.config();
    let not_allowed = turn(&["enable", "files", "--graph", "Papers"]);
    let nowhere = turn(&["enable", "files"]);
    fs::create_dir(home.path("New")).expect("a folder");
    home.write("New/graph.toml", "format = \"0.1\"\n");
    let unnamed = turn(&["enable", "files", "--graph", "./New"]);
    let off = turn(&["disable", "files", "--graph", "Life"]);

    expect_eq!(on.json()["graphs"][0]["name"], "Life");
    expect_that!(
        config,
        starts_with("[[graphs]]\nroot = \"~/Life\"\nextensions = [\"files\"]\n[[graphs]]")
    );
    expect_eq!(not_allowed.refusal(), (Some(3), "not_allowed".to_owned()));
    expect_eq!(nowhere.code, Some(6));
    expect_eq!(unnamed.refusal(), (Some(4), "not_found".to_owned()));
    expect_eq!(off.json()["on"], false);
}

#[gtest]
fn one_whose_program_is_gone_can_be_turned_off_and_not_on() {
    let home = Home::new("[bot]\n[[graphs]]\nroot = \"~/Life\"\nextensions = [\"files\"]\n");

    let bot = home.run(&["extensions", "disable", "bot"]);
    let files = home.run(&["extensions", "disable", "files", "--graph", "Life"]);

    expect_eq!((bot.code, files.code), (Some(0), Some(0)), "{}{}", bot.err, files.err);
    expect_eq!(
        home.config(),
        "[bot]\nenabled = false\n[[graphs]]\nroot = \"~/Life\"\nextensions = []\n"
    );
    expect_eq!(home.run(&["extensions", "enable", "bot"]).code, Some(2));
    expect_eq!(home.run(&["extensions", "disable", "no-such"]).code, Some(2));
}

#[gtest]
fn an_extension_may_list_and_not_change_what_is_on() {
    let home = Home::new("[[graphs]]\nroot = \"~/Life\"\nextensions = [\"files\"]\n");
    home.extension("bin/grove-files", r#""scope": "graph""#, "");
    let config = home.config();

    for step in ["enable", "disable", "mute", "unmute"] {
        let refused = home.run_as(&["extensions", step, "files", "--graph", "Life"], Some("files"), "");
        expect_eq!(refused.refusal(), (Some(3), "not_allowed".to_owned()), "{step}");
    }
    expect_eq!(home.config(), config);
    expect_eq!(home.run_as(&["extensions"], Some("files"), "").code, Some(0));
}

#[gtest]
fn muting_is_kept_in_the_configuration() {
    let home = Home::new("");
    home.extension("bin/grove-reader", r#""scope": "person""#, "");

    let muted = home.run(&["extensions", "mute", "reader"]).json();
    let config = home.config();
    let unmuted = home.run(&["extensions", "unmute", "reader"]).json();

    expect_eq!((&muted["muted"], &unmuted["muted"]), (&json!(true), &json!(false)));
    expect_eq!(config, "[notices]\nmuted = [\"reader\"]\n");
}

#[gtest]
fn without_a_keychain_a_secret_is_a_file_that_only_the_person_reads() {
    let home = Home::new("");
    let secret = |step: &str, input: &str| {
        let mut child = home
            .command(&["secret", step, "token"], Some("bot"))
            .env("GROVE_SECURITY", "files")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("grove runs");
        let _ = child.stdin.take().expect("piped").write_all(input.as_bytes());
        let output = child.wait_with_output().expect("grove ends");
        (
            output.status.code(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
        )
    };
    let folder = ".config/typed-graph/secrets";
    let mode = |path: &str| fs::metadata(home.path(path)).expect("there").permissions().mode() & 0o777;

    expect_eq!(secret("has", "").0, Some(4));
    expect_eq!(secret("set", "one\n").0, Some(0));
    expect_eq!(secret("set", "two\n").0, Some(0));
    expect_eq!(secret("get", ""), (Some(0), "two\n".to_owned()));
    expect_eq!(
        (mode(folder), mode(&format!("{folder}/grove-bot.token"))),
        (0o700, 0o600)
    );
    expect_eq!(secret("delete", "").0, Some(0));
    expect_eq!(secret("delete", "").0, Some(0));
    expect_eq!(secret("get", "").0, Some(4));
}

#[gtest]
fn a_secret_is_the_last_extensions_and_is_given_back_as_it_was() {
    let home = Home::new("");
    let secret = |step: &str, chain, input: &str| home.run_as(&["secret", step, "token"], chain, input);
    let value = "123:a \"b\" \\c 'd' $HOME";

    let none = secret("get", Some("bot"), "");
    let has_none = secret("has", Some("bot"), "");
    let set = secret("set", Some("other,bot"), &format!("{value}\n"));
    let got = secret("get", Some("bot"), "");
    fs::remove_file(home.path("security-calls")).expect("it was called");
    let has = secret("has", Some("bot"), "");
    let has_calls = home.read("security-calls");

    expect_eq!(none.refusal(), (Some(4), "not_found".to_owned()));
    expect_eq!(has_none.code, Some(4));
    expect_eq!((set.code, set.out.as_str(), set.err.as_str()), (Some(0), "", ""));
    expect_eq!(got.out, format!("{value}\n"));
    expect_eq!((has.code, has.out.as_str()), (Some(0), ""));
    // Without -w, which reads it and may ask the person.
    expect_eq!(has_calls, "find-generic-password -s grove-bot -a token\n");
    expect_eq!(secret("get", Some("bot,other"), "").code, Some(4));
    expect_eq!(
        secret("get", None, "").refusal(),
        (Some(3), "not_an_extension".to_owned())
    );
    expect_eq!(
        secret("set", Some("a -s b"), "x").refusal(),
        (Some(3), "invalid_name".to_owned())
    );
    for unfit in ["", "two\nlines", "é"] {
        let refused = secret("set", Some("bot"), unfit);
        expect_eq!(refused.refusal(), (Some(3), "invalid_secret".to_owned()));
    }
}

#[gtest]
fn what_stops_a_run_at_a_change_names_no_file() {
    let home = Home::new(ALLOWING);
    home.extension("bin/grove-x", r#""scope": "graph""#, "echo ran");
    home.write("Life/.typed-graph/journal.json", "[\"a secret deed\"]");

    let changed = home.run(&["--graph", "Life", "x", "changed"]);

    expect_eq!((changed.code, changed.out.as_str()), (Some(1), ""));
    expect_eq!(
        changed.err,
        "grove: an interrupted change to the graph can't be finished: its journal isn't valid; any other grove \
         command there says more\n"
    );
}
