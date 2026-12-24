//! `grove telegram serve` against a Telegram that is a thread on localhost, and a graph made by `grove init`.

use googletest::prelude::*;
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

const OWNER: i64 = 7;

/// A Telegram that gives the updates, those from `offset` on as the real one does, and keeps what it was asked: the
/// method and the body of each call. A file is its id as text, except `big`, which a bot can't get. A sent message is
/// numbered from 1000. The `later` updates, the presses of buttons, come only once a message with buttons was sent.
struct Telegram {
    url: String,
    calls: Arc<Mutex<Vec<(String, Value)>>>,
}

impl Telegram {
    fn new(updates: Value) -> Telegram {
        Telegram::with_presses(updates, json!([]))
    }

    fn with_presses(updates: Value, later: Value) -> Telegram {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let url = format!("http://{}", listener.local_addr().expect("an address"));
        let calls = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&calls);
        let mut sent = 999;
        let mut buttons_seen = false;
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.expect("a connection");
                let mut reader = BufReader::new(stream.try_clone().expect("a stream"));
                let mut line = String::new();
                reader.read_line(&mut line).expect("a request line");
                let mut length = 0;
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).expect("a header");
                    if header.trim().is_empty() {
                        break;
                    }
                    if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().expect("a length");
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).expect("a body");
                if let Some(path) = line.strip_prefix("GET /file/bot123:secret/files/") {
                    let id = path.trim_end_matches(" HTTP/1.1\r\n");
                    kept.lock().expect("a lock").push(("download".to_owned(), json!(id)));
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\nfile {id}",
                        id.len() + 5
                    )
                    .expect("a file");
                    continue;
                }
                let method = line
                    .split('/')
                    .nth(2)
                    .unwrap_or_default()
                    .trim_end_matches(" HTTP")
                    .to_owned();
                let body: Value = serde_json::from_slice(&body).expect("JSON");
                let mut ok = true;
                let result = match method.as_str() {
                    "getUpdates" => {
                        let from = body["offset"].as_i64().unwrap_or(0);
                        let later = if buttons_seen { later.clone() } else { json!([]) };
                        let all: Vec<Value> = updates
                            .as_array()
                            .expect("a list")
                            .iter()
                            .chain(later.as_array().expect("a list"))
                            .filter(|update| update["update_id"].as_i64().expect("an id") >= from)
                            .cloned()
                            .collect();
                        if all.is_empty() {
                            sleep(Duration::from_millis(50));
                        }
                        json!(all)
                    }
                    "getFile" if body["file_id"] == "big" => {
                        ok = false;
                        json!(null)
                    }
                    "getFile" => json!({"file_path": format!("files/{}", body["file_id"].as_str().expect("an id"))}),
                    "sendMessage" => {
                        sent += 1;
                        buttons_seen |= body.get("reply_markup").is_some();
                        json!({"message_id": sent, "date": 0, "chat": {"id": OWNER, "type": "private"}})
                    }
                    _ => json!(true),
                };
                kept.lock().expect("a lock").push((method, body));
                let answer = if ok {
                    json!({"ok": true, "result": result})
                } else {
                    json!({"ok": false, "description": "Bad Request: file is too big"})
                }
                .to_string();
                write!(
                    stream,
                    "HTTP/1.1 {} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                    if ok { 200 } else { 400 },
                    answer.len()
                )
                .expect("an answer");
            }
        });
        Telegram { url, calls }
    }

    fn calls(&self, method: &str) -> Vec<Value> {
        let calls = self.calls.lock().expect("a lock");
        calls
            .iter()
            .filter(|(called, _)| called == method)
            .map(|(_, body)| body.clone())
            .collect()
    }
}

fn message(id: i64, from: i64, chat: &str, extra: Value) -> Value {
    let mut message =
        json!({"message_id": id, "from": {"id": from, "first_name": "Ann"}, "chat": {"id": from, "type": chat}});
    message
        .as_object_mut()
        .expect("an object")
        .extend(extra.as_object().expect("an object").clone());
    json!({"update_id": 100 + id, "message": message})
}

fn press_on(message: i64, id: i64, from: i64, data: &str) -> Value {
    json!({"update_id": id, "callback_query": {
        "id": format!("q{id}"), "from": {"id": from, "first_name": "Ann"}, "data": data,
        "message": {"message_id": message, "chat": {"id": from, "type": "private"}},
    }})
}

