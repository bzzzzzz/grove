//! `grove telegram serve` against a Telegram that is a thread on localhost, and a graph made by `grove init`.

use googletest::prelude::*;
use grove_testing::{
    Request, keep_secrets_in, make_executable, read_request, telegram_message, token_file, wait_until, write_file,
};
use serde_json::{Value, json};
use std::fs;
use std::io::{Read, Write};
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
                let Request { line, body } = read_request(&stream);
                if let Some(path) = line.strip_prefix("GET /file/bot123:secret/files/") {
                    let id = path.trim_end_matches(" HTTP/1.1");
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
    json!({"update_id": 100 + id, "message": telegram_message(id, from, chat, &extra)})
}

/// A photo of the album `g1`.
fn photo(id: i64, file: &str, mut extra: Value) -> Value {
    extra["media_group_id"] = json!("g1");
    extra["photo"] = json!([{"file_id": file}]);
    message(id, OWNER, "private", extra)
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
    grove_testing::program("grove").into()
}

fn serve(home: &Path, telegram: &Telegram) -> Child {
    serve_with(home, telegram, &grove())
}

/// What tells this test program to be the bot, by the address of the service it asks.
const BE_THE_BOT: &str = "TEST_TELEGRAM";

/// Not a test: the bot itself, in a process of its own that [`serve_with`] starts.
#[gtest]
fn the_bot() {
    if let Ok(telegram) = std::env::var(BE_THE_BOT) {
        std::process::exit(grove_telegram::serve(&telegram).into());
    }
}

