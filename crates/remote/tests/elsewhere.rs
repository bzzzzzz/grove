//! Two homes on one computer: `there`, with the graphs and `grove share`, and `here`, with `grove remote`. Both run by
//! `grove` as the service runs them, over the loopback address, which is the only one that may be asked without HTTPS.

use googletest::prelude::*;
use grove_remote::api;
use serde_json::{Value, json};
use std::fs::{self};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};
use tempfile::TempDir;

/// `grove`, beside the extensions, where `cargo build` of the workspace puts it.
fn grove() -> PathBuf {
    let grove = Path::new(env!("CARGO_BIN_EXE_grove-share")).with_file_name("grove");
    for name in ["grove", "grove-browse", "grove-classify"] {
        assert!(grove.with_file_name(name).exists(), "build {name} first: cargo build");
    }
    grove
}

/// A port that nothing listens on, and that no other test here gets. Asked by connecting: a listener opened here could be
/// inherited by a program another test starts just then.
fn free_port() -> u16 {
    static START: LazyLock<u64> = LazyLock::new(|| RandomState::new().build_hasher().finish() % 10_000);
    static TAKEN: AtomicU64 = AtomicU64::new(0);
    loop {
        let next = (*START + TAKEN.fetch_add(1, Ordering::Relaxed)) % 10_000;
        let port = 10_000 + next as u16;
        if TcpStream::connect(("127.0.0.1", port)).is_err() {
            return port;
        }
    }
}

fn wait_for<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let until = Instant::now() + Duration::from_secs(30);
    while Instant::now() < until {
        if let Some(found) = look() {
            return found;
        }
        sleep(Duration::from_millis(50));
    }
    panic!("waited too long for {what}");
}

/// Stopped when dropped, so a failing test leaves nothing running.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        if self.0.try_wait().is_ok_and(|status| status.is_none()) {
            let _ = Command::new("kill").arg(self.0.id().to_string()).status();
        }
        let _ = self.0.wait();
    }
}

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

struct Home(TempDir);

impl Home {
    fn new() -> Home {
        Home(TempDir::new().expect("a folder"))
    }

    fn path(&self, path: &str) -> PathBuf {
        self.0.path().join(path)
    }

    fn write(&self, path: &str, content: &str) {
        let path = self.path(path);
        fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
        fs::write(path, content).expect("written");
    }

    /// An extension on the PATH, on as the configuration has its table.
    fn extension(&self, name: &str, description: &str, script: &str) {
        let path = format!("bin/grove-{name}");
        let says = format!(r#"{{"api": 1, "title": "T", "about": "A", "scope": "person", {description}}}"#);
        self.write(
            &path,
            &format!("#!/bin/sh\n[ \"$1\" = --describe ] && echo '{says}' && exit\n{script}\n"),
        );
        make_executable(&self.path(&path));
        let config = self.read(".config/typed-graph/config.toml");
        self.write(".config/typed-graph/config.toml", &format!("{config}[{name}]\n"));
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.path(path)).unwrap_or_default()
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(grove());
        command
            .args(args)
            .current_dir(self.0.path())
            .env("HOME", self.0.path())
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    self.path("bin").display(),
                    std::env::var("PATH").unwrap_or_default()
                ),
            )
            // Never the person's own Keychain.
            .env("GROVE_SECURITY", "files")
            .env_remove("GROVE_EXTENSION")
            .stdin(Stdio::null());
        command
    }

    fn run(&self, args: &[&str]) -> Answer {
        self.run_with(args, "", &[])
    }

    fn run_with(&self, args: &[&str], input: &str, variables: &[(&str, &str)]) -> Answer {
        let mut child = self
            .command(args)
            .envs(variables.iter().copied())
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

    fn serve(&self, extension: &str) -> Running {
        let log = fs::File::create(self.path(&format!("{extension}.log"))).expect("a log");
        let child = self
            .command(&[extension, "serve"])
            .stdout(log.try_clone().expect("a log"))
            .stderr(log)
            .spawn()
            .expect("it runs");
        Running(child)
    }

    /// Serves, and waits until it answers.
    fn serve_on(&self, extension: &str, port: u16) -> Running {
        let mut running = self.serve(extension);
        wait_for(extension, || {
            let ended = running.0.try_wait().expect("a status");
            assert!(ended.is_none(), "{}", self.read(&format!("{extension}.log")));
            TcpStream::connect(("127.0.0.1", port)).ok()
        });
        running
    }
}

/// Both homes, with `share` running there. There are the graphs Life and Notes, and Papers, which doesn't let `share` in.
struct Two {
    here: Home,
    there: Home,
    port: u16,
    browse: u16,
    classify: u16,
    share: Option<Running>,
}

impl Two {
    fn new() -> Two {
        let (here, there) = (Home::new(), Home::new());
        let (port, browse, classify) = (free_port(), free_port(), free_port());
        there.write("Life/People/Ann.md", "# Ann\n\nA friend.\n");
        there.write("Notes/Secret plan.md", "A plan.\n");
        there.write("Papers/Deed.md", "A deed.\n");
        for graph in ["Life", "Notes", "Papers"] {
            assert_eq!(there.run(&["init", graph]).code, Some(0));
        }
        there.write(
            ".config/typed-graph/config.toml",
            &format!(
                "[[graphs]]\nroot = \"~/Life\"\nextensions = [\"classify\"]\n\
                 [[graphs]]\nroot = \"~/Notes\"\nextensions = [\"classify\"]\n\
                 [[graphs]]\nroot = \"~/Papers\"\nallow = [\"browse\"]\n\
                 [share]\nport = {port}\n[browse]\nport = {browse}\n[classify]\nport = {classify}\n"
            ),
        );
        let share = Some(there.serve_on("share", port));
        Two {
            here,
            there,
            port,
            browse,
            classify,
            share,
        }
    }