fn press(id: i64, from: i64, data: &str) -> Value {
    press_on(1001, id, from, data)
}

fn grove() -> PathBuf {
    let grove = Path::new(env!("CARGO_BIN_EXE_grove-telegram")).with_file_name("grove");
    assert!(grove.exists(), "build grove first: cargo build -p grove");
    grove
}

fn serve(home: &Path, telegram: &Telegram) -> Child {
    serve_with(home, telegram, &grove())
}

fn serve_with(home: &Path, telegram: &Telegram, grove: &Path) -> Child {
    Command::new(env!("CARGO_BIN_EXE_grove-telegram"))
        .arg("serve")
        .env("HOME", home)
        .env("GROVE_BIN", grove)
        .env("GROVE_TELEGRAM_API", &telegram.url)
        .env("GROVE_TELEGRAM_TOKEN", "123:secret")
        .stdout(Stdio::piped())
        .spawn()
        .expect("the bot runs")
}

/// A graph named Life in a new home, with the bot's configuration. Its inbox's records can hold a description.
fn home_with_graph() -> (tempfile::TempDir, PathBuf) {
    let home = tempfile::tempdir().expect("a temp dir");
    let graph = home.path().join("Life");
    fs::create_dir_all(&graph).expect("a folder");
    let init = Command::new(grove())
        .arg("init")
        .arg(&graph)
        .output()
        .expect("grove runs");
    assert!(init.status.success(), "{}", String::from_utf8_lossy(&init.stderr));
    fs::write(
        graph.join(".tree.toml"),
        "[fields]\ndescription = { kind = \"text\" }\n",
    )
    .expect("a schema");
    fs::create_dir_all(home.path().join(".config/typed-graph")).expect("a folder");
    fs::write(
        home.path().join(".config/typed-graph/config.toml"),
        format!("[telegram]\nowner = {OWNER}\ngraphs = [\"~/Life\"]\n"),
    )
    .expect("a configuration");
    (home, graph)
}

/// Runs the bot until it has confirmed update `last`, and returns what it printed.
fn run_until_confirmed(home: &Path, telegram: &Telegram, last: i64) -> String {
    let mut bot = serve(home, telegram);
    let start = Instant::now();
    // The poll after the last message is the one that confirms it.
    while !telegram
        .calls("getUpdates")
        .iter()
        .any(|body| body["offset"] == json!(last + 1))
        && start.elapsed() < Duration::from_secs(20)
    {
        sleep(Duration::from_millis(50));
    }
    bot.kill().expect("it runs");
    let mut said = String::new();
    bot.stdout
        .take()
        .expect("piped")
        .read_to_string(&mut said)
        .expect("output");
    bot.wait().expect("it ends");
    said
}

fn sent(telegram: &Telegram) -> Vec<(Value, Value)> {
    telegram
        .calls("sendMessage")
        .into_iter()
        .map(|body| (body["text"].clone(), body["reply_parameters"]["message_id"].clone()))
        .collect()
}

/// What is in the inbox: each file's name and content, and the sidecar's text as its description.
fn inbox(graph: &Path) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = fs::read_dir(graph.join("Inbox"))
        .into_iter()
        .flatten()
        .map(|entry| {
            let path = entry.expect("an entry").path();
            (
                path.file_name().expect("a name").to_string_lossy().into_owned(),
                fs::read_to_string(path).expect("a file"),
            )
        })
        .collect();
    found.sort();
    found
}

#[gtest]
fn the_owners_text_is_in_the_inbox_and_answered_and_a_strangers_is_not() {
    let (home, graph) = home_with_graph();
    let telegram = Telegram::new(json!([
        message(1, OWNER, "private", json!({"text": "buy waxed thread"})),
        message(2, 8, "private", json!({"text": "a stranger's secret"})),
        message(3, OWNER, "private", json!({"sticker": {"file_id": "x"}})),
        message(4, OWNER, "group", json!({"text": "in a group"})),
        message(5, OWNER, "private", json!({"text": "/start"})),
    ]));

    let said = run_until_confirmed(home.path(), &telegram, 105);

    expect_eq!(
        sent(&telegram),
        [
            (json!("In Life's inbox"), json!(1)),
            (json!("Not saved: this kind of message isn't taken"), json!(3)),
            (
                json!("This bot saves what you send to Life. Send /review to go over what was filed."),
                json!(5)
            ),
        ]
    );
    let inbox = inbox(&graph);
    expect_that!(inbox.len(), eq(1));
    expect_that!(inbox[0].1, contains_substring("buy waxed thread"));
    expect_that!(said, not(contains_substring("secret")));
    expect_that!(said, not(contains_substring("waxed")));
    expect_that!(said, contains_substring("captured a text"));
}

