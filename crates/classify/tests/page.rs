//! `grove classify serve`: the review as a page. Run by `grove`, as the service runs it, over a graph whose agent is a
//! script, with a script in place of macOS's `security` and of `qlmanage`.

mod common;

use common::{Setup, answer, files, grove};
use googletest::prelude::*;
use grove_testing::{Killed, free_port, keep_secrets_in, token_file};
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::net::TcpStream;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// A graph that is set up, with a page over it.
struct Site {
    setup: Setup,
    port: u16,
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
        site.program("home/stand-ins/qlmanage", "exit 0");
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
        self.setup.program(name, body);
    }

    fn grove(&self, args: &[&str]) -> Command {
        let mut command = Command::new(grove());
        command
            .args(args)
            .current_dir(self.setup.folder())
            .env("SEEN", self.setup.folder())
            .env_remove("GROVE_EXTENSION")
            .stdin(Stdio::null());
        keep_secrets_in(&self.setup.path("home"), &mut command);
        command
    }

    fn serve(&self) -> Killed {
        let log = fs::File::create(self.setup.path("log")).expect("a log");
        let errors = log.try_clone().expect("a log");
        let mut command = self.grove(&["classify", "serve"]);
        let running = Killed(command.stdout(log).stderr(errors).spawn().expect("grove runs"));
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

    /// The first suggestion, as a step takes it.
    fn first(&self) -> Value {
        let item = &self.list()["items"][0];
        json!({"id": item["id"], "basis": item["basis"]})
    }

    /// Sends a file as the page does, with its name and note encoded.
    fn send_file(&self, name: &str, note: &str, bytes: &[u8]) -> Got {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .http_status_as_error(false)
            .build()
            .into();
        let mut response = agent
            .post(format!("http://127.0.0.1:{}{GRAPH}/file", self.site.port))
            .header("Cookie", &self.cookie)
            .header("X-CSRF-Protection", "1")
            .header("Grove-Name", name)
            .header("Grove-Note", note)
            .send(bytes)
            .expect("an answer");
        Got {
            status: response.status().as_u16(),
            headers: Vec::new(),
            body: response.body_mut().read_to_vec().expect("a body"),
        }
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
    let kept = || fs::read_to_string(token_file(&site.setup.path("home"), "classify")).unwrap_or_default();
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
    let secret = fs::read_to_string(token_file(&site.setup.path("home"), "classify")).expect("a secret");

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
fn the_graphs_that_list_the_classifier_or_have_suggestions_and_allow_it_are_there() {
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
    let suggest = |graph: &str| {
        site.setup.write(&format!("{graph}/a.txt"), "a");
        site.setup.write("s.json", r#"{"edits": [{"delete": {"path": "a"}}]}"#);
        let mut command = site.grove(&["--graph", graph, "suggest"]);
        let input = fs::File::open(site.setup.path("s.json")).expect("the file is there");
        expect_true!(command.stdin(input).status().expect("grove runs").success());
    };
    // It isn't let in to the first.
    suggest("Papers");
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
    suggest("Other");
    let other = session.get("/api/graphs/Other").json();
    expect_eq!((&other["waiting"], &other["agent"]), (&json!(0), &Value::Null));
    expect_eq!(other["destination"], json!({"kind": "nothing"}));
    expect_eq!(other["items"][0]["changes"][0]["kind"], json!("delete"));
    // From one request to the next, with no new start.
    site.configure("");
    let left = session.get("/api/graphs").json();
    expect_eq!(left.as_array().map(Vec::len), Some(1));
}

#[gtest]
fn files_for_a_model_here_stay_on_this_computer_which_is_named_to_another() {
    let site = answered(&answer());
    let _server = site.serve();
    let session = site.sign_in();
    let root = site.setup.path("graph");
    site.setup.configure(&format!(
        "[classify]\nollama = \"m\"\nport = {}\n[[graphs]]\nroot = {root:?}\nextensions = [\"classify\"]\n",
        site.port
    ));

    let here = session.list();
    let own = [("Cookie", session.cookie.as_str()), ("Sec-Fetch-Site", "same-origin")];
    let shared = [own[0], own[1], ("Grove-Graphs", "graph")];
    let elsewhere = site.request("GET", GRAPH, &shared, None).json();

    let this = if cfg!(target_os = "macos") {
        "this Mac"
    } else {
        "this computer"
    };
    expect_eq!(here["destination"], json!({"kind": "stays", "on": this}));
    expect_eq!(elsewhere["destination"]["kind"], json!("stays"));
    let name = elsewhere["destination"]["on"].as_str().unwrap_or_default();
    expect_that!(name, all!(not(eq("")), not(starts_with("this "))));
}

#[gtest]
fn a_filing_is_corrected_in_place_and_accepted() {
    let site = answered(&answer());
    let _server = site.serve();
    let session = site.sign_in();

    let list = session.list();
    let item = &list["items"][0];
    expect_eq!(item["form"]["name"], json!("Handle v4"));
    expect_eq!(item["about"]["path"], json!("Inbox/scan0042.txt"));
    expect_eq!(list["agent"], json!("agent.sh"));
    expect_eq!(list["destination"], json!({"kind": "goes", "to": "agent.sh"}));
    // Where it is on disk is no matter of the page.
    expect_eq!(item.get("file"), None);
    let choices = session.get(&format!("{GRAPH}/choices")).json();
    expect_eq!(
        choices["records"],
        json!([
            "Books",
            "Books/Meyer.txt",
            "Crafts",
            "Crafts/Bag Handles",
            "Crafts/Bag Handles/Handle v3.pdf"
        ])
    );
    expect_eq!(choices["places"][1]["path"], json!("Books"));

    let first = session.first();
    let correct = |changes: &[(&str, Value)]| {
        let mut form = item["form"].clone();
        for (key, value) in changes {
            form[*key] = value.clone();
        }
        let mut step = first.clone();
        step["form"] = form;
        session.post("correct", &step)
    };
    for (changes, why) in [
        (("fields", json!({"material": 5})), "takes a string"),
        (("place", json!("Inbox/Old")), "no place"),
        (("name", json!(" ")), "needs a name"),
        (("links", json!([{"from": "Nowhere"}])), "Nowhere"),
    ] {
        let refused = correct(&[changes]);
        expect_that!([409, 404], contains(eq(refused.status)));
        expect_that!(refused.json()["message"].as_str(), some(contains_substring(why)));
    }
    let done = correct(&[
        ("place", json!("Crafts/Straps/Long")),
        ("folders", json!([{"path": "Crafts/Straps", "description": "For bags"}])),
        ("links", json!([{"from": "Books/Meyer.txt", "note": "drawn there"}])),
    ]);
    expect_eq!(done.status, 200, "{}", done.text());
    expect_eq!(
        done.json()["form"]["folders"],
        json!([{"path": "Crafts/Straps", "description": "For bags"}, {"path": "Crafts/Straps/Long", "description": null}])
    );
    // What was read before the correction is out of date.
    expect_eq!(session.post("accept", &first).status, 409);
    let step = json!({"id": done.json()["id"], "basis": done.json()["basis"]});
    expect_eq!(session.post("accept", &step).status, 204);
    expect_eq!(session.paths(), Vec::<String>::new());
    expect_eq!(
        site.setup.get("Crafts/Straps/Long/Handle v4")["type"],
        json!("template")
    );
    expect_eq!(
        site.setup.get("Books/Meyer")["related"][0]["note"],
        json!("drawn there")
    );
}

#[gtest]
fn one_change_of_several_is_edited_or_taken_out() {
    let site = answered(&answer());
    let suggested = json!({"title": "Meyer", "edits": [
        {"patch": {"path": "Books/Meyer"}, "diff": "@@ -1 +1 @@\n-Meyer\n+Meyer, 1570\n"},
        {"set": {"path": "Crafts/Bag Handles/Handle v3"}, "field": "description", "value": "Old"},
    ]});
    site.setup.write("suggested.json", &suggested.to_string());
    let made = site
        .grove(&["--graph", "graph", "suggest", "--by", "Claude"])
        .stdin(fs::File::open(site.setup.path("suggested.json")).expect("the file is there"))
        .status();
    expect_true!(made.expect("grove runs").success());
    let _server = site.serve();
    let session = site.sign_in();
    let item = session.list()["items"][1].clone();
    expect_eq!((&item["form"], &item["ours"]), (&Value::Null, &json!(false)));
    expect_eq!(item["changes"][0]["before"], json!("Meyer"));

    let step = |item: &Value, edit: usize| json!({"id": item["id"], "basis": item["basis"], "edit": edit});
    let mut other = step(&item, 0);
    other["value"] = json!("Joachim Meyer");
    let edited = session.post("change", &other).json();
    expect_eq!(edited["changes"][0]["after"], json!("Joachim Meyer"));
    let left = session.post("change", &step(&edited, 1)).json();
    expect_eq!(left["changes"].as_array().map(Vec::len), Some(1));
    expect_eq!(session.post("change", &step(&left, 0)).status, 409);
    let settled = json!({"id": left["id"], "basis": left["basis"]});
    expect_eq!(session.post("accept", &settled).status, 204);

    expect_eq!(site.setup.read("graph/Books/Meyer.txt"), "Joachim Meyer");
    expect_eq!(site.setup.get("Crafts/Bag Handles/Handle v3")["fields"], json!({}));
}

#[gtest]
fn rejecting_deletes_the_capture_and_a_comment_has_it_asked_again() {
    let site = answered(&answer());
    let _server = site.serve();
    let session = site.sign_in();

    let id = session.first()["id"].clone();
    expect_eq!(
        session
            .post("comment", &json!({"id": id, "text": "it is a strap"}))
            .status,
        204
    );
    let item = session.list()["items"][0].clone();
    expect_eq!(item["state"], json!("asked"));
    expect_eq!(item["comments"][0]["text"], json!("it is a strap"));
    expect_eq!(item["choices"], json!(["correct", "comment", "reject"]));

    expect_eq!(session.post("reject", &session.first()).status, 204);
    expect_eq!(session.paths(), Vec::<String>::new());
    expect_eq!(site.setup.path("graph/Inbox/scan0042.txt").exists(), false);
}

#[gtest]
fn a_dropped_file_and_a_text_land_in_the_inbox() {
    let site = answered(&answer());
    let _server = site.serve();
    let session = site.sign_in();

    let sent = session.send_file(
        "m%C3%BCtze%20%2350%25.txt",
        "for%20the%20fencing%20mask%0Aor%20not",
        b"a hat",
    );
    expect_eq!(sent.status, 204, "{}", sent.text());
    for name in ["..", "a%2Fb.txt", "%2Fetc%2Fx", "", "a%2F..", "%FF"] {
        expect_eq!(session.send_file(name, "", b"x").status, 400, "{name}");
    }
    expect_eq!(session.post("note", &json!({"text": "buy thread"})).status, 204);
    expect_eq!(session.post("note", &json!({"text": " "})).status, 400);

    expect_eq!(site.setup.read("graph/Inbox/mütze #50%.txt"), "a hat");
    expect_eq!(
        site.setup.get("Inbox/mütze #50%")["fields"]["description"],
        json!("for the fencing mask\nor not")
    );
    expect_eq!(site.setup.read("graph/Inbox/buy thread.md"), "buy thread\n");
    expect_eq!(session.list()["waiting"], json!(2));
    for private in ["mütze", "mask", "thread"] {
        expect_that!(site.log(), not(contains_substring(private)));
    }
}

#[gtest]
fn what_changed_since_it_was_shown_is_refused() {
    let site = answered(&answer());
    let _server = site.serve();
    let session = site.sign_in();
    let stale = session.first();
    site.setup.write("graph/Inbox/scan0042.txt", "another scan");
    let before = files(&site.setup.path("graph"));

    for step in ["accept", "reject"] {
        let refused = session.post(step, &stale);
        expect_eq!(refused.status, 409);
        expect_that!(
            refused.json()["message"].as_str(),
            some(contains_substring("it was read"))
        );
    }
    expect_that!(files(&site.setup.path("graph")), eq(&before));
    expect_eq!(session.list()["items"][0]["about"]["changed"], json!(true));
    expect_eq!(session.post("accept", &session.first()).status, 204);
    expect_eq!(session.paths(), Vec::<String>::new());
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

    let text = content("Inbox/scan0042.txt");
    let note = content("Books/note.md");
    let image = session.get(&format!("{GRAPH}/image?path=Books/pic.png"));
    let by_root = session.get(&format!("{GRAPH}/image?path=Books/Books/pic.png&or=Books/pic.png"));
    let block = format!("{GRAPH}/frame?path=Books/note.md&block=0");

    expect_eq!(text["shown"], json!("text"));
    expect_eq!(text["text"], json!("Bag handle v4, 3 mm leather"));
    expect_eq!((&text["name"], &text["size"]), (&json!("scan0042.txt"), &json!(27)));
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
        "home/stand-ins/qlmanage",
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
    site.program("home/stand-ins/qlmanage", "echo '<script>' > \"$5/file.pdf.png\"");
    expect_eq!(thumbnail().status, 404);
    site.program("home/stand-ins/qlmanage", "exec sleep 60");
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
    // It ends with the test's folder too, or one that is started as the test ends would never end.
    site.program(
        "home/stand-ins/qlmanage",
        "echo x >> \"$SEEN/started\"; while [ -d \"$SEEN\" ] && [ ! -e \"$SEEN/go\" ]; do sleep 0.05; done",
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

    site.program("home/stand-ins/qlmanage", "touch \"$SEEN/started\"; exec sleep 5");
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
        .env("SEEN", site.setup.folder())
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
    expect_eq!(second["items"][0]["path"], json!("Inbox/scan0042.txt"));
    expect_eq!(session.get(&format!("/api/graphs/{first}")).json()["items"], json!([]));
    expect_eq!(session.get(GRAPH).status, 404);
}