    fn address(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// Lets `here` in with these, and returns its token.
    fn join(&self, given: &[&str]) -> String {
        let args: Vec<_> = ["share", "add", "laptop"]
            .into_iter()
            .chain(given.iter().copied())
            .collect();
        let added = self.there.run(&args);
        assert_eq!(added.code, Some(0), "{}", added.err);
        let token = added.out.trim().to_owned();
        let joined = self
            .here
            .run_with(&["remote", "add", "home", &self.address()], &token, &[]);
        assert_eq!(joined.code, Some(0), "{}", joined.err);
        token
    }

    fn ask(&self, method: &str, path: &str, token: &str, more: &str, body: &str) -> Http {
        let authorization = format!("Authorization: Bearer {token}\r\nContent-Type: application/json\r\n{more}");
        http(self.port, method, path, &authorization, body)
    }
}

struct Http {
    status: u16,
    head: String,
    body: String,
}

impl Http {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|e| panic!("{e}: {} {}", self.status, self.body))
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|line| {
            let (own, value) = line.split_once(": ")?;
            own.eq_ignore_ascii_case(name).then_some(value)
        })
    }
}

/// A request written by hand, as HTTP/1.0, so that the answer comes in one piece. `more` are headers, each with its end.
fn http(port: u16, method: &str, path: &str, more: &str, body: &str) -> Http {
    http_to(port, &format!("127.0.0.1:{port}"), method, path, more, body)
}

/// A request to `port` for the address `host`, as what is in front of a server passes it on.
fn http_to(port: u16, host: &str, method: &str, path: &str, more: &str, body: &str) -> Http {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connected");
    let length = if body.is_empty() {
        String::new()
    } else {
        format!("Content-Length: {}\r\n", body.len())
    };
    let host = format!("Host: {host}\r\n");
    let request = format!("{method} {path} HTTP/1.0\r\n{host}{length}{more}\r\n{body}");
    stream.write_all(request.as_bytes()).expect("sent");
    let mut raw = Vec::new();
    let _ = stream.read_to_end(&mut raw);
    let raw = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let status = head.split(' ').nth(1).and_then(|status| status.parse().ok());
    Http {
        status: status.unwrap_or_default(),
        head: head.to_owned(),
        body: body.to_owned(),
    }
}