#[gtest]
fn a_photo_with_a_caption_lands_with_the_caption_as_its_note() {
    let (home, graph) = home_with_graph();
    let telegram = Telegram::new(json!([
        message(
            1,
            OWNER,
            "private",
            json!({"date": 1_797_776_550, "caption": "for the fencing mask", "photo": [{"file_id": "small"}, {"file_id": "large"}]})
        ),
        message(2, 8, "private", json!({"photo": [{"file_id": "stranger"}]})),
        message(
            3,
            OWNER,
            "private",
            json!({"document": {"file_id": "doc", "file_name": "../../Bill.pdf"}})
        ),
    ]));

    let said = run_until_confirmed(home.path(), &telegram, 103);

    expect_eq!(telegram.calls("download"), [json!("large"), json!("doc")]);
    expect_eq!(
        sent(&telegram),
        [
            (json!("In Life's inbox"), json!(1)),
            (json!("In Life's inbox"), json!(3)),
        ]
    );
    let inbox = inbox(&graph);
    let names: Vec<&str> = inbox.iter().map(|(name, _)| name.as_str()).collect();
    expect_that!(names.len(), eq(3));
    expect_that!(names.iter().filter(|name| name.starts_with("Photo ")).count(), eq(2));
    expect_that!(names, contains(eq(&"Bill.pdf")));
    let sidecar = inbox
        .iter()
        .find(|(name, _)| name.starts_with("Photo ") && name.ends_with(".toml"));
    expect_that!(
        sidecar.map(|(_, text)| text.as_str()),
        some(contains_substring("for the fencing mask"))
    );
    let photo = inbox.iter().find(|(name, _)| name.ends_with(".jpg"));
    expect_that!(photo.map(|(_, text)| text.as_str()), some(eq("file large")));
    expect_that!(said, contains_substring("captured a photo"));
    expect_that!(said, contains_substring("captured a file"));
    expect_that!(said, not(contains_substring("fencing")));
    expect_that!(said, not(contains_substring("Bill")));
}

#[gtest]
fn the_items_of_an_album_each_get_the_caption_and_their_own_answer() {
    let (home, graph) = home_with_graph();
    let item = |id: i64, file: &str, extra: Value| {
        let mut extra = extra;
        extra["media_group_id"] = json!("g1");
        extra["photo"] = json!([{"file_id": file}]);
        message(id, OWNER, "private", extra)
    };
    let telegram = Telegram::new(json!([
        item(1, "one", json!({"caption": "for the mask"})),
        item(2, "two", json!({})),
    ]));

    run_until_confirmed(home.path(), &telegram, 102);

    expect_eq!(
        sent(&telegram),
        [
            (json!("In Life's inbox"), json!(1)),
            (json!("In Life's inbox"), json!(2)),
        ]
    );
    let sidecars: Vec<String> = inbox(&graph)
        .into_iter()
        .filter(|(name, _)| name.ends_with(".toml"))
        .map(|(_, text)| text)
        .collect();
    expect_eq!(
        sidecars,
        ["description = \"for the mask\"\n", "description = \"for the mask\"\n"]
    );
}

#[gtest]
fn a_too_big_file_a_voice_message_and_a_sticker_are_refused_and_nothing_is_saved() {
    let (home, graph) = home_with_graph();
    let telegram = Telegram::new(json!([
        message(
            1,
            OWNER,
            "private",
            json!({"video": {"file_id": "v", "file_size": 30 * 1024 * 1024}})
        ),
        message(2, OWNER, "private", json!({"document": {"file_id": "big"}})),
        message(3, OWNER, "private", json!({"voice": {"file_id": "x"}})),
        message(4, OWNER, "private", json!({"sticker": {"file_id": "x"}})),
    ]));

    let said = run_until_confirmed(home.path(), &telegram, 104);

    let too_big = "Not saved: a bot can fetch files of up to 20 MB. Send it from the Mac.";
    expect_eq!(
        sent(&telegram),
        [
            (json!(too_big), json!(1)),
            (json!(too_big), json!(2)),
            (json!("Not saved: voice messages aren't taken yet"), json!(3)),
            (json!("Not saved: this kind of message isn't taken"), json!(4)),
        ]
    );
    expect_eq!(telegram.calls("getFile").len(), 1);
    expect_eq!(inbox(&graph), []);
    expect_that!(said, contains_substring("not saved: too big"));
    expect_that!(said, contains_substring("not saved: voice"));
}