fn serve_with(home: &Path, telegram: &Telegram, grove: &Path) -> Child {
    write_file(&token_file(home, "telegram"), "123:secret");
    let program = std::env::current_exe().expect("this program");
    keep_secrets_in(home, &mut Command::new(program))
        .args(["--exact", "the_bot", "--nocapture"])
        .env(BE_THE_BOT, &telegram.url)
        .env("GROVE_BIN", grove)
        .env("GROVE_EXTENSION", "telegram")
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
    let bot = serve(home, telegram);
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
    stop(bot)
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
                json!("This bot saves what you send to Life. Send /review to go over what is suggested for it."),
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

/// The texts beside the files in the inbox, sorted.
fn sidecars(graph: &Path) -> Vec<String> {
    let mut texts: Vec<String> = inbox(graph)
        .into_iter()
        .filter(|(name, _)| name.ends_with(".toml"))
        .map(|(_, text)| text)
        .collect();
    texts.sort();
    texts
}

#[gtest]
fn the_items_of_an_album_each_get_the_caption_and_their_own_answer() {
    let (home, graph) = home_with_graph();
    let telegram = Telegram::new(json!([
        photo(1, "one", json!({"caption": "for the mask"})),
        photo(2, "two", json!({})),
    ]));

    run_until_confirmed(home.path(), &telegram, 102);

    expect_eq!(
        sent(&telegram),
        [
            (json!("In Life's inbox"), json!(1)),
            (json!("In Life's inbox"), json!(2)),
        ]
    );
    expect_eq!(
        sidecars(&graph),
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
    let telegram = Telegram::new(json!([
        photo(1, "one", json!({"caption": "front"})),
        photo(2, "two", json!({"caption": "back"})),
        photo(3, "three", json!({})),
    ]));

    run_until_confirmed(home.path(), &telegram, 103);

    expect_eq!(
        sidecars(&graph),
        [
            "description = \"back\"\n",
            "description = \"front\"\n",
            "description = \"front\"\n"
        ]
    );
}

#[gtest]
fn a_capture_the_person_files_meanwhile_gets_a_notice_that_answers_its_message() {
    let (home, graph) = home_with_graph();
    let telegram = Telegram::new(json!([capture_update()]));
    let bot = serve(home.path(), &telegram);

    capture_and_file(&graph, &telegram);
    let said = stop(bot);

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

/// A stand-in for `grove` that answers `classify list` with `list`, and a step of `suggestions` with `step`, a shell
/// command. It keeps the arguments and the input of each step in `steps`. Anything else is the real `grove`.
fn fake_grove(dir: &Path, list: &Value, step: &str) -> (PathBuf, PathBuf) {
    let steps = dir.join("steps");
    write_file(&steps, "");
    write_list(dir, list);
    let script = dir.join("grove");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\ncase \"$3\" in\nclassify) cat '{list}' ;;\nsuggestions)\n  shift 3\n  \
             echo \"$* < $(cat)\" >> '{steps}'\n  {step} ;;\n*) exec '{real}' \"$@\" ;;\nesac\n",
            steps = steps.display(),
            list = dir.join("list.json").display(),
            real = grove().display(),
        ),
    )
    .expect("a script");
    make_executable(&script);
    (script, steps)
}

/// Has the stand-in list these suggestions from now on, whole at any moment.
fn write_list(dir: &Path, list: &Value) {
    write_file(&dir.join("list.new"), &list.to_string());
    fs::rename(dir.join("list.new"), dir.join("list.json")).expect("the list");
}

/// The suggestion to file `Inbox/<id>.md` in Crafts.
fn item(id: &str, state: &str, choices: &Value) -> Value {
    json!({
        "id": id, "basis": "b1", "path": format!("Inbox/{id}.md"), "state": state, "sure": true, "title": id,
        "heading": format!("Inbox/{id}.md  ->  Crafts/{id}.md"), "why": "It fits.", "choices": choices,
        "form": {"place": "Crafts", "name": id, "type": null, "fields": {}, "folders": [], "links": []},
        "about": {"path": format!("Inbox/{id}.md"), "inInbox": true, "gone": false, "changed": false},
    })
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

const THREAD: &str = "buy waxed thread";

/// What a message about the suggestion for the thread says.
const SHOWN: &str = "Life: Inbox/buy waxed thread.md  ->  Crafts/buy waxed thread.md\nIt fits.\n\nReply to say what \
                     should be different";

fn all_choices() -> Value {
    json!(["accept", "correct", "comment", "reject"])
}

/// A bot that is sent a capture, for which something is suggested; after its notice come `later`, and `grove` answers
/// a step with `step`. Returns the bot's Telegram, the bot, and the file with the steps `grove` was asked for.
fn on_a_suggestion(home: &Path, step: &str, later: Value) -> (Telegram, Child, PathBuf) {
    let list = json!([item(THREAD, "open", &all_choices())]);
    let (script, steps) = fake_grove(home, &list, step);
    let telegram = Telegram::with_presses(json!([capture_update()]), later);
    let bot = serve_with(home, &telegram, &script);
    (telegram, bot, steps)
}

#[gtest]
fn a_suggestion_is_shown_with_buttons_and_accepting_it_edits_the_message() {
    let (home, _) = home_with_graph();
    let (telegram, bot, steps) = on_a_suggestion(home.path(), "true", json!([press(200, OWNER, "1")]));
    wait_until("the edit", || !telegram.calls("editMessageText").is_empty());
    let said = stop(bot);

    let notice = &telegram.calls("sendMessage")[1];
    expect_eq!(notice["text"], json!(SHOWN));
    expect_eq!(notice["reply_parameters"]["message_id"], json!(1));
    expect_eq!(
        notice["reply_markup"],
        json!({"inline_keyboard": [[
            {"text": "Accept", "callback_data": "1"},
            {"text": "Try again", "callback_data": "2"},
            {"text": "Reject", "callback_data": "3"},
        ]]})
    );
    expect_eq!(
        fs::read_to_string(steps).expect("steps"),
        "accept --basis=b1 -- buy waxed thread < \n"
    );
    let edits = telegram.calls("editMessageText");
    expect_eq!(edits.len(), 1);
    expect_eq!(edits[0]["message_id"], json!(1001));
    expect_eq!(edits[0]["text"], json!(format!("{SHOWN}\n\nAccepted")));
    expect_that!(edits[0].get("reply_markup"), none());
    expect_eq!(telegram.calls("answerCallbackQuery").len(), 1);
    expect_that!(said, contains_substring("told what is suggested for a capture"));
    expect_that!(said, contains_substring("accepted a suggestion"));
    expect_that!(said, not(contains_substring("waxed")));
}

#[gtest]
fn rejecting_asks_first_and_can_be_taken_back() {
    let (home, _) = home_with_graph();
    // Reject, Keep, which brings the buttons back with new numbers, Reject again, and Delete.
    let presses = json!([
        press(200, OWNER, "3"),
        press(201, OWNER, "5"),
        press(202, OWNER, "8"),
        press(203, OWNER, "9")
    ]);
    let (telegram, bot, steps) = on_a_suggestion(home.path(), "true", presses);
    wait_until("the last edit", || telegram.calls("editMessageText").len() == 4);
    let said = stop(bot);

    let edits = telegram.calls("editMessageText");
    let question = format!("{SHOWN}\n\nDelete Inbox/buy waxed thread.md and its suggestion? This can't be undone.");
    expect_eq!(edits[0]["text"], json!(question));
    expect_eq!(
        edits[0]["reply_markup"]["inline_keyboard"][0],
        json!([{"text": "Delete", "callback_data": "4"}, {"text": "Keep", "callback_data": "5"}])
    );
    expect_eq!(edits[1]["text"], json!(SHOWN));
    expect_eq!(
        edits[1]["reply_markup"]["inline_keyboard"][0][2],
        json!({"text": "Reject", "callback_data": "8"})
    );
    expect_eq!(edits[3]["text"], json!(format!("{SHOWN}\n\nDeleted")));
    // Once, and only for Delete.
    expect_eq!(
        fs::read_to_string(steps).expect("steps"),
        "reject --basis=b1 -- buy waxed thread < \n"
    );
    expect_that!(said, contains_substring("rejected a suggestion"));
}

#[gtest]
fn a_reply_is_a_comment_and_the_new_answer_is_shown_once_it_is_there() {
    let (home, graph) = home_with_graph();
    let reply = json!({"text": "it is for sewing", "reply_to_message": {"message_id": 1001, "reply_markup": {}}});
    let other = json!({"text": "to an old one", "reply_to_message": {"message_id": 44, "reply_markup": {}}});
    let note = json!({"text": "thread two", "reply_to_message": {"message_id": 1}});
    let later = json!([
        message(100, OWNER, "private", reply),
        message(101, OWNER, "private", other),
        message(102, OWNER, "private", note)
    ]);
    let list = home.path().join("list.json");
    let asked = home.path().join("asked.json");
    write_file(&asked, &json!([item(THREAD, "asked", &all_choices())]).to_string());
    let step = format!("cp '{}' '{}'", asked.display(), list.display());
    let (telegram, bot, steps) = on_a_suggestion(home.path(), &step, later);
    wait_until("the answers", || sent(&telegram).len() == 5);

    // Nothing is said until there is an answer.
    let mut better = item(THREAD, "open", &all_choices());
    better["heading"] = json!("Inbox/buy waxed thread.md  ->  Sewing/buy waxed thread.md");
    write_list(home.path(), &json!([better]));
    wait_until("the new answer", || sent(&telegram).len() == 6);
    let said = stop(bot);

    let sent = sent(&telegram);
    expect_eq!(sent[2], (json!("Asking again"), json!(100)));
    expect_that!(
        sent[3].0.as_str(),
        some(starts_with("Not taken: that message is from before"))
    );
    // A reply to anything else is a capture like any other.
    expect_eq!(sent[4], (json!("In Life's inbox"), json!(102)));
    expect_that!(inbox(&graph).len(), eq(2));
    expect_that!(sent[5].0.as_str(), some(contains_substring("Sewing/")));
    expect_eq!(sent[5].1, json!(1));
    expect_eq!(
        fs::read_to_string(steps).expect("steps"),
        "comment -- buy waxed thread < it is for sewing\n"
    );
    expect_that!(said, contains_substring("commented on a suggestion"));
    expect_that!(said, not(contains_substring("sewing")));
}

#[gtest]
fn a_refused_step_says_so_and_sends_the_suggestion_as_it_is_now_with_its_buttons() {
    let (home, _) = home_with_graph();
    let refused = "echo '{\"code\": \"changed\", \"message\": \"it has changed\"}' >&2; exit 3";
    let (telegram, bot, _) = on_a_suggestion(home.path(), refused, json!([press(200, OWNER, "1")]));
    wait_until("the suggestion again", || sent(&telegram).len() == 3);
    let said = stop(bot);

    let edits = telegram.calls("editMessageText");
    expect_eq!(edits[0]["text"], json!(format!("{SHOWN}\n\nNot done: it has changed")));
    let again = &telegram.calls("sendMessage")[2];
    expect_eq!(again["text"], json!(SHOWN));
    expect_eq!(again["reply_parameters"]["message_id"], json!(1001));
    expect_eq!(
        again["reply_markup"]["inline_keyboard"][0][0],
        json!({"text": "Accept", "callback_data": "4"})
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
    let (home, _) = home_with_graph();
    // Id 1 is the new notice's Accept, on message 1001. This press is on another message, as an old notice's is.
    let press = press_on(5000, 200, OWNER, "1");
    let (telegram, bot, steps) = on_a_suggestion(home.path(), "true", json!([press]));
    wait_until("the alert", || !telegram.calls("answerCallbackQuery").is_empty());
    stop(bot);

    expect_that!(telegram.calls("answerCallbackQuery")[0]["show_alert"], eq(&json!(true)));
    expect_eq!(telegram.calls("editMessageText"), Vec::<Value>::new());
    expect_eq!(fs::read_to_string(steps).expect("steps"), "");
}

#[gtest]
fn review_shows_one_suggestion_at_a_time_with_skip_until_nothing_is_left() {
    let (home, _) = home_with_graph();
    let list = json!([
        item("being asked", "asked", &all_choices()),
        item("a", "open", &json!(["accept", "correct", "reject"])),
        item("b", "failed", &json!(["correct", "comment", "reject"])),
    ]);
    let (script, _) = fake_grove(home.path(), &list, "true");
    // The first one's buttons are 1, 2 and Skip 3; the second's 4, 5 and Skip 6.
    let telegram = Telegram::with_presses(
        json!([message(1, OWNER, "private", json!({"text": "/review"}))]),
        json!([press_on(1000, 200, OWNER, "3"), press_on(1001, 201, OWNER, "6")]),
    );
    let bot = serve_with(home.path(), &telegram, &script);

    wait_until("the last answer", || sent(&telegram).len() == 3);
    stop(bot);

    let shown = telegram.calls("sendMessage");
    let row = |n: usize| shown[n]["reply_markup"]["inline_keyboard"][0].clone();
    expect_eq!(shown[0]["text"], json!("Life: Inbox/a.md  ->  Crafts/a.md\nIt fits."));
    expect_that!(shown[0].get("reply_parameters"), none());
    expect_eq!(
        row(0),
        json!([
            {"text": "Accept", "callback_data": "1"},
            {"text": "Reject", "callback_data": "2"},
            {"text": "Skip", "callback_data": "3"},
        ])
    );
    expect_that!(shown[1]["text"].as_str(), some(contains_substring("Inbox/b.md")));
    expect_eq!(row(1)[0], json!({"text": "Try again", "callback_data": "4"}));
    expect_eq!(row(1)[2], json!({"text": "Skip", "callback_data": "6"}));
    expect_eq!(shown[2]["text"], json!("Nothing to go over"));
    let edits = telegram.calls("editMessageText");
    expect_eq!(edits.len(), 2);
    expect_that!(edits[0]["text"].as_str(), some(ends_with("\n\nSkipped")));
}
