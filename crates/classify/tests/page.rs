//! `grove classify serve`: the review as a page. Run by `grove`, as the service runs it, over a graph whose agent is a
//! script, with a script in place of the Keychain's `security` and of `qlmanage`.

mod common;

use common::{Setup, answer, files, free_port, grove, with};
use googletest::prelude::*;
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::net::TcpStream;
use std::os::unix::fs::PermissionsExt;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Where `answer()` files the capture, as `list` has it.
const FILED: &str = "Crafts/Bag Handles/Handle v4.txt";

/// A graph that is set up, with a page over it.
struct Site {
    setup: Setup,
    port: u16,
}

/// The server, stopped when dropped, so a failing test leaves nothing running.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Got {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Got {
    fn header(&self, name: &str) -> &str {
        let found = self.headers.iter().find(|(header, _)| header == name);
        found.map_or("", |(_, value)| value)
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_default()
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

impl Site {
    fn new(setup: Setup) -> Site {
        setup.turn_on();
        let site = Site {
            setup,
            port: free_port(),
        };
        // No picture, as of a kind of file that nothing draws.
        site.program("qlmanage", "exit 0");
        site.configure("");
        site
    }

    /// The graph lists the classifier. `more` comes after.
    fn configure(&self, more: &str) {
        let script = self.setup.path("agent.sh");
        let root = self.setup.path("graph");
        self.setup.configure(&format!(
            "[classify]\nagent = [{script:?}]\nport = {}\n[[graphs]]\nroot = {root:?}\nextensions = [\"classify\"]\n{more}",
            self.port
        ));
    }

    fn program(&self, name: &str, body: &str) {
        self.setup.program(name, &format!("#!/bin/sh\n{body}\n"));
    }

    fn say(&self, body: &str) {
        self.program("agent.sh", body);
    }

    fn grove(&self, args: &[&str]) -> Command {
        let mut command = Command::new(grove());
        command
            .args(args)
            .current_dir(self.setup.dir.path())
            .env("HOME", self.setup.path("home"))
            .env("SEEN", self.setup.dir.path())
            .env("GROVE_SECURITY", self.setup.path("security"))
            .env("GROVE_QLMANAGE", self.setup.path("qlmanage"))
            .env_remove("GROVE_EXTENSION")
            .stdin(Stdio::null());
        command
    }

    fn serve(&self) -> Running {
        let log = fs::File::create(self.setup.path("log")).expect("a log");
        let errors = log.try_clone().expect("a log");
        let mut command = self.grove(&["classify", "serve"]);
        let running = Running(command.stdout(log).stderr(errors).spawn().expect("grove runs"));
        let start = Instant::now();
        while !self.log().contains("serving") {
            assert!(start.elapsed() < Duration::from_secs(30), "{}", self.log());
            sleep(Duration::from_millis(20));
        }
        running
    }

    fn log(&self) -> String {
        fs::read_to_string(self.setup.path("log")).unwrap_or_default()
    }

    fn url(&self, args: &[&str]) -> (Option<i32>, String, String) {
        let output = self
            .grove(&[&["classify", "url"], args].concat())
            .output()
            .expect("grove runs");
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_owned();
        (output.status.code(), text(&output.stdout), text(&output.stderr))
    }

    /// A request with these headers, and a JSON body when there is one.
    fn request(&self, method: &str, path: &str, headers: &[(&str, &str)], body: Option<&Value>) -> Got {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .http_status_as_error(false)
            .build()
            .into();
        let mut request = ureq::http::Request::builder()
            .method(method)
            .uri(format!("http://127.0.0.1:{}{path}", self.port));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let mut response = match body {
            Some(body) => agent.run(
                request
                    .header("Content-Type", "application/json")
                    .body(body.to_string())
                    .expect("a request"),
            ),
            None => agent.run(request.body(()).expect("a request")),
        }
        .expect("an answer");
        Got {
            status: response.status().as_u16(),
            headers: response
                .headers()
                .iter()
                .map(|(name, value)| (name.to_string(), String::from_utf8_lossy(value.as_bytes()).into_owned()))
                .collect(),
            body: response.body_mut().read_to_vec().expect("a body"),
        }
    }

    /// Follows a link as a browser does, and keeps the session's cookie.
    fn sign_in(&self) -> Session<'_> {
        let (code, link, err) = self.url(&[]);
        assert_eq!(code, Some(0), "{err}");
        let landed = self.follow(&link);
        assert_eq!(landed.status, 303);
        let set = landed.header("set-cookie");
        let cookie = set.split(';').next().unwrap_or_default().to_owned();
        Session { site: self, cookie }
    }

    fn follow(&self, link: &str) -> Got {
        let path = link.strip_prefix(&format!("http://127.0.0.1:{}", self.port));
        self.request("GET", path.expect("a link to the page"), &[], None)
    }
}