#[gtest]
fn album_items_with_their_own_captions_keep_them_and_a_bare_one_takes_the_albums() {
    let (home, graph) = home_with_graph();
    let item = |id: i64, file: &str, extra: Value| {
        let mut extra = extra;
        extra["media_group_id"] = json!("g1");
        extra["photo"] = json!([{"file_id": file}]);
        message(id, OWNER, "private", extra)
    };
    let telegram = Telegram::new(json!([
        item(1, "one", json!({"caption": "front"})),
        item(2, "two", json!({"caption": "back"})),
        item(3, "three", json!({})),
    ]));

    run_until_confirmed(home.path(), &telegram, 103);

    let mut sidecars: Vec<String> = inbox(&graph)
        .into_iter()
        .filter(|(name, _)| name.ends_with(".toml"))
        .map(|(_, text)| text)
        .collect();
    sidecars.sort();
    expect_eq!(
        sidecars,
        [
            "description = \"back\"\n",
            "description = \"front\"\n",
            "description = \"front\"\n"
        ]
    );
}

#[gtest]
fn a_capture_filed_by_the_classifier_gets_a_notice_that_answers_its_message() {
    let (home, graph) = home_with_graph();
    fs::create_dir_all(graph.join("Crafts")).expect("a folder");
    let telegram = Telegram::new(json!([message(
        1,
        OWNER,
        "private",
        json!({"text": "buy waxed thread"})
    )]));
    let mut bot = serve(home.path(), &telegram);
    let wait_for = |count: usize| {
        let start = Instant::now();
        while sent(&telegram).len() < count && start.elapsed() < Duration::from_secs(30) {
            sleep(Duration::from_millis(50));
        }
    };

    wait_for(1);
    // Filed as the classifier files it: a move, which leaves the inbox's place as an alias.
    let mut apply = Command::new(grove())
        .arg("--graph")
        .arg(&graph)
        .arg("apply")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .expect("grove runs");
    apply
        .stdin
        .take()
        .expect("piped")
        .write_all(
            json!([{"move": {"path": "Inbox/buy waxed thread"}, "to": {"path": "Crafts"}}])
                .to_string()
                .as_bytes(),
        )
        .expect("edits");
    assert!(apply.wait().expect("it ends").success());
    wait_for(2);
    bot.kill().expect("it runs");
    let mut said = String::new();
    bot.stdout
        .take()
        .expect("piped")
        .read_to_string(&mut said)
        .expect("output");
    bot.wait().expect("it ends");

    expect_eq!(
        sent(&telegram),
        [
            (json!("In Life's inbox"), json!(1)),
            (json!("Filed in Life: Crafts/buy waxed thread"), json!(1)),
        ]
    );
    expect_that!(said, contains_substring("told where a capture went"));
    expect_that!(said, not(contains_substring("waxed")));
}

/// A stand-in for `grove` that answers `classify list` with `list`, `classify accept` and `back` with `step`, a shell
/// command, and keeps the arguments of each classify call in `calls`. Anything else is the real `grove`.
fn fake_grove(dir: &Path, list: &Value, step: &str) -> (PathBuf, PathBuf) {
    let calls = dir.join("classify-calls");
    fs::write(dir.join("list.json"), list.to_string()).expect("a list");
    let script = dir.join("grove");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\ncase \"$3\" in\nclassify)\n  echo \"$*\" >> '{calls}'\n  case \"$4\" in\n    list) cat '{list}' ;;\n    accept|back) {step} ;;\n  esac ;;\n*) exec '{real}' \"$@\" ;;\nesac\n",
            calls = calls.display(),
            list = dir.join("list.json").display(),
            real = grove().display(),
        ),
    )
    .expect("a script");
    Command::new("chmod").arg("+x").arg(&script).status().expect("chmod");
    (script, calls)
}

fn item(path: &str, choices: &Value) -> Value {
    json!({
        "path": path, "state": "unsure", "description": false, "heading": format!("Inbox/a  ->  {path}"),
        "fields": {}, "why": "Two places fit.", "choices": choices, "revision": "r1", "file": "a",
    })
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(30), "waited for {what}");
        sleep(Duration::from_millis(50));
    }
}

