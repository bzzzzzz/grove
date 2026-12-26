//! `grove notify`: the file a notice is, and what isn't one.

use googletest::prelude::*;
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};
use tempfile::TempDir;

struct Home(TempDir);

impl Home {
    fn new() -> Home {
        Home(TempDir::new().expect("a temp dir"))
    }

    fn folder(&self) -> PathBuf {
        self.0.path().join(".local/state/typed-graph/notices")
    }

    fn configure(&self, config: &str) {
        let folder = self.0.path().join(".config/typed-graph");
        fs::create_dir_all(&folder).expect("a folder");
        fs::write(folder.join("config.toml"), config).expect("a file");
    }

    /// The exit code and what it printed, on both outputs.
    fn notify(&self, chain: Option<&str>, input: &str) -> (Option<i32>, String) {
        let mut command = Command::new(grove_testing::program("grove"));
        command
            .arg("notify")
            .env("HOME", self.0.path())
            .env_remove("GROVE_EXTENSION")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(chain) = chain {
            command.env("GROVE_EXTENSION", chain);
        }
        let mut child = command.spawn().expect("grove runs");
        // It may refuse without reading it.
        let _ = child.stdin.take().expect("piped").write_all(input.as_bytes());
        let output = child.wait_with_output().expect("grove ends");
        let said = [output.stdout, output.stderr].concat();
        (output.status.code(), String::from_utf8_lossy(&said).into_owned())
    }

    fn files(&self) -> Vec<PathBuf> {
        let entries = fs::read_dir(self.folder()).into_iter().flatten().flatten();
        let mut files: Vec<_> = entries.map(|entry| entry.path()).collect();
        files.sort();
        files
    }

    fn left(&self) -> Vec<Value> {
        let read = |file: PathBuf| serde_json::from_slice(&fs::read(file).expect("a file")).expect("JSON");
        self.files().into_iter().map(read).collect()
    }
}

#[gtest]
fn a_notice_is_a_file_that_only_the_person_can_read() {
    let home = Home::new();

    let said = home.notify(
        Some("telegram,upheap"),
        r#"{"title": "Call\nthe bank ", "body": "A question", "open": "/i/a b?x=1#c", "key": "UP-1"}"#,
    );

    expect_eq!(said, (Some(0), String::new()));
    expect_eq!(
        home.left(),
        [json!({
            "extension": "upheap", "title": "Call the bank", "body": "A question", "open": "/i/a%20b?x=1#c", "key": "UP-1"
        })]
    );
    let mode = |path: PathBuf| fs::metadata(path).expect("it is there").permissions().mode() & 0o777;
    expect_eq!(mode(home.folder()), 0o700);
    expect_eq!(home.files().into_iter().map(mode).collect::<Vec<_>>(), [0o600]);
}

#[gtest]
fn what_is_no_notice_is_refused_without_repeating_it() {
    let home = Home::new();
    let refused = [
        "secret",
        r#"{"title": "a", "secret": 1}"#,
        r#"{"title": " \n"}"#,
        r#"{"title": "a", "open": "secret"}"#,
        r#"{"title": "a", "open": "//secret"}"#,
        r#"{"title": "a", "open": "/\\secret"}"#,
        r#"{"title": "a", "open": "/secret\n"}"#,
        r#"{"title": "a", "reveal": "secret"}"#,
        r#"{"title": "a", "reveal": "/secret", "open": "/secret"}"#,
    ];
    for input in refused {
        let (code, said) = home.notify(Some("upheap"), input);
        expect_eq!(code, Some(2), "{input}");
        expect_that!(said, contains_substring("invalid_notice"));
        expect_that!(said, not(contains_substring("secret")));
    }

    let (code, said) = home.notify(None, r#"{"title": "a"}"#);
    expect_eq!(code, Some(3));
    expect_that!(said, contains_substring("not_an_extension"));
    expect_eq!(home.files(), Vec::<PathBuf>::new());
}

#[gtest]
fn long_texts_are_cut_and_a_target_too_long_is_left_out() {
    let home = Home::new();
    let notice = json!({"title": "ä".repeat(300), "body": "b".repeat(600), "open": format!("/{}", "o".repeat(5000))});

    let (code, _) = home.notify(Some("upheap"), &notice.to_string());

    expect_eq!(code, Some(0));
    let title = format!("{}…", "ä".repeat(199));
    let body = format!("{}…", "b".repeat(499));
    expect_eq!(
        home.left(),
        [json!({"extension": "upheap", "title": title, "body": body})]
    );
}

#[gtest]
fn a_muted_extension_leaves_nothing() {
    let home = Home::new();
    home.configure("[notices]\nmuted = [\"upheap\"]\n");

    let muted = home.notify(Some("upheap"), r#"{"title": "a"}"#);
    let other = home.notify(Some("upheap,classify"), r#"{"title": "b"}"#);

    expect_eq!((muted.0, other.0), (Some(0), Some(0)));
    expect_eq!(home.left(), [json!({"extension": "classify", "title": "b"})]);
}

#[gtest]
fn old_notices_go_and_the_oldest_of_too_many() {
    let home = Home::new();
    let notify = |title: &str| home.notify(Some("upheap"), &json!({ "title": title }).to_string());
    notify("old");
    let file = fs::File::options()
        .write(true)
        .open(&home.files()[0])
        .expect("the file");
    file.set_modified(SystemTime::now() - Duration::from_secs(25 * 3600))
        .expect("a time");
    for number in 0..150 {
        fs::write(home.folder().join(format!("00{number:03}.json")), "{}").expect("a file");
    }

    notify("new");

    let files = home.files();
    expect_eq!(files.len(), 100);
    expect_that!(files[0].to_string_lossy(), ends_with("00051.json"));
    expect_eq!(
        home.left().last(),
        Some(&json!({"extension": "upheap", "title": "new"}))
    );
}