#[gtest]
fn a_graph_elsewhere_is_read_and_changed_as_one_here() {
    let two = Two::new();
    two.join(&["--graph", "Life"]);
    let here = &two.here;

    let listed = here.run(&["graphs"]).json();
    expect_eq!(
        listed,
        json!([{"name": "Life", "root": "home:Life", "usable": true, "extensions": [], "server": "home", "remote_name": "Life"}])
    );

    // Said there, it is the same but for the file.
    let mut own = two.there.run(&["--graph", "Life", "get", "People/Ann"]).json();
    expect_that!(own["file"].as_str(), some(anything()));
    own.as_object_mut().expect("a record").shift_remove("file");
    let got = here.run(&["--graph", "home:Life", "get", "People/Ann"]).json();
    expect_eq!(got, own);
    for args in [
        &["tree"][..],
        &["describe"],
        &["check"],
        &["query", r#"{"name": "Ann"}"#],
        &["search", "friend"],
        &["classify", "status"],
        &["get", "Nobody"],
        &["query", "{"],
    ] {
        let run = |home: &Home, graph| home.run(&[&["--graph", graph], args].concat());
        let (own, got) = (run(&two.there, "Life"), run(here, "Life"));
        expect_eq!(
            (got.code, &got.out, &got.err),
            (own.code, &own.out, &own.err),
            "{args:?}"
        );
    }

    let edits = r#"[{"create": {"under": {"path": "People"}, "name": "Bob", "title": "Bob the builder"}}]"#;
    let bad = r#"[{"merge": {"path": "A"}}]"#;
    for (args, edits) in [
        (&["apply", "--dry-run"][..], edits),
        (&["apply"], "[{"),
        (&["apply"], bad),
    ] {
        let run = |home: &Home| home.run_with(&[&["--graph", "Life"], args].concat(), edits, &[]);
        let (own, got) = (run(&two.there), run(here));
        expect_eq!((got.code, &got.err), (own.code, &own.err), "{args:?}");
    }
    expect_that!(two.there.path("Life/People/Bob.md").exists(), eq(false));
    let written = here.run_with(&["--graph", "Life", "apply", "--reason", "met"], edits, &[]);
    expect_eq!(written.code, Some(0), "{}", written.err);
    let bob = two.there.run(&["--graph", "Life", "get", "People/Bob"]).json();
    expect_eq!(bob["title"], "Bob the builder");
}

#[gtest]
fn files_folders_and_text_are_captured_there() {
    let two = Two::new();
    two.there
        .write("Life/.tree.toml", "[fields]\ndescription = { kind = \"text\" }\n");
    two.join(&["--graph", "Life"]);
    let here = &two.here;
    here.write("Trip/a/b.txt", "deep");
    here.write("-odd name.txt", "odd");

    for args in [
        &["capture", "Trip", "--note", "of June"][..],
        &["capture", "--", "-odd name.txt"],
        &["capture", "--text", "an idea"],
    ] {
        let answer = here.run(&[&["--graph", "home:Life"], args].concat());
        expect_eq!(answer.code, Some(0), "{args:?}: {}", answer.err);
    }

    expect_eq!(two.there.read("Life/Inbox/Trip/a/b.txt"), "deep");
    expect_eq!(two.there.read("Life/Inbox/-odd name.txt"), "odd");
    let found = two.there.run(&["--graph", "Life", "search", "idea"]).json();
    expect_eq!(found.as_array().map(Vec::len), Some(1));
    // Nothing of it stays outside the graph.
    expect_eq!(here.run(&["--graph", "home:Life", "capture", "gone.txt"]).code, Some(1));
}

#[gtest]
fn a_device_uses_only_what_it_was_given_until_it_is_removed() {
    let two = Two::new();
    let none = two.there.run(&["share", "add", "phone"]);
    expect_that!(none.err, contains_substring("nothing is given by itself"));
    let papers = two.there.run(&["share", "add", "phone", "--graph", "Papers"]);
    expect_that!(papers.err, contains_substring("doesn't have \"share\""));
    let token = two.join(&["--graph", "Life", "--page", "browse"]);
    let here = &two.here;

    let about = two.ask("GET", "/v1/about", &token, "", "").json();
    expect_eq!(about, json!({"api": 1, "graphs": ["Life"], "pages": ["browse"]}));
    // One that is there and one that isn't are refused alike.
    for graph in ["Notes", "Papers", "None", "../Notes"] {
        let asked = json!({"graph": graph, "command": {"tree": {}}}).to_string();
        let ran = two.ask("POST", "/v1/run", &token, "", &asked).json();
        expect_eq!(ran["code"], 4, "{graph}");
        expect_that!(ran["err"].as_str(), some(contains_substring("there is no graph")));
    }
    for command in [
        json!({"ask": {}}),
        json!({"tree": {"root": "/"}}),
        json!({"extension": ["classify", "run"]}),
    ] {
        let asked = json!({"graph": "Life", "command": command}).to_string();
        let refused = two.ask("POST", "/v1/run", &token, "", &asked);
        expect_eq!((refused.status, &refused.json()["code"]), (422, &json!("unsupported")));
    }
    let classify = two.ask("POST", "/v1/pages/classify/url", &token, "", r#"{"path": "/"}"#);
    expect_eq!(classify.status, 403);

    for wrong in ["", "x", &token[1..], &token.to_uppercase()] {
        for path in ["/v1/about", "/v1/notices", "/", "/v1/pages/browse/request"] {
            let refused = two.ask("GET", path, wrong, "", "");
            expect_eq!(refused.status, 401, "{path}");
            expect_that!(refused.body, not(contains_substring("Life")));
        }
    }
    // The token is nowhere there.
    let kept = two.there.read(".local/state/typed-graph/devices.json");
    expect_that!(kept, contains_substring("laptop"));
    expect_that!(kept, not(contains_substring(token.as_str())));
    expect_that!(two.there.read("share.log"), not(contains_substring("Life")));

    // What the graph says now holds at once, and so does taking the device out.
    let config = two.there.read(".config/typed-graph/config.toml");
    two.there.write(
        ".config/typed-graph/config.toml",
        &config.replacen("root = \"~/Life\"\n", "root = \"~/Life\"\nallow = [\"classify\"]\n", 1),
    );
    expect_eq!(
        here.run(&["--graph", "home:Life", "tree"]).refusal(),
        (Some(4), "not_found".to_owned())
    );
    two.there.write(".config/typed-graph/config.toml", &config);
    expect_eq!(here.run(&["--graph", "home:Life", "tree"]).code, Some(0));
    expect_eq!(two.there.run(&["share", "remove", "laptop"]).code, Some(0));
    expect_eq!(
        here.run(&["--graph", "home:Life", "tree"]).refusal(),
        (Some(3), "not_allowed".to_owned())
    );
}

#[gtest]
fn what_has_to_be_done_there_is_refused_here_and_extensions_do_not_reach_it() {
    let two = Two::new();
    two.join(&["--graph", "Life"]);
    let here = &two.here;

    for args in [&["ask", "--who"][..], &["classify", "run"]] {
        let refused = here.run(&[&["--graph", "home:Life"], args].concat());
        expect_eq!(refused.refusal(), (Some(3), "unsupported".to_owned()), "{args:?}");
    }
    let enable = here.run(&["--graph", "home:Life", "extensions", "enable", "classify"]);
    expect_eq!(enable.refusal(), (Some(3), "not_allowed".to_owned()));

    let bot = &[("GROVE_EXTENSION", "telegram")];
    expect_eq!(here.run_with(&["graphs"], "", bot).json(), json!([]));
    for args in [
        &["--graph", "home:Life", "tree"][..],
        &["remote", "call", "home", "Life"],
        &["browse@home", "url"],
    ] {
        expect_eq!(
            here.run_with(args, "", bot).refusal(),
            (Some(3), "not_allowed".to_owned()),
            "{args:?}"
        );
    }

    let plain = here.run_with(&["remote", "add", "other", "http://192.0.2.1"], "token", &[]);
    expect_that!(plain.err, contains_substring("without https"));
}

#[gtest]
fn removing_the_server_forgets_its_token_and_graphs() {
    let two = Two::new();
    let token = two.join(&["--graph", "Life"]);
    let secret = ".config/typed-graph/secrets/grove-remote.token-home";
    expect_eq!(two.here.read(secret), token);
    expect_that!(
        two.here.read(".config/typed-graph/config.toml"),
        not(contains_substring(token.as_str()))
    );

    expect_eq!(two.here.run(&["remote", "remove", "home"]).code, Some(0));

    expect_eq!(two.here.read(secret), "");
    expect_eq!(two.here.run(&["graphs"]).json(), json!([]));
}

#[gtest]
fn when_there_is_no_answer_it_says_so() {
    let mut two = Two::new();
    two.join(&["--graph", "Life"]);
    two.share = None;

    let lost = two.here.run(&["--graph", "home:Life", "tree"]);
    expect_eq!(lost.code, Some(1));
    expect_that!(lost.err, contains_substring("home can't be reached"));

    // Something else that answers there isn't taken for it.
    let _other = two.there.serve_on("browse", two.browse);
    let config = two.here.read(".config/typed-graph/config.toml");
    let other = config.replace(&two.port.to_string(), &two.browse.to_string());
    two.here.write(".config/typed-graph/config.toml", &other);
    let other = two.here.run(&["--graph", "home:Life", "tree"]);
    expect_that!(other.err, contains_substring("isn't grove share"));
}

#[gtest]
fn the_pages_there_open_here_and_show_only_the_graphs_given() {
    let mut two = Two::new();
    let _browse = two.there.serve_on("browse", two.browse);
    let _classify = two.there.serve_on("classify", two.classify);
    let token = two.join(&["--graph", "Life", "--page", "browse", "--page", "classify"]);
    let _remote = two.here.serve("remote");
    let link = |name: &str, path: &str| {
        let url = wait_for(name, || {
            let answer = two.here.run(&[name, "url", "--path", path]);
            (answer.code == Some(0)).then(|| answer.out.trim().to_owned())
        });
        let rest = url
            .strip_prefix("http://127.0.0.1:")
            .expect("an address of this computer")
            .to_owned();
        let (port, path) = rest.split_once('/').expect("a path");
        (port.parse::<u16>().expect("a port"), format!("/{path}"))
    };

    let (port, path) = link("browse@home", "/g/Life");
    let signed = http(port, "GET", &path, "Sec-Fetch-Site: none\r\n", "");
    expect_that!(signed.header("location"), some(eq("/g/Life")), "{}", signed.head);
    let session = signed.header("set-cookie").expect("a cookie");
    let session = session.split(';').next().unwrap_or_default().to_owned();
    let own = "Sec-Fetch-Site: same-origin\r\n";
    let graphs = http(port, "GET", "/api/graphs", own, "");
    expect_eq!(
        graphs.json(),
        json!([{"name": "Life", "usable": true, "problem": null}])
    );
    expect_eq!(graphs.header("grove-share"), None);
    expect_that!(
        http(port, "GET", "/api/graphs/Life/records/People/Ann", own, "").body,
        contains_substring("A friend.")
    );
    // The reader saves a text there, in the graphs given alone.
    let ann = http(port, "GET", "/api/graphs/Life/records/People/Ann", own, "").json();
    let body = json!({"text": "A good friend.\n", "revision": ann["record"]["revision"]}).to_string();
    let writes = format!("{own}X-CSRF-Protection: 1\r\nContent-Type: application/json\r\n");
    let signed_in = format!("{writes}Cookie: {session}\r\n");
    let save = |headers: &str, graph: &str| {
        let path = format!("/api/graphs/{graph}/text/People/Ann");
        http(port, "PUT", &path, headers, &body).status
    };
    expect_eq!(save(&writes, "Life"), 401);
    expect_eq!(save(&signed_in, "Notes"), 404);
    expect_eq!(save(&signed_in, "Life"), 200);
    expect_that!(
        http(port, "GET", "/api/graphs/Life/records/People/Ann", own, "").body,
        contains_substring("A good friend.")
    );
    // A client can't ask for more.
    let more = format!("{own}Grove-Graphs: Notes\r\nGrove-Path: /api/graphs/Notes/children\r\n");
    expect_eq!(http(port, "GET", "/api/graphs/Notes/children", &more, "").status, 404);
    let direct = "Grove-Path: /api/graphs/Notes/children\r\nGrove-Graphs: Notes\r\n";
    expect_eq!(
        two.ask("GET", "/v1/pages/browse/request", &token, direct, "").status,
        404
    );
    for path in ["//evil.example/", "http://evil.example/", "@evil.example/"] {
        let strange = format!("Grove-Path: {path}\r\n");
        expect_eq!(
            two.ask("GET", "/v1/pages/browse/request", &token, &strange, "").status,
            422,
            "{path}"
        );
    }
    // Nor can another web page.
    expect_eq!(
        http(port, "GET", "/api/graphs", "Sec-Fetch-Site: cross-site\r\n", "").status,
        403
    );

    let (port, path) = link("classify@home", "/g/Life");
    expect_eq!(http(port, "GET", "/api/graphs", own, "").status, 401);
    let signed = http(port, "GET", &path, "Sec-Fetch-Site: none\r\n", "");
    expect_that!(signed.header("location"), some(eq("/g/Life")), "{}", signed.head);
    let cookie = signed.header("set-cookie").expect("a cookie");
    expect_that!(cookie, starts_with(format!("remote-{port}-")));
    let cookie = format!(
        "{own}Cookie: other=1; {}\r\n",
        cookie.split(';').next().unwrap_or_default()
    );
    let graphs = http(port, "GET", "/api/graphs", &cookie, "").json();
    let names: Vec<_> = graphs
        .as_array()
        .into_iter()
        .flatten()
        .map(|graph| &graph["name"])
        .collect();
    expect_eq!(names, [&json!("Life")]);
    expect_eq!(http(port, "GET", "/api/graphs/Notes", &cookie, "").status, 404);

    // The extensions there are listed here, and stay listed when the computer can't be reached.
    let list = |here: &Home, status: bool| {
        let args: &[&str] = if status {
            &["extensions", "--status"]
        } else {
            &["extensions"]
        };
        let rows = here.run(args).json();
        let rows = rows.as_array().cloned().unwrap_or_default();
        rows.into_iter()
            .filter(|row| row["server"] == "home")
            .collect::<Vec<_>>()
    };
    let rows = wait_for("the extensions", || {
        Some(list(&two.here, false)).filter(|rows| !rows.is_empty())
    });
    let names: Vec<_> = rows
        .iter()
        .map(|row| row["name"].as_str().unwrap_or_default())
        .collect();
    expect_eq!(names, ["browse@home", "classify@home"]);
    expect_eq!(rows[0]["description"]["title"], "Reader (home)");
    expect_eq!(rows[1]["graphs"], Value::Null);
    let muted = two.here.run(&["extensions", "mute", "classify@home"]).json();
    expect_eq!(muted["muted"], true);
    expect_eq!(
        two.here.run(&["extensions", "disable", "classify@home"]).refusal().0,
        Some(3)
    );

    two.share = None;
    let rows = list(&two.here, true);
    expect_eq!(rows.len(), 2);
    expect_eq!(rows[0]["state"], "unusable");
    expect_that!(
        rows[0]["why"].as_str(),
        some(contains_substring("home can't be reached"))
    );
    expect_eq!(http(port, "GET", "/api/graphs", &cookie, "").status, 502);
}

#[gtest]
fn no_link_is_made_while_sharing_is_off() {
    let mut two = Two::new();
    let _classify = two.there.serve_on("classify", two.classify);
    let add = |two: &Two, name: &str| {
        let address = ["--address", "https://home.example.ts.net"];
        let given = ["--graph", "Life", "--page", "classify"];
        two.there.run(&[&["share", "add", name][..], &address, &given].concat())
    };
    expect_eq!(add(&two, "phone").code, Some(0));
    two.share = None;

    // On, and not running.
    let stopped = two.there.run(&["share", "link", "phone"]);
    expect_eq!(stopped.code, Some(1));
    expect_that!(stopped.err, contains_substring("grove serve on"));
    let off = two.there.run(&["extensions", "disable", "share"]);
    assert_eq!(off.code, Some(0), "{}", off.err);
    for refused in [add(&two, "tablet"), two.there.run(&["share", "link", "phone"])] {
        expect_eq!(refused.code, Some(1));
        expect_eq!(refused.out, "");
        expect_that!(refused.err, contains_substring("grove extensions enable share"));
    }
    // Nothing was kept of the tablet, so the same command works once sharing is on.
    let names = |two: &Two| {
        let rows = two.there.run(&["share", "list"]).json();
        let rows = rows.as_array().expect("rows").iter();
        rows.map(|row| row["name"].as_str().expect("a name").to_owned())
            .collect::<Vec<_>>()
    };
    expect_that!(names(&two), elements_are![eq("phone")]);
    // A token doesn't run out, so a computer gets its own, and is told.
    let laptop = two.there.run(&["share", "add", "laptop", "--graph", "Life"]);
    expect_eq!(laptop.code, Some(0));
    expect_that!(laptop.err, contains_substring("grove extensions enable share"));

    two.share = Some(two.there.serve_on("share", two.port));
    expect_eq!(add(&two, "tablet").code, Some(0));
}

#[gtest]
fn a_browser_is_let_in_by_a_link_and_opens_only_what_it_was_given() {
    let two = Two::new();
    let _browse = two.there.serve_on("browse", two.browse);
    let classify = two.there.serve_on("classify", two.classify);
    let host = "home.example.ts.net";
    let address = format!("https://{host}");
    let add = |more: &[&str]| {
        let args = ["share", "add", "phone", "--address", &address];
        two.there.run(&[&args[..], more].concat())
    };
    expect_eq!(add(&["--page", "browse"]).code, Some(1));
    expect_eq!(add(&["--graph", "Papers", "--page", "browse"]).code, Some(1));
    let added = add(&["--graph", "Life", "--page", "browse", "--page", "classify"]);
    assert_eq!(added.code, Some(0), "{}", added.err);
    let link = |added: &Answer| {
        let link = added.out.trim().strip_prefix(&address).expect("a link").to_owned();
        let code = link.strip_prefix("/let-in?").expect("a code").to_owned();
        (link, code)
    };
    let (path, code) = link(&added);
    for port in [443, two.browse, two.classify] {
        let line = format!("tailscale serve --bg --https={port} {}\n", two.port);
        expect_that!(added.err, contains_substring(line));
    }
    let (reader, review) = (format!("{host}:{}", two.browse), format!("{host}:{}", two.classify));
    let own = "Sec-Fetch-Site: same-origin\r\n";
    let ask = |host: &str, method: &str, path: &str, more: &str| http_to(two.port, host, method, path, more, "");

    // Nobody is let in without it, and to look at the link doesn't spend it.
    for (host, path) in [
        (host, "/"),
        (&reader, "/"),
        (&reader, "/api/graphs"),
        (&reader, "/assets/../api/graphs"),
        (&reader, "/assets/%2e%2e/api/graphs"),
        (&review, "/api/graphs"),
    ] {
        expect_eq!(ask(host, "GET", path, own).status, 401, "{host}{path}");
    }
    for _ in 0..2 {
        expect_eq!(ask(host, "GET", &path, "Sec-Fetch-Site: none\r\n").status, 200);
    }
    let spend = |code: &str, site: &str| http_to(two.port, host, "POST", "/let-in", site, code);
    expect_eq!(spend(&code, "Sec-Fetch-Site: cross-site\r\n").status, 403);
    let let_in = spend(&code, own);
    expect_eq!(let_in.status, 303);
    expect_eq!(let_in.header("location"), Some("/"));
    let cookie = let_in.header("set-cookie").expect("a cookie");
    expect_that!(cookie, starts_with("__Host-grove-share="));
    expect_that!(
        cookie,
        contains_substring("; Path=/; Secure; HttpOnly; SameSite=Strict; ")
    );
    expect_eq!(spend(&code, own).status, 403);
    let cookie = format!("Cookie: other=1; {}\r\n", cookie.split(';').next().unwrap_or_default());
    let signed_in = format!("{own}{cookie}");

    // A link on another website comes without the cookie. It leads on to the same address, and nowhere else.
    let elsewhere = "Sec-Fetch-Site: cross-site\r\nSec-Fetch-Mode: navigate\r\nSec-Fetch-Dest: document\r\n";
    let led = ask(&reader, "GET", "/g/Life?a=1&b=%22", elsewhere);
    expect_eq!(led.status, 200);
    expect_that!(led.body, contains_substring("<a href=\"/g/Life?a=1&amp;b=%22\">"));

    // The first address is Grove's own page, which leads to the others, each on its own port.
    expect_eq!(
        ask(host, "GET", "/api/pages", &signed_in).json(),
        json!([{"name": "browse", "title": "Reader"}, {"name": "classify", "title": "Classifier"}])
    );
    let at = |name: &str, path: &str| {
        let path = format!("/api/pages/{name}/address?path={path}");
        ask(host, "GET", &path, &signed_in)
    };
    expect_eq!(
        at("browse", "/g/Life?a%3D1").json(),
        json!({"address": format!("https://{reader}/g/Life?a=1")})
    );
    expect_eq!(at("browse", "//evil.example").status, 422);
    expect_eq!(at("upheap", "/").status, 404);
    for path in ["/", "/browse/g/Life"] {
        // Not 200: a build without the web app has no page to give.
        let own = ask(host, "GET", path, &signed_in);
        expect_that!(own.status, any![eq(200), eq(404)]);
        let policy = own.header("content-security-policy").unwrap_or_default().to_owned();
        expect_that!(
            policy,
            ends_with(format!("frame-src https://{host}:*; frame-ancestors 'none'"))
        );
    }
    // It alone may show them in a frame, and a frame can't be sent a form.
    let frames = |more: &str| format!("Sec-Fetch-Site: same-site\r\nSec-Fetch-Mode: navigate\r\n{more}{cookie}");
    for page in [&reader, &review] {
        let framed = ask(page, "GET", "/", &frames("Sec-Fetch-Dest: iframe\r\n"));
        expect_that!(framed.status, any![eq(200), eq(404)]);
        let policy = framed.header("content-security-policy").unwrap_or_default().to_owned();
        expect_that!(policy, ends_with(format!("frame-ancestors {address}")));
        let sent = ask(page, "POST", "/", &frames("Sec-Fetch-Dest: iframe\r\n"));
        expect_eq!(sent.status, 403);
    }
    let opens =
        format!("Sec-Fetch-Site: same-site\r\nSec-Fetch-Mode: navigate\r\nSec-Fetch-Dest: document\r\n{cookie}");
    for host in [&reader, &review] {
        // Not 403: a build without the web app has no page to give.
        let opened = ask(host, "GET", "/", &opens);
        expect_that!(opened.status, any![eq(200), eq(404)]);
        expect_eq!(opened.header("set-cookie"), None);
        let graphs = ask(host, "GET", "/api/graphs", &signed_in).json();
        let names: Vec<_> = graphs
            .as_array()
            .into_iter()
            .flatten()
            .map(|graph| &graph["name"])
            .collect();
        expect_eq!(names, [&json!("Life")]);
        for (path, more) in [
            ("/api/graphs/Notes", ""),
            ("/api/graphs/Notes/children", "Grove-Graphs: Notes\r\n"),
        ] {
            expect_eq!(
                ask(host, "GET", path, &format!("{signed_in}{more}")).status,
                404,
                "{host}{path}"
            );
        }
        for site in ["cross-site", "same-site"] {
            let other = format!("Sec-Fetch-Site: {site}\r\n{cookie}");
            expect_eq!(ask(host, "GET", "/api/graphs", &other).status, 403, "{site}");
        }
    }
    expect_eq!(ask(&format!("{host}:1"), "GET", "/", &signed_in).status, 404);

    // The icons for the home screen may be asked for without the cookie, and nothing beside them.
    let icon = |host: &str| ask(host, "GET", "/apple-touch-icon.png", "");
    expect_that!(ask(host, "GET", "/manifest.webmanifest", "").status, not(eq(401)));
    expect_eq!(ask(host, "GET", "/assets/none.js", "").status, 401);
    expect_eq!(icon(host).status, 200);
    expect_that!(
        icon(host).head.to_lowercase(),
        contains_substring("content-type: image/png")
    );
    for page in [&reader, &review] {
        // A page whose web app wasn't built into it has none, which it says itself.
        expect_that!(icon(page).status, any![eq(200), eq(404)], "{page}");
    }
    expect_eq!(ask(&reader, "GET", "/logo.svg", "").status, 401);

    // One that asks for a script with a body that never comes doesn't have the page forgotten.
    for _ in 0..3 {
        let broken = format!("GET /assets/none.js HTTP/1.0\r\nHost: {reader}\r\nContent-Length: 5\r\n\r\n");
        let mut stream = TcpStream::connect(("127.0.0.1", two.port)).expect("connected");
        stream.write_all(broken.as_bytes()).expect("sent");
        let mut said = String::new();
        let _ = stream.read_to_string(&mut said);
        expect_false!(said.starts_with("HTTP/1.0 502"), "{said}");
        expect_that!(ask(&reader, "GET", "/assets/none.js", "").status, not(eq(401)));
    }

    // It saves a text, as the page is signed in to here.
    expect_eq!(
        ask(&reader, "GET", "/api/session", &signed_in).json(),
        json!({"signedIn": true})
    );
    let ann = "/api/graphs/Life/records/People/Ann";
    let revision = ask(&reader, "GET", ann, &signed_in).json()["record"]["revision"].clone();
    let body = json!({"text": "Written on the phone.\n", "revision": revision}).to_string();
    let save = |headers: &str, graph: &str| {
        let headers = format!("{headers}Content-Type: application/json\r\n");
        let path = format!("/api/graphs/{graph}/text/People/Ann");
        http_to(two.port, &reader, "PUT", &path, &headers, &body).status
    };
    expect_eq!(save(&signed_in, "Life"), 403);
    let writes = format!("{signed_in}X-CSRF-Protection: 1\r\n");
    expect_eq!(save(&writes, "Notes"), 404);
    expect_eq!(save(&writes, "Life"), 200);
    expect_that!(
        two.there.read("Life/People/Ann.md"),
        contains_substring("Written on the phone.")
    );

    // A page that was started again has forgotten the sign-in, and a new one is made.
    drop(classify);
    let _classify = two.there.serve_on("classify", two.classify);
    expect_eq!(ask(&review, "GET", "/api/graphs", &signed_in).status, 200);

    // Its cookie is no token of a computer, and a computer's token no cookie.
    let token = cookie.trim().rsplit('=').next().unwrap_or_default();
    expect_eq!(two.ask("GET", "/v1/about", token, "", "").status, 401);
    let laptop = two.join(&["--graph", "Life", "--page", "browse"]);
    let as_cookie = format!("{own}Cookie: __Host-grove-share={laptop}\r\n");
    expect_eq!(ask(&reader, "GET", "/api/graphs", &as_cookie).status, 401);
    expect_eq!(two.there.run(&["share", "link", "laptop"]).code, Some(1));

    // A new link takes the place of the sign-in once it is used, and removing the device ends it.
    let (_, code) = link(&two.there.run(&["share", "link", "phone"]));
    expect_eq!(ask(host, "GET", "/api/pages", &signed_in).status, 200);
    let again = spend(&code, own);
    expect_eq!(ask(host, "GET", "/", &signed_in).status, 401);
    let again = again
        .header("set-cookie")
        .expect("a cookie")
        .split(';')
        .next()
        .unwrap_or_default()
        .to_owned();
    let signed_in = format!("{own}Cookie: {again}\r\n");
    expect_eq!(ask(&reader, "GET", "/api/graphs", &signed_in).status, 200);
    let rows = two.there.run(&["share", "list"]).json();
    expect_eq!(
        rows[0],
        json!({"name": "phone", "graphs": ["Life"], "pages": ["browse", "classify"], "address": address, "signed_in": true})
    );
    expect_eq!(two.there.run(&["share", "remove", "phone"]).code, Some(0));
    expect_eq!(ask(&reader, "GET", "/api/graphs", &signed_in).status, 401);
}

#[gtest]
fn notices_come_from_the_graphs_given_and_a_file_opens_in_the_reader() {
    let two = Two::new();
    two.join(&["--graph", "Life", "--page", "browse"]);
    let _remote = two.here.serve("remote");
    // The first answer says where to start.
    wait_for("the first answer", || {
        let last = two.here.read(".local/state/typed-graph/remote/notices.json");
        (!last.is_empty()).then_some(())
    });
    let tell = |graph: Option<&str>, notice: Value, from: &str| {
        let args: Vec<_> = graph
            .iter()
            .flat_map(|graph| ["--graph", graph])
            .chain(["notify"])
            .collect();
        let told = two
            .there
            .run_with(&args, &notice.to_string(), &[("GROVE_EXTENSION", from)]);
        assert_eq!(told.code, Some(0), "{}", told.err);
    };
    let life = two.there.path("Life");
    let notes = two.there.path("Notes");
    let papers = two.there.path("Papers");
    let file = two.there.path("Life/People/Ann.md");
    tell(notes.to_str(), json!({"title": "of Notes"}), "classify");
    tell(papers.to_str(), json!({"title": "of Papers"}), "browse");
    tell(None, json!({"title": "of no graph", "open": "/x"}), "upheap");
    tell(None, json!({"title": "of the reader", "open": "/g/Life"}), "browse");
    tell(life.to_str(), json!({"title": "Filed", "reveal": file}), "classify");

    let shown = wait_for("two notices", || {
        let folder = two.here.path(".local/state/typed-graph/notices");
        let files = fs::read_dir(folder).ok()?.flatten().map(|entry| entry.path());
        let mut files: Vec<_> = files
            .filter(|path| path.extension().is_some_and(|e| e == "json"))
            .collect();
        files.sort();
        (files.len() >= 2).then(|| {
            let read = |path: &PathBuf| fs::read_to_string(path).expect("read");
            files
                .iter()
                .map(|path| serde_json::from_str::<Value>(&read(path)).expect("JSON"))
                .collect::<Vec<_>>()
        })
    });
    // Whatever else would come has the time to.
    sleep(Duration::from_secs(1));
    let count = fs::read_dir(two.here.path(".local/state/typed-graph/notices"))
        .expect("read")
        .count();
    expect_eq!(count, 2);
    expect_eq!(
        shown[0],
        json!({"extension": "browse@home", "title": "of the reader", "open": "/g/Life"})
    );
    expect_eq!(
        shown[1],
        json!({"extension": "browse@home", "title": "Filed", "open": "/g/Life/People/Ann.md"})
    );
    // Only the one that brings them may say whose they are.
    let forged = json!({"title": "t", "from": "classify@home"}).to_string();
    let refused = two
        .here
        .run_with(&["notify"], &forged, &[("GROVE_EXTENSION", "telegram")]);
    expect_eq!(refused.refusal(), (Some(2), "invalid_notice".to_owned()));
}

#[gtest]
fn a_new_token_is_taken_up_without_a_restart() {
    let two = Two::new();
    let _browse = two.there.serve_on("browse", two.browse);
    two.join(&["--graph", "Life", "--page", "browse"]);
    let _remote = two.here.serve("remote");
    let port = wait_for("the page", || {
        let ports: Value = serde_json::from_str(&two.here.read(".local/state/typed-graph/remote/pages.json")).ok()?;
        ports["browse@home"].as_u64().and_then(|port| u16::try_from(port).ok())
    });
    let status = || http(port, "GET", "/api/graphs", "", "").status;
    wait_for("the page to answer", || (status() == 200).then_some(()));

    expect_eq!(two.there.run(&["share", "remove", "laptop"]).code, Some(0));
    expect_eq!(status(), 502);
    two.join(&["--graph", "Life", "--page", "browse"]);
    // It looks once a minute at how the extensions stand; a page that is refused has it look at once.
    wait_for("the new token", || (status() == 200).then_some(()));
}

#[gtest]
fn a_page_that_does_not_keep_to_the_graphs_given_is_not_shared() {
    let two = Two::new();
    let token = two.join(&["--graph", "Life", "--page", "browse"]);
    let url = r#"echo "http://127.0.0.1:1/all-of-Papers""#;
    two.there.extension("open", r#""page": true"#, url);

    let refused = two.there.run(&["share", "add", "phone", "--page", "open"]);
    expect_eq!(refused.code, Some(1));
    expect_that!(refused.err, contains_substring("can't be shared"));
    // Nor when the device has it all the same, as when the extension was another before.
    let devices = two.there.read(".local/state/typed-graph/devices.json");
    two.there.write(
        ".local/state/typed-graph/devices.json",
        &devices.replace("\"browse\"", "\"browse\", \"open\""),
    );
    let link = two.ask("POST", "/v1/pages/open/url", &token, "", r#"{"path": "/"}"#);
    expect_eq!(link.status, 403);
    let page = two.ask("GET", "/v1/pages/open/request", &token, "Grove-Path: /\r\n", "");
    expect_eq!(page.status, 403);
    for answer in [link.body, page.body] {
        expect_that!(answer, not(contains_substring("Papers")));
    }
}

#[gtest]
fn how_an_extension_stands_tells_nothing_of_a_graph_not_given() {
    let two = Two::new();
    let papers = two.there.path("Papers");
    let life = two.there.path("Life");
    let status = |graph: &Path| {
        let says = json!({"attention": 2, "line": "2 wait", "graph": graph});
        format!("echo '{says}'")
    };
    let shareable = r#""page": true, "shareable": true, "status": true"#;
    two.there.extension("ours", shareable, &status(&life));
    two.there.extension("theirs", shareable, &status(&papers));
    two.there.extension(
        "broken",
        shareable,
        &format!("echo '{} is locked' >&2; exit 1", papers.display()),
    );
    let pages = ["--page", "ours", "--page", "theirs", "--page", "broken"];
    let token = two.join(&[&["--graph", "Life"][..], &pages[..]].concat());

    let rows = two.ask("GET", "/v1/extensions?status=true", &token, "", "");
    expect_that!(rows.body, not(contains_substring("Papers")));
    let rows = rows.json();
    let of = |name: &str| {
        let rows = rows.as_array().expect("rows");
        rows.iter().find(|row| row["name"] == name).expect("listed")["status"].clone()
    };
    expect_eq!(of("ours"), json!({"attention": 2, "line": "2 wait"}));
    expect_eq!(of("theirs"), Value::Null);
    expect_eq!(of("broken"), json!({"problem": "it can't say how it stands there"}));

    // A configuration that can't be read isn't quoted.
    let config = two.there.read(".config/typed-graph/config.toml");
    two.there.write(
        ".config/typed-graph/config.toml",
        &format!("{config}[[graphs]]\nroot = ~/Hidden papers\n"),
    );
    for (method, path, body) in [
        ("POST", "/v1/pages/ours/url", r#"{"path": "/"}"#),
        ("GET", "/v1/extensions", ""),
        ("GET", "/v1/about", ""),
    ] {
        let failed = two.ask(method, path, &token, "", body);
        expect_eq!(failed.status, 502, "{path}");
        expect_that!(failed.body, not(contains_substring("Hidden")));
    }
}

#[gtest]
fn one_slow_extension_does_not_make_the_computer_one_that_cannot_be_reached() {
    let two = Two::new();
    two.there.extension(
        "slow",
        r#""status": true"#,
        "sleep 4.5; echo '{\"attention\": 0, \"line\": \"\"}'",
    );
    two.join(&["--graph", "Life", "--page", "browse"]);
    let _remote = two.here.serve("remote");

    let rows = two.here.run(&["extensions", "--status"]).json();
    let rows = rows.as_array().expect("rows");
    let browse = rows.iter().find(|row| row["name"] == "browse@home").expect("listed");
    expect_that!(browse["state"].as_str(), some(not(eq("unusable"))));
}

#[gtest]
fn a_device_that_is_taken_out_while_it_waits_gets_no_notice() {
    let two = Two::new();
    let token = two.join(&["--graph", "Life"]);
    let life = two.there.path("Life");
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| two.ask("GET", "/v1/notices?after=0", &token, "", ""));
        // It is let in before the device is taken out.
        sleep(Duration::from_secs(1));
        expect_eq!(two.there.run(&["share", "remove", "laptop"]).code, Some(0));
        let args = ["--graph", life.to_str().expect("UTF-8"), "notify"];
        let told = two
            .there
            .run_with(&args, r#"{"title": "Filed"}"#, &[("GROVE_EXTENSION", "classify")]);
        expect_eq!(told.code, Some(0));
        let answer = waiting.join().expect("an answer");
        expect_eq!(answer.status, 401);
        expect_that!(answer.body, not(contains_substring("Filed")));
    });
}

#[gtest]
fn a_capture_that_came_whole_is_made_though_the_connection_breaks() {
    let two = Two::new();
    let token = two.join(&["--graph", "Life"]);
    let mut tar = tar::Builder::new(Vec::new());
    let mut add = |name: &str, text: &str| {
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o600);
        header.set_size(text.len() as u64);
        tar.append_data(&mut header, name, text.as_bytes()).expect("packed");
    };
    add(api::CAPTURE_REQUEST, r#"{"graph": "Life", "options": {}}"#);
    for number in 0..3000 {
        add(&format!("{}/Trip/{number}.txt", api::CAPTURE_ITEM), "text");
    }
    add(api::CAPTURE_END, "");
    let packed = tar.into_inner().expect("packed");

    let mut stream = TcpStream::connect(("127.0.0.1", two.port)).expect("connected");
    let head = format!(
        "POST /v1/capture HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n",
        packed.len()
    );
    stream.write_all(head.as_bytes()).expect("sent");
    stream.write_all(&packed).expect("sent");
    let life = two.there.path("Life");
    let running = format!("{} capture", life.display());
    let is_running = || {
        let found = Command::new("pgrep").args(["-f", &running]).output().expect("pgrep");
        found.status.success()
    };
    wait_for("grove capture", || is_running().then_some(()));
    drop(stream);
    wait_for("its end", || (!is_running()).then_some(()));

    let count = fs::read_dir(two.there.path("Life/Inbox/Trip")).map_or(0, Iterator::count);
    expect_eq!(count, 3000);
}

/// Makes the file a program that can be run. A process of its own writes a copy in its place: a file this process has
/// open for writing is also open in what other tests start meanwhile, and Linux runs no file that is.
fn make_executable(path: &std::path::Path) {
    let done = std::process::Command::new("/bin/sh")
        .args([
            "-c",
            "cp \"$0\" \"$0.new\" && chmod 755 \"$0.new\" && mv \"$0.new\" \"$0\"",
        ])
        .arg(path)
        .status();
    assert!(done.expect("sh runs").success(), "a program");
}
