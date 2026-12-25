//! A graph, a configuration and an agent to run `grove-classify` with.

// Each test file uses a part of it.
#![allow(dead_code)]

use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};
use tempfile::TempDir;

/// A graph with a capture in its inbox, and a home folder whose configuration names the agent.
pub struct Setup {
    pub dir: TempDir,
}

pub struct Output {
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

/// As `security`, the Keychain's program, with an item in a file: its name is `<service>.<account>`.
const SECURITY: &str = r#"#!/bin/sh
if [ "$1" = -i ]; then read -r command; set -- $command
  printf %s "$8" | xxd -r -p > "$HOME/$4.$6"; exit; fi
[ -e "$HOME/$3.$5" ] || exit 44
[ "$6" = -w ] && cat "$HOME/$3.$5" && echo; exit 0"#;

/// A port that nothing listens on, and that no other test here gets. Below those the system gives to outgoing
/// connections, or one of them could take it before the server does.
pub fn free_port() -> u16 {
    static START: LazyLock<u64> = LazyLock::new(|| RandomState::new().build_hasher().finish() % 20_000);
    static TAKEN: AtomicU64 = AtomicU64::new(0);
    loop {
        let next = (*START + TAKEN.fetch_add(1, Ordering::Relaxed)) % 20_000;
        let port = 10_000 + next as u16;
        // Asked by connecting: a listener opened here could be inherited by a program another test starts just then,
        // and would hold the port.
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
            return port;
        }
    }
}

impl Setup {
    /// `agent` is the body of the script, run by `sh` in the capture's folder.
    pub fn new(agent: &str) -> Setup {
        let setup = Setup {
            dir: tempfile::tempdir().expect("a temporary folder"),
        };
        setup.write("graph/graph.toml", "format = \"0.1\"\n");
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
        setup.program("agent.sh", &format!("#!/bin/sh\n{agent}\n"));
        setup.program("security", SECURITY);
        let script = setup.path("agent.sh");
        setup.configure(&format!("[classify]\nagent = [{script:?}, \"{{schema}}\"]\n"));
        setup
    }

    /// An agent that gives this answer.
    pub fn answering(answer: &Value) -> Setup {
        Setup::new(&format!("cat <<'END'\n{answer}\nEND"))
    }

    pub fn path(&self, path: &str) -> PathBuf {
        self.dir.path().join(path)
    }

    pub fn write(&self, path: &str, content: &str) {
        let path = self.path(path);
        fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
        fs::write(path, content).expect("a file");
    }

    /// Writes a script that can be run.
    pub fn program(&self, path: &str, content: &str) {
        self.write(path, content);
        make_executable(&self.path(path));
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
        let output = Command::new(env!("CARGO_BIN_EXE_grove-classify"))
            .args(args)
            .env("HOME", self.path("home"))
            .env("GROVE_ROOT", self.path("graph"))
            .env("GROVE_BIN", grove())
            .env("GROVE_SECURITY", self.path("security"))
            .envs(environment.iter().copied())
            .env("SEEN", self.dir.path())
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
    let grove = Path::new(env!("CARGO_BIN_EXE_grove-classify")).with_file_name("grove");
    assert!(grove.exists(), "build grove first: cargo build -p grove");
    grove
}

/// The usual answer with some of it changed.
pub fn with(changes: &[(&str, Value)]) -> Value {
    let mut answer = answer();
    for (key, value) in changes {
        answer[*key] = value.clone();
    }
    answer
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
