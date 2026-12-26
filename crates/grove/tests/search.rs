//! `grove search` over what files hold, and by meaning, with a small server in the place of Ollama.

use googletest::prelude::*;
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};
use tempfile::TempDir;

mod common;

/// Stopped when dropped, so a failing test leaves nothing running.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = Command::new("kill").arg(self.0.id().to_string()).status();
        let _ = self.0.wait();
    }
}

struct Home {
    folder: TempDir,
    /// Where Ollama is looked for. Nobody listens at 1.
    port: u16,
}

/// The paths found, each with a `~` when only by its meaning; the exit code; and what was said beside.
type Answer = (Vec<String>, Option<i32>, String);

impl Home {
    fn new(port: u16, search: &str) -> Home {
        let home = Home {
            folder: TempDir::new().expect("a temp dir"),
            port,
        };
        home.write("notes/graph.toml", "format = \"0.1\"\n");
        home.write("notes/Pancakes.md", "Flour and milk.\n");
        home.write(
            "notes/Mail/ticket.eml",
            "Subject: Trip\n\nThe train to Vienna leaves at nine.\n",
        );
        home.write(
            ".config/typed-graph/config.toml",
            &format!("[[graphs]]\nroot = \"~/notes\"\nextensions = [\"probe\"]\n{search}"),
        );
        home.write(
            "bin/grove-probe",
            "#!/bin/sh\nif [ \"$1\" = --describe ]; then echo '{\"api\": 1, \"title\": \"P\", \"about\": \"x\", \"scope\": \"graph\"}'; fi\n",
        );
        common::make_executable(&home.path("bin/grove-probe"));
        home
    }

    fn path(&self, path: &str) -> PathBuf {
        self.folder.path().join(path)
    }

    fn write(&self, path: &str, content: &str) {
        let path = self.path(path);
        fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
        fs::write(path, content).expect("a file");
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(grove_testing::program("grove"));
        let path = std::env::var("PATH").unwrap_or_default();
        command
            .args(args)
            .env("HOME", self.folder.path())
            .env("PATH", format!("{}:{path}", self.path("bin").display()))
            .env("GROVE_OLLAMA_PORT", self.port.to_string())
            .env_remove("GROVE_EXTENSION")
            .stdin(Stdio::null());
        command
    }

    fn search(&self, args: &[&str]) -> Answer {
        let args = [&["--graph", "notes", "search"], args].concat();
        let output = self.command(&args).output().expect("grove runs");
        let found: Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
        let paths = found.as_array().into_iter().flatten().map(|record| {
            let mark = if record["foundBy"] == "meaning" { "~" } else { "" };
            format!("{mark}{}", record["path"].as_str().unwrap_or_default())
        });
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        (paths.collect(), output.status.code(), said)
    }

    fn paths(&self, args: &[&str]) -> Vec<String> {
        self.search(args).0
    }

    fn serve(&self) -> Running {
        let mut serve = self.command(&["serve"]);
        let running = Running(serve.stdout(Stdio::null()).spawn().expect("grove runs"));
        wait(|| self.path(".local/state/typed-graph/ask.sock").exists());
        running
    }

    /// The files that are kept of what was read, below the folder of the one graph.
    fn kept(&self, kind: &str) -> Vec<PathBuf> {
        let mut found = Vec::new();
        list(&self.path(".local/state/typed-graph/search"), &mut found);
        found.retain(|path| path.to_string_lossy().contains(kind));
        found
    }
}

fn list(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.path().is_dir() {
            list(&entry.path(), found);
        } else {
            found.push(entry.path());
        }
    }
}

fn wait(is_so: impl Fn() -> bool) {
    let start = Instant::now();
    while !is_so() {
        assert!(start.elapsed() < Duration::from_secs(30), "it never came to that");
        sleep(Duration::from_millis(50));
    }
}

/// A server that has every model, and for which a text means one of three things.
struct Ollama {
    port: u16,
    /// The texts it was given.
    given: Arc<Mutex<Vec<String>>>,
}

fn vector(text: &str) -> [f32; 3] {
    let text = text.to_lowercase();
    let is_about = |words: &[&str]| f32::from(u8::from(words.iter().any(|word| text.contains(word))));
    [
        is_about(&["breakfast", "pancakes", "milk"]),
        is_about(&["vienna", "railway"]),
        0.1,
    ]
}

impl Ollama {
    /// `shown` is what it says of its model.
    fn new(shown: &Value) -> Ollama {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let port = listener.local_addr().expect("an address").port();
        let given = Arc::new(Mutex::new(Vec::new()));
        let (log, shown) = (Arc::clone(&given), shown.clone());
        // It ends with the test's process.
        spawn(move || {
            for stream in listener.incoming().map_while(std::result::Result::ok) {
                let (call, asked) = receive(&stream);
                let texts: Vec<&str> = asked["input"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                log.lock()
                    .expect("a lock")
                    .extend(texts.iter().map(|text| (*text).to_owned()));
                let vectors: Vec<_> = texts.iter().map(|text| vector(text)).collect();
                let reply = if call == "/api/show" {
                    shown.clone()
                } else {
                    json!({"embeddings": vectors})
                };
                send(&stream, &reply.to_string());
            }
        });
        Ollama { port, given }
    }

    fn given(&self) -> usize {
        self.given.lock().expect("a lock").len()
    }
}

fn receive(stream: &TcpStream) -> (String, Value) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).expect("a request line");
    let call = line.split(' ').nth(1).unwrap_or_default().to_owned();
    let mut length = 0;
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).expect("a header");
        if header.trim().is_empty() {
            break;
        }
        if let Some(value) = header.to_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().expect("a length");
        }
    }
    let mut asked = vec![0; length];
    reader.read_exact(&mut asked).expect("a body");
    (call, serde_json::from_slice(&asked).expect("JSON"))
}