fn stop(mut bot: Child) -> String {
    bot.kill().expect("it runs");
    let mut said = String::new();
    bot.stdout
        .take()
        .expect("piped")
        .read_to_string(&mut said)
        .expect("output");
    bot.wait().expect("it ends");
    said
}

/// Puts the capture "buy waxed thread" in the inbox through the bot, and files it in Crafts as the classifier does.
/// Returns once the notice is sent.
fn capture_and_file(graph: &Path, telegram: &Telegram) {
    fs::create_dir_all(graph.join("Crafts")).expect("a folder");
    wait_until("the capture's answer", || sent(telegram).len() == 1);
    let mut apply = Command::new(grove())
        .arg("--graph")
        .arg(graph)
        .arg("apply")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .expect("grove runs");
    apply
        .stdin
        .take()
        .expect("piped")
        .write_all(
            json!([{"move": {"path": "Inbox/buy waxed thread"}, "to": {"path": "Crafts"}}])
                .to_string()
                .as_bytes(),
        )
        .expect("edits");
    assert!(apply.wait().expect("it ends").success());
    wait_until("the notice", || sent(telegram).len() >= 2);
}

fn capture_update() -> Value {
    message(1, OWNER, "private", json!({"text": "buy waxed thread"}))
}

const FILED: &str = "Crafts/buy waxed thread";
const ACCEPTED: &str = "echo '{\"path\": \"Crafts/buy waxed thread\"}'";
const REFUSED: &str = "echo \"Crafts/buy waxed thread can't be accepted: nothing is said about it\" >&2; exit 3";

#[gtest]
fn a_filed_notice_has_buttons_and_accept_runs_the_step_and_edits_the_notice() {
    let (home, graph) = home_with_graph();
    let list = json!([item(&format!("{FILED}.md"), &json!(["accept", "correct", "back"]))]);
    let (script, calls) = fake_grove(home.path(), &list, ACCEPTED);
    let telegram = Telegram::with_presses(json!([capture_update()]), json!([press(200, OWNER, "1")]));
    let bot = serve_with(home.path(), &telegram, &script);

    capture_and_file(&graph, &telegram);
    wait_until("the edit", || !telegram.calls("editMessageText").is_empty());
    let said = stop(bot);

    let notices = telegram.calls("sendMessage");
    expect_eq!(notices[1]["text"], json!("Filed in Life: Crafts/buy waxed thread"));
    expect_eq!(
        notices[1]["reply_markup"],
        json!({"inline_keyboard": [[
            {"text": "Accept", "callback_data": "1"},
            {"text": "Send back", "callback_data": "2"},
        ]]})
    );
    expect_eq!(
        fs::read_to_string(calls).expect("calls").lines().last(),
        Some(&*format!(
            "--graph {} classify accept {FILED}.md --revision r1",
            graph.display()
        ))
    );
    let edits = telegram.calls("editMessageText");
    expect_eq!(edits.len(), 1);
    expect_eq!(edits[0]["message_id"], json!(1001));
    expect_eq!(
        edits[0]["text"],
        json!("Filed in Life: Crafts/buy waxed thread\n\nAccepted")
    );
    expect_that!(edits[0].get("reply_markup"), none());
    expect_eq!(telegram.calls("answerCallbackQuery").len(), 1);
    expect_that!(said, contains_substring("accepted a filing"));
    expect_that!(said, not(contains_substring("waxed")));
}

#[gtest]
fn a_refused_step_says_so_and_sends_the_record_as_it_is_now_with_its_buttons() {
    let (home, graph) = home_with_graph();
    let list = json!([item(&format!("{FILED}.md"), &json!(["accept", "back"]))]);
    let (script, _) = fake_grove(home.path(), &list, REFUSED);
    let telegram = Telegram::with_presses(json!([capture_update()]), json!([press(200, OWNER, "1")]));
    let bot = serve_with(home.path(), &telegram, &script);

    capture_and_file(&graph, &telegram);
    wait_until("the record again", || sent(&telegram).len() == 3);
    let said = stop(bot);

    let edits = telegram.calls("editMessageText");
    expect_eq!(
        edits[0]["text"],
        json!(
            "Filed in Life: Crafts/buy waxed thread\n\nNot done: Crafts/buy waxed thread can't be accepted: nothing is said about it"
        )
    );
    let again = &telegram.calls("sendMessage")[2];
    expect_eq!(
        again["text"],
        json!("Life: Inbox/a  ->  Crafts/buy waxed thread.md\nTwo places fit.")
    );
    expect_eq!(again["reply_parameters"]["message_id"], json!(1001));
    expect_eq!(
        again["reply_markup"]["inline_keyboard"][0][0],
        json!({"text": "Accept", "callback_data": "3"})
    );
    expect_that!(said, contains_substring("a step was refused"));
}