/// The page's own requests, signed in.
struct Session<'a> {
    site: &'a Site,
    cookie: String,
}

/// The graph's own address in the API. The common `Setup` calls it `graph`.
const GRAPH: &str = "/api/graphs/graph";

impl Session<'_> {
    fn get(&self, path: &str) -> Got {
        let headers = [("Cookie", self.cookie.as_str()), ("Sec-Fetch-Site", "same-origin")];
        self.site.request("GET", path, &headers, None)
    }

    fn frame(&self, path: &str) -> Got {
        let headers = [("Cookie", self.cookie.as_str()), ("Sec-Fetch-Dest", "iframe")];
        self.site.request("GET", path, &headers, None)
    }

    fn post(&self, step: &str, body: &Value) -> Got {
        let headers = [("Cookie", self.cookie.as_str()), ("X-CSRF-Protection", "1")];
        self.site
            .request("POST", &format!("{GRAPH}/{step}"), &headers, Some(body))
    }

    /// Asks for a thumbnail as a page that may go away: dropping the stream closes the connection.
    fn ask_for_a_picture(&self) -> TcpStream {
        let mut stream = TcpStream::connect(("127.0.0.1", self.site.port)).expect("it answers");
        let path = format!("{GRAPH}/thumbnail?path=Crafts/Bag%20Handles/Handle%20v3.pdf");
        let (port, cookie) = (self.site.port, &self.cookie);
        let request = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nCookie: {cookie}\r\n\r\n");
        stream.write_all(request.as_bytes()).expect("sent");
        stream
    }

    fn list(&self) -> Value {
        let got = self.get(GRAPH);
        assert_eq!(got.status, 200, "{}", got.text());
        got.json()
    }

    fn paths(&self) -> Vec<String> {
        let list = self.list();
        let items = list["items"].as_array().expect("items").iter();
        items
            .map(|item| item["path"].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    /// The path and revision of the first record, as a step takes them.
    fn first(&self) -> Value {
        let item = &self.list()["items"][0];
        json!({"path": item["path"], "revision": item["revision"]})
    }
}

/// With the one capture answered so.
fn answered(answer: &Value) -> Site {
    let site = Site::new(Setup::answering(answer));
    site.setup.classify(&["run"]);
    site
}

#[gtest]
fn a_link_signs_in_once_and_lands_on_its_page() {
    let site = answered(&answer());
    let server = site.serve();

    let (code, link, _) = site.url(&["--path", "/g/graph/Inbox/a%20b"]);
    let landed = site.follow(&link);
    let again = site.follow(&link);

    expect_eq!(code, Some(0));
    expect_eq!(
        (landed.status, landed.header("location")),
        (303, "/g/graph/Inbox/a%20b")
    );
    expect_that!(
        landed.header("set-cookie"),
        contains_substring("HttpOnly; SameSite=Strict")
    );
    expect_eq!((again.status, again.header("set-cookie")), (403, ""));
    // The one secret is made by the first start, and kept.
    let kept = || fs::read_to_string(site.setup.path("home/grove-classify.token")).unwrap_or_default();
    let secret = kept();
    expect_eq!(secret.len(), 64);
    drop(server);
    let _server = site.serve();
    expect_eq!(kept(), secret);
    expect_eq!(site.url(&[]).0, Some(0));
    expect_that!(site.log(), not(contains_substring(secret)));
}

#[gtest]
fn an_empty_secret_is_replaced() {
    let site = answered(&answer());
    site.setup.write("home/grove-classify.token", "");
    let _server = site.serve();

    let headers = [("Authorization", "Bearer ")];
    let got = site.request("POST", "/api/sign-in-codes", &headers, Some(&json!({"path": "/"})));

    expect_eq!(got.status, 401);
    expect_eq!(site.url(&[]).0, Some(0));
}

#[gtest]
fn no_code_is_given_without_the_secret() {
    let site = answered(&answer());
    let _server = site.serve();
    let ask = |headers: &[(&str, &str)], path: &str| {
        let got = site.request("POST", "/api/sign-in-codes", headers, Some(&json!({"path": path})));
        (got.status, got.json()["code"].is_string())
    };
    let secret = fs::read_to_string(site.setup.path("home/grove-classify.token")).expect("a secret");

    expect_eq!(ask(&[], "/"), (401, false));
    for wrong in ["Bearer ", "Bearer x", &format!("Bearer {}", "0".repeat(64)), &secret] {
        expect_eq!(ask(&[("Authorization", wrong)], "/"), (401, false), "{wrong}");
    }
    let right = format!("Bearer {secret}");
    expect_eq!(ask(&[("Authorization", &right)], "/"), (200, true));
    expect_eq!(ask(&[("Authorization", &right)], "//evil.example"), (422, false));
}

#[gtest]
fn a_link_is_refused_with_what_to_do_when_nothing_serves() {
    let site = answered(&answer());

    let (code, out, err) = site.url(&[]);

    expect_eq!((code, out.as_str()), (Some(1), ""));
    expect_that!(err, contains_substring("nothing answers at http://127.0.0.1:"));
    expect_that!(err, contains_substring("grove extensions enable classify"));
}

#[gtest]
fn nothing_is_told_without_a_session_nor_to_another_site() {
    let site = answered(&answer());
    let _server = site.serve();
    let session = site.sign_in();
    let step = session.first();
    let before = files(&site.setup.path("graph"));
    let cookie = ("Cookie", session.cookie.as_str());
    let status =
        |method: &str, path: &str, headers: &[(&str, &str)], body| site.request(method, path, headers, body).status;

    for path in ["/", "/g/graph", "/api/graphs", GRAPH, "/api/nothing"] {
        expect_eq!(status("GET", path, &[], None), 401, "{path}");
    }
    let accept = format!("{GRAPH}/accept");
    let csrf = ("X-CSRF-Protection", "1");
    expect_eq!(status("POST", &accept, &[csrf], Some(&step)), 401);
    // Signed in, and not by the page's own script.
    expect_eq!(status("POST", &accept, &[cookie], Some(&step)), 403);
    for site_of in ["cross-site", "same-site"] {
        let headers = [cookie, csrf, ("Sec-Fetch-Site", site_of)];
        expect_eq!(status("GET", GRAPH, &headers, None), 403, "{site_of}");
        expect_eq!(status("POST", &accept, &headers, Some(&step)), 403, "{site_of}");
    }
    expect_eq!(status("GET", GRAPH, &[cookie, ("Host", "evil.example")], None), 403);
    expect_that!(files(&site.setup.path("graph")), eq(&before));

    let page = session.get("/");
    expect_that!(
        page.header("content-security-policy"),
        contains_substring("default-src 'self'")
    );
    expect_eq!(page.header("x-content-type-options"), "nosniff");
    expect_eq!(session.get(GRAPH).header("cache-control"), "no-store");
}

#[gtest]
fn only_the_graphs_that_list_the_classifier_and_allow_it_are_there() {
    let site = answered(&answer());
    for graph in ["Papers", "Other"] {
        site.setup.write(&format!("{graph}/graph.toml"), "format = \"0.1\"\n");
    }
    let root = |name: &str| site.setup.path(name);
    site.configure(&format!(
        "[[graphs]]\nroot = {:?}\nextensions = [\"classify\"]\nallow = [\"browse\"]\n[[graphs]]\nroot = {:?}\n\
         [[graphs]]\nroot = {:?}\nextensions = [\"classify\"]\n",
        root("Papers"),
        root("Other"),
        root("Broken")
    ));
    let _server = site.serve();
    let session = site.sign_in();

    let graphs = session.get("/api/graphs").json();

    let listed = graphs.as_array().expect("a list").iter();
    let names: Vec<_> = listed.map(|one| one["name"].clone()).collect();
    expect_eq!(names, vec![json!("graph"), json!("Broken")]);
    expect_eq!(graphs[0]["attention"], json!(1));
    expect_eq!(graphs[0]["line"], json!("1 to go over"));
    expect_that!(graphs[1]["problem"].as_str(), some(contains_substring("graph.toml")));
    for hidden in ["Papers", "Other", "Nowhere"] {
        let got = session.get(&format!("/api/graphs/{hidden}"));
        expect_eq!((got.status, got.json()["code"].clone()), (404, json!("unknown_graph")));
        expect_that!(got.text(), contains_substring("grove classify review"));
    }
    // From one request to the next, with no new start.
    site.configure("");
    let left = session.get("/api/graphs").json();
    expect_eq!(left.as_array().map(Vec::len), Some(1));
}

#[gtest]
fn the_steps_do_what_the_commands_do() {
    let site = answered(&answer());
    let _server = site.serve();
    let session = site.sign_in();

    let list = session.list();
    let item = &list["items"][0];
    expect_eq!(item["name"], json!("Handle v4"));
    expect_eq!(item["place"], json!("Crafts/Bag Handles"));
    expect_eq!(item["came_as"], json!("scan0042"));
    expect_eq!(item["state"], json!("filed"));
    // Where it is on disk is no matter of the page.
    expect_eq!(item.get("file"), None);

    let back = session.post("back", &session.first());
    expect_eq!((back.status, back.json()), (200, json!({"path": "Inbox/scan0042"})));
    expect_eq!(session.paths(), vec!["Inbox/scan0042.txt"]);

    let step = session.first();
    let draft = session.get(&format!("{GRAPH}/correct?path=Inbox/scan0042.txt")).json();
    let draft = draft["text"].as_str().expect("a text");
    let correct = |text: &str| {
        let mut step = step.clone();
        step["text"] = json!(text);
        session.post("correct", &step)
    };
    let unread = correct("place = [");
    expect_eq!((unread.status, unread.json()["code"].clone()), (409, json!("refused")));
    let nowhere = correct(&draft.replace("Crafts/Bag Handles\"", "Nowhere\""));
    expect_that!(nowhere.json()["message"].as_str(), some(contains_substring("Nowhere")));
    let done = correct(&draft.replace("Crafts/Bag Handles\"", "Crafts\""));
    expect_eq!((done.status, done.json()), (200, json!({"path": "Crafts/Handle v4"})));
    expect_eq!(session.paths(), Vec::<String>::new());
    expect_eq!(site.setup.get("Crafts/Handle v4")["type"], json!("template"));
}

#[gtest]
fn accepting_confirms_a_filing_and_a_record_that_changed_since_is_refused() {
    let site = answered(&answer());
    let _server = site.serve();
    let session = site.sign_in();
    let stale = session.first();
    site.setup.apply(
        &json!([{"set": {"path": "Crafts/Bag Handles/Handle v4"}, "field": "material", "value": "felt"}]),
        &["--as", "person"],
    );
    let before = files(&site.setup.path("graph"));

    let refused = session.post("accept", &stale);

    expect_eq!(refused.status, 409);
    expect_that!(
        refused.json()["message"].as_str(),
        some(contains_substring("has changed since"))
    );
    expect_that!(files(&site.setup.path("graph")), eq(&before));
    expect_eq!(session.post("accept", &session.first()).status, 200);
    expect_eq!(session.paths(), Vec::<String>::new());
}

/// Looks at the list until the agent isn't being asked any more.
fn wait_for_end(session: &Session) -> Value {
    let start = Instant::now();
    loop {
        let list = session.list();
        let mut items = list["items"].as_array().expect("items").iter();
        if !items.any(|item| item["asking"] == true) {
            return list;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "{list}");
        sleep(Duration::from_millis(50));
    }
}

#[gtest]
fn asking_again_keeps_no_request_waiting_and_says_where_it_went() {
    let site = answered(&with(&[("place", json!("Taxes"))]));
    let _server = site.serve();
    let session = site.sign_in();
    let step = session.first();
    site.say(&format!(
        "echo x >> \"$SEEN/asked\"\nwhile [ ! -e \"$SEEN/go\" ]; do sleep 0.05; done\ncat <<'END'\n{}\nEND",
        answer()
    ));

    // Asked twice, it is one question.
    expect_eq!(session.post("retry", &step).status, 202);
    expect_eq!(session.post("retry", &step).status, 202);
    let meanwhile = session.list();
    expect_eq!(meanwhile["items"][0]["asking"], json!(true));
    site.setup.write("go", "");
    let list = wait_for_end(&session);

    expect_eq!(
        list["moved"],
        json!([{"from": "Inbox/scan0042.txt", "to": "Crafts/Bag Handles/Handle v4"}])
    );
    expect_eq!(session.paths(), vec![FILED]);
    expect_eq!(fs::read_to_string(site.setup.path("asked")).unwrap_or_default(), "x\n");
}

#[gtest]
fn why_the_agent_could_not_be_asked_again_is_told_and_not_logged() {
    let site = answered(&with(&[("place", json!("Taxes"))]));
    let _server = site.serve();
    let session = site.sign_in();
    site.say("echo 'the secret deed' >&2; exit 1");

    let mut stale = session.first();
    stale["revision"] = json!("old");
    let refused = session.post("retry", &stale);
    expect_eq!(session.post("retry", &session.first()).status, 202);
    let list = wait_for_end(&session);

    expect_eq!(refused.status, 409);
    expect_that!(
        list["items"][0]["refusal"].as_str(),
        some(contains_substring("the secret deed"))
    );
    let log = site.log();
    expect_that!(log, contains_substring("the agent failed"));
    for private in ["deed", "scan0042", "Inbox", "Handle"] {
        expect_that!(log, not(contains_substring(private)), "{private}");
    }
}

#[gtest]
fn a_text_an_image_and_a_folder_are_shown_as_what_they_are() {
    let site = answered(&answer());
    let png = b"\x89PNG\r\n\x1a\nrest";
    let graph = site.setup.path("graph");
    fs::write(graph.join("Books/pic.png"), png).expect("written");
    fs::write(
        graph.join("Books/note.md"),
        "+++\n+++\n# Hi\n\n![p](pic.png)\n\n```html\n<b>x</b>\n```\n",
    )
    .expect("written");
    let _server = site.serve();
    let session = site.sign_in();
    let content = |path: &str| session.get(&format!("{GRAPH}/content?path={path}")).json();

    let text = content("Crafts/Bag%20Handles/Handle%20v4.txt");
    let note = content("Books/note.md");
    let image = session.get(&format!("{GRAPH}/image?path=Books/pic.png"));
    let by_root = session.get(&format!("{GRAPH}/image?path=Books/Books/pic.png&or=Books/pic.png"));
    let block = format!("{GRAPH}/frame?path=Books/note.md&block=0");

    expect_eq!(text["shown"], json!("text"));
    expect_eq!(text["text"], json!("Bag handle v4, 3 mm leather"));
    expect_eq!((&text["name"], &text["size"]), (&json!("Handle v4.txt"), &json!(27)));
    expect_eq!(note["blocks"].as_array().map(Vec::len), Some(3));
    expect_eq!(content("Books/pic.png")["shown"], json!("image"));
    expect_eq!((image.status, image.header("content-type")), (200, "image/png"));
    expect_eq!(image.header("content-security-policy"), "default-src 'none'; sandbox");
    expect_eq!(by_root.body, png);
    // Only an image is sent, and nothing from outside the graph.
    expect_eq!(session.get(&format!("{GRAPH}/image?path=Books/note.md")).status, 404);
    expect_eq!(session.get(&format!("{GRAPH}/image?path=../agent.sh")).status, 404);
    expect_eq!(session.get(&block).status, 404);
    let framed = session.frame(&block);
    expect_that!(framed.text(), starts_with("<b>x</b>"));
    expect_that!(
        framed.header("content-security-policy"),
        starts_with("sandbox allow-scripts;")
    );
    let folder = content("Books");
    expect_eq!((&folder["shown"], &folder["holds"]), (&json!("folder"), &json!(3)));
}

#[gtest]
fn a_file_no_browser_draws_gets_its_picture_from_a_copy_that_is_gone_afterwards() {
    let site = answered(&answer());
    let _server = site.serve();
    let session = site.sign_in();
    let path = "path=Crafts/Bag%20Handles/Handle%20v3.pdf";
    let thumbnail = || session.get(&format!("{GRAPH}/thumbnail?{path}"));

    let shown = session.get(&format!("{GRAPH}/content?{path}")).json();
    expect_eq!(shown["shown"], json!("thumbnail"));
    // Nothing on this Mac draws it.
    expect_eq!(thumbnail().status, 404);

    // Called as `qlmanage -t -s 1024 -o <folder> <file>`.
    site.program(
        "qlmanage",
        "echo \"$1 $2 $3 $4\" > \"$SEEN/called\"; echo \"$6\" > \"$SEEN/copy\"\n\
         ls -ld \"$(dirname \"$6\")/..\" > \"$SEEN/mode\"\n\
         printf '\\211PNG\\r\\n\\032\\n' > \"$5/file.pdf.png\"; cat \"$6\" >> \"$5/file.pdf.png\"",
    );
    let made = thumbnail();
    let read = |name: &str| fs::read_to_string(site.setup.path(name)).unwrap_or_default();
    expect_eq!((made.status, made.header("content-type")), (200, "image/png"));
    expect_that!(made.text(), ends_with("v3"));
    expect_eq!(read("called"), "-t -s 1024 -o\n");
    expect_that!(read("mode"), starts_with("drwx------"));
    let copy = read("copy");
    expect_that!(copy, not(contains_substring("Handle")));
    expect_eq!(std::path::Path::new(copy.trim()).exists(), false);

    // What it leaves is sent only when it is a picture, and it may not take for ever.
    site.program("qlmanage", "echo '<script>' > \"$5/file.pdf.png\"");
    expect_eq!(thumbnail().status, 404);
    site.program("qlmanage", "exec sleep 60");
    let start = Instant::now();
    expect_eq!(thumbnail().status, 404);
    expect_that!(start.elapsed(), lt(Duration::from_secs(30)));
    expect_that!(site.log(), contains_substring("took longer than 10 seconds"));
    expect_that!(site.log(), not(contains_substring("Handle")));
}

#[gtest]
fn two_pictures_are_made_at_once_also_for_pages_that_have_gone_on() {
    let site = answered(&answer());
    let _server = site.serve();
    let session = site.sign_in();
    site.program(
        "qlmanage",
        "echo x >> \"$SEEN/started\"; while [ ! -e \"$SEEN/go\" ]; do sleep 0.05; done",
    );

    for _ in 0..5 {
        let page = session.ask_for_a_picture();
        // Long enough to begin.
        sleep(Duration::from_millis(500));
        drop(page);
    }

    let started = fs::read_to_string(site.setup.path("started")).unwrap_or_default();
    site.setup.write("go", "");
    expect_eq!(started, "x\nx\n");
}

#[gtest]
fn no_copy_of_a_file_stays_when_the_server_was_killed_or_is_stopped() {
    let site = answered(&answer());
    let copies = site.setup.path("home/.local/state/typed-graph/classify-pictures");
    fs::create_dir_all(copies.join(".tmpA")).expect("a folder");
    fs::write(copies.join(".tmpA/file.pdf"), "v3").expect("a copy");
    let held = || fs::read_dir(&copies).map_or(0, Iterator::count);
    let mut server = site.serve();
    expect_eq!(held(), 0);
    let mode = fs::metadata(&copies).expect("a folder").permissions().mode();
    expect_eq!(mode & 0o777, 0o700);

    site.program("qlmanage", "touch \"$SEEN/started\"; exec sleep 5");
    let _page = site.sign_in().ask_for_a_picture();
    let start = Instant::now();
    while !site.setup.path("started").exists() && start.elapsed() < Duration::from_secs(20) {
        sleep(Duration::from_millis(20));
    }
    expect_eq!(held(), 1);
    let _ = Command::new("kill").arg(server.0.id().to_string()).status();
    let _ = server.0.wait();
    expect_eq!(copies.exists(), false);
}

#[gtest]
fn it_ends_when_asked_though_the_agent_is_thinking() {
    let site = answered(&with(&[("place", json!("Taxes"))]));
    let mut server = site.serve();
    let session = site.sign_in();
    site.say("exec sleep 20");
    expect_eq!(session.post("retry", &session.first()).status, 202);

    let start = Instant::now();
    let _ = Command::new("kill").arg(server.0.id().to_string()).status();
    let status = server.0.wait().expect("it ends");

    expect_eq!(status.success(), true);
    expect_that!(start.elapsed(), lt(Duration::from_secs(10)));
    // The agent's process has the server's socket too, for the moment between its start and the program it becomes.
    let answers = || TcpStream::connect(("127.0.0.1", site.port)).is_ok();
    while answers() && start.elapsed() < Duration::from_secs(10) {
        sleep(Duration::from_millis(20));
    }
    expect_eq!(answers(), false);
}

#[gtest]
fn of_two_graphs_with_one_folder_name_each_is_gone_over_by_its_own() {
    let site = Site::new(Setup::answering(&answer()));
    let other = site.setup.path("Work/graph");
    fs::create_dir_all(site.setup.path("Work")).expect("a folder");
    let copied = Command::new("cp")
        .arg("-R")
        .args([site.setup.path("graph"), other.clone()])
        .status();
    assert!(copied.expect("cp runs").success());
    let ran = Command::new(grove())
        .arg("--graph")
        .arg(&other)
        .args(["classify", "run"])
        .env("HOME", site.setup.path("home"))
        .env("SEEN", site.setup.dir.path())
        .status();
    assert!(ran.expect("grove runs").success());
    site.configure(&format!("[[graphs]]\nroot = {other:?}\nextensions = [\"classify\"]\n"));
    let _server = site.serve();
    let session = site.sign_in();

    let graphs = session.get("/api/graphs").json();
    let first = graphs[0]["name"].as_str().expect("a name").replace(' ', "%20");

    // Only the second has a filing to go over.
    expect_eq!(graphs[1]["name"], json!("graph (Work)"));
    let second = session.get("/api/graphs/graph%20(Work)").json();
    expect_eq!(second["items"][0]["path"], json!(FILED));
    expect_eq!(session.get(&format!("/api/graphs/{first}")).json()["items"], json!([]));
    expect_eq!(session.get(GRAPH).status, 404);
}