fn send(mut stream: &TcpStream, body: &str) {
    let head = format!(
        "HTTP/1.1 200 X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    // Whoever asked may have gone.
    let _ = stream.write_all(format!("{head}{body}").as_bytes());
}

const MODEL: &str = "\n[search]\nmodel = \"embeddinggemma\"\n";

#[gtest]
fn a_document_is_found_by_what_it_holds_with_and_without_the_service() {
    let home = Home::new(1, "");
    expect_eq!(
        home.search(&["vienna"]),
        (vec!["Mail/ticket".to_owned()], Some(0), String::new())
    );
    let kept = home.kept("texts");
    expect_eq!(kept.len(), 1);
    let mode = |path: &Path| fs::metadata(path).expect("there").permissions().mode() & 0o777;
    expect_eq!(mode(&kept[0]), 0o600);
    expect_eq!(mode(kept[0].parent().expect("a folder")), 0o700);

    let _service = home.serve();

    expect_eq!(home.paths(&["vienna"]), ["Mail/ticket"]);
    // What was just written is found at once.
    home.write(
        "notes/Mail/ticket.eml",
        "Subject: Trip\n\nThe train to Prague leaves at nine.\n",
    );
    home.write("notes/broken.pdf", "%PDF nonsense");
    expect_eq!(home.paths(&["prague"]), ["Mail/ticket"]);
    expect_eq!(home.paths(&["vienna"]), [""; 0]);
    // And what isn't there any more isn't kept.
    fs::remove_file(home.path("notes/Mail/ticket.eml")).expect("removed");
    wait(|| home.kept("texts").len() == 1);
    expect_eq!(home.paths(&["prague"]), [""; 0]);
}

#[gtest]
fn what_is_kept_of_a_graph_goes_when_the_configuration_no_longer_has_it() {
    let home = Home::new(1, "");
    home.write("other/graph.toml", "format = \"0.1\"\n");
    home.write("other/page.html", "<p>Something</p>");
    let other = home.path("other");
    let found = home
        .command(&["--graph", &other.to_string_lossy(), "search", "something"])
        .output();
    expect_that!(
        String::from_utf8_lossy(&found.expect("grove runs").stdout),
        contains_substring("page")
    );
    home.paths(&["vienna"]);
    expect_eq!(home.kept("texts").len(), 2);

    let _service = home.serve();

    wait(|| home.kept("texts").len() == 1);
    expect_eq!(home.paths(&["vienna"]), ["Mail/ticket"]);
}

#[gtest]
fn what_means_the_same_is_found_beside_what_has_the_words() {
    let ollama = Ollama::new(&json!({}));
    let home = Home::new(ollama.port, MODEL);
    let _service = home.serve();
    let is_read = || home.search(&["zzz"]).2.is_empty();
    wait(is_read);

    expect_eq!(home.paths(&["breakfast"]), ["~Pancakes"]);
    expect_eq!(home.paths(&["railway"]), ["~Mail/ticket"]);
    expect_eq!(home.paths(&["milk"]), ["Pancakes"]);
    expect_eq!(home.paths(&["breakfast", "--by", "words"]), [""; 0]);
    expect_eq!(home.paths(&["milk", "--by", "meaning"]), ["~Pancakes"]);
    expect_eq!(home.paths(&["breakfast", "--scope", "Mail"]), [""; 0]);

    // Only what is new is given to the model.
    let before = ollama.given();
    home.write("notes/New.md", "Another railway, which wasn't here.\n");
    home.paths(&["railway"]);
    wait(is_read);
    expect_eq!(home.paths(&["railway"]).len(), 2);
    let given = ollama.given.lock().expect("a lock");
    let passages = given[before..].iter().filter(|text| text.starts_with("title: "));
    expect_that!(passages.collect::<Vec<_>>(), each(contains_substring("New")));
}

#[gtest]
fn without_a_model_meaning_is_refused_and_words_still_find() {
    let home = Home::new(1, "");
    let (paths, code, said) = home.search(&["milk", "--by", "meaning"]);
    expect_eq!((paths.len(), code), (0, Some(3)));
    expect_that!(said, contains_substring("no_meaning_index"));
    expect_that!(said, contains_substring("ollama pull embeddinggemma"));

    // Named, but Ollama doesn't run.
    let home = Home::new(1, MODEL);
    let (paths, code, said) = home.search(&["milk"]);
    expect_eq!((paths, code), (vec!["Pancakes".to_owned()], Some(0)));
    expect_that!(said, contains_substring("searched by words only"));
}

#[gtest]
fn a_model_that_runs_on_a_server_is_given_nothing() {
    let ollama = Ollama::new(&json!({"remote_host": "https://example.com"}));
    let home = Home::new(ollama.port, MODEL);
    let _service = home.serve();

    let (paths, _, said) = home.search(&["milk"]);
    let asked = home.search(&["milk", "--by", "meaning"]);

    expect_eq!(paths, ["Pancakes"]);
    expect_that!(said, contains_substring("runs on a server"));
    expect_eq!(asked.1, Some(3));
    expect_eq!(ollama.given(), 0);
}