#[gtest]
fn a_press_with_an_id_the_bot_doesnt_know_gets_the_old_button_alert() {
    let (home, _) = home_with_graph();
    let telegram = Telegram::new(json!([press(101, OWNER, "7"), press(102, 8, "7")]));

    let said = run_until_confirmed(home.path(), &telegram, 102);

    expect_eq!(
        telegram.calls("answerCallbackQuery"),
        [json!({
            "callback_query_id": "q101", "show_alert": true,
            "text": "This button is from before the bot restarted. Send /review to go over it.",
        })]
    );
    expect_eq!(telegram.calls("editMessageText"), Vec::<Value>::new());
    expect_that!(said, contains_substring("ignored a press from someone else"));
}

#[gtest]
fn a_button_of_an_earlier_run_with_the_id_of_a_new_one_is_old_and_runs_no_step() {
    let (home, graph) = home_with_graph();
    let list = json!([item(&format!("{FILED}.md"), &json!(["accept", "back"]))]);
    let (script, calls) = fake_grove(home.path(), &list, ACCEPTED);
    // Id 1 is the new notice's Accept, on message 1001. This press is on another message, as an old notice's is.
    let telegram = Telegram::with_presses(json!([capture_update()]), json!([press_on(5000, 200, OWNER, "1")]));
    let bot = serve_with(home.path(), &telegram, &script);

    capture_and_file(&graph, &telegram);
    wait_until("the alert", || !telegram.calls("answerCallbackQuery").is_empty());
    stop(bot);

    expect_that!(telegram.calls("answerCallbackQuery")[0]["show_alert"], eq(&json!(true)));
    expect_eq!(telegram.calls("editMessageText"), Vec::<Value>::new());
    let steps = fs::read_to_string(calls).expect("calls");
    expect_that!(steps, not(contains_substring("classify accept")));
}

#[gtest]
fn review_shows_one_record_at_a_time_with_skip_until_nothing_is_left() {
    let (home, _) = home_with_graph();
    let list = json!([
        item("Crafts/a", &json!(["accept", "correct", "back"])),
        item("Crafts/b", &json!(["retry", "correct"])),
    ]);
    let (script, _) = fake_grove(home.path(), &list, ACCEPTED);
    // The first record's buttons are 1, 2 and Skip 3; the second's 4, then Skip 5.
    let telegram = Telegram::with_presses(
        json!([message(1, OWNER, "private", json!({"text": "/review"}))]),
        json!([press_on(1000, 200, OWNER, "3"), press_on(1001, 201, OWNER, "5")]),
    );
    let bot = serve_with(home.path(), &telegram, &script);

    wait_until("the last answer", || sent(&telegram).len() == 3);
    stop(bot);

    let shown = telegram.calls("sendMessage");
    let row = |n: usize| shown[n]["reply_markup"]["inline_keyboard"][0].clone();
    expect_eq!(shown[0]["text"], json!("Life: Inbox/a  ->  Crafts/a\nTwo places fit."));
    expect_that!(shown[0].get("reply_parameters"), none());
    expect_eq!(
        row(0),
        json!([
            {"text": "Accept", "callback_data": "1"},
            {"text": "Send back", "callback_data": "2"},
            {"text": "Skip", "callback_data": "3"},
        ])
    );
    expect_eq!(shown[1]["text"], json!("Life: Inbox/a  ->  Crafts/b\nTwo places fit."));
    expect_eq!(
        row(1),
        json!([{"text": "Try again", "callback_data": "4"}, {"text": "Skip", "callback_data": "5"}])
    );
    expect_eq!(shown[2]["text"], json!("Nothing to go over"));
    let edits = telegram.calls("editMessageText");
    expect_eq!(edits.len(), 2);
    expect_that!(edits[0]["text"].as_str(), some(ends_with("\n\nSkipped")));
}
