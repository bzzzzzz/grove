//! `grove browse serve`, run as the service runs it: a temporary home with its configuration, graphs made by
//! `grove init`, and a free port. Requests are written by hand, so the tests set `Host` and `Sec-Fetch-Site` as a
//! browser, or a page on another site, would.

use googletest::prelude::*;
use grove_testing::{Killed, free_port, keep_secrets_in};
use serde_json::{Value, json};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn grove() -> PathBuf {
    grove_testing::program("grove").into()
}

/// A home with two graphs, Notes and Other, a third named that doesn't exist, and the reader's port.
struct Home {
    dir: tempfile::TempDir,
    port: u16,
}

fn write(path: &Path, contents: &[u8]) {
    fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
    fs::write(path, contents).expect("written");
}

/// A text with the fences the app and the server must number alike: a block inside a longer fence and one in a quote
/// are code, an indented fence counts, and the last one is never closed.
const BLOCKS: &str = "+++\nstatus = \"x\"\n+++\n# Blocks\n\n````md\n```html\n<p>not a block</p>\n```\n````\n\n\
     ```mermaid\ngraph TD; A-->B\n```\n\n> ```html\n> <p>quoted</p>\n> ```\n\n\
     ~~~HTML\n<p>first</p><!-- left open\n~~~\n\n   ```html\n   <p>second</p>\n   ```\n\n```html\n<p>third, unclosed</p>\n";

/// The start of a PNG, which is all the reader looks at: it sends the bytes as they are.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

impl Home {
    fn new() -> Home {
        let dir = tempfile::tempdir().expect("a folder");
        let notes = dir.path().join("Notes");
        write(
            &notes.join("Projects/Alpha/Alpha.md"),
            b"# Alpha\n\nSee [beta](../Beta.md) and ![a picture](pic.png).\n",
        );
        write(&notes.join("Projects/Alpha/pic.png"), PNG);
        write(
            &notes.join("Projects/Beta.md"),
            b"+++\nstatus = \"draft\"\n+++\nThe beta text.\n",
        );
        write(&notes.join("Projects/conf.toml"), b"a = 1\n");
        write(&notes.join("Projects/report.pdf"), b"%PDF-1.4\n");
        write(&notes.join("Two/Beta.md"), b"another beta\n");
        write(&notes.join("Blocks.md"), BLOCKS.as_bytes());
        let big = format!("```html\n<p>{}</p>\n```\n", "x".repeat(262_144));
        write(&notes.join("Big.md"), big.as_bytes());
        write(&dir.path().join("secret.txt"), b"not in the graph\n");
        write(&dir.path().join("Other/Hello.md"), b"hello\n");
        for graph in ["Notes", "Other"] {
            let made = Command::new(grove())
                .arg("init")
                .arg(dir.path().join(graph))
                .output()
                .expect("grove runs");
            assert!(made.status.success(), "grove init failed");
        }
        let port = free_port();
        write(
            &dir.path().join(".config/typed-graph/config.toml"),
            format!(
                "[[graphs]]\nroot = \"~/Notes\"\n[[graphs]]\nroot = \"~/Other\"\n[[graphs]]\nroot = \"~/Gone\"\n\
                 [browse]\nport = {port}\n"
            )
            .as_bytes(),
        );
        Home { dir, port }
    }

    /// Starts the server and waits until it answers.
    fn serve(&self) -> Running {
        let log = self.dir.path().join("log");
        let out = fs::File::create(&log).expect("a log");
        // By `grove`, as the service runs it, which finds the reader beside itself.
        let child = keep_secrets_in(self.dir.path(), &mut Command::new(grove()))
            .args(["browse", "serve"])
            .env_remove("GROVE_EXTENSION")
            .stdin(Stdio::null())
            .stdout(out.try_clone().expect("a log"))
            .stderr(out)
            .spawn()
            .expect("the server runs");
        let mut running = Running {
            server: Killed(child),
            log,
        };
        let until = Instant::now() + Duration::from_secs(30);
        while Instant::now() < until {
            if let Some(status) = running.server.0.try_wait().expect("a status") {
                panic!("the server ended with {status}: {}", running.log());
            }
            if TcpStream::connect(("127.0.0.1", self.port)).is_ok() {
                // It has its port before the secret that `url` needs, and answers once it has both.
                self.get("/");
                return running;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("the server didn't answer: {}", running.log());
    }

    /// A request as the app's own page makes it for a frame.
    fn frame(&self, path: &str) -> Answer {
        self.request(
            path,
            &format!("127.0.0.1:{}", self.port),
            &[("Sec-Fetch-Site", "same-origin"), ("Sec-Fetch-Dest", "iframe")],
        )
    }

    /// A request as the app's own page makes it.
    fn get(&self, path: &str) -> Answer {
        self.request(
            path,
            &format!("127.0.0.1:{}", self.port),
            &[("Sec-Fetch-Site", "same-origin")],
        )
    }

    fn json(&self, path: &str) -> Value {
        let answer = self.get(path);
        assert_eq!(answer.status, 200, "GET {path}: {}", answer.text());
        serde_json::from_slice(&answer.body).expect("JSON")
    }

    fn request(&self, path: &str, host: &str, headers: &[(&str, &str)]) -> Answer {
        let mut request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
        for (name, value) in headers {
            request.push_str(&format!("{name}: {value}\r\n"));
        }
        request.push_str("\r\n");
        ask(self.port, &request)
    }
}

/// The answer of the server at `port` to `request`, sent as it is.
fn ask(port: u16, request: &str) -> Answer {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connected");
    stream.write_all(request.as_bytes()).expect("sent");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).expect("read");
    Answer::parse(&raw)
}

/// An HTTP answer: its status, its headers with lower-case names, and its body.
struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Answer {
    fn parse(raw: &[u8]) -> Answer {
        let end = raw.windows(4).position(|w| w == b"\r\n\r\n").expect("a head");
        let head = String::from_utf8_lossy(&raw[..end]).into_owned();
        let mut lines = head.split("\r\n");
        let status = lines
            .next()
            .expect("a status line")
            .split(' ')
            .nth(1)
            .expect("a status");
        let headers: Vec<(String, String)> = lines
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.trim().to_lowercase(), value.trim().to_owned()))
            .collect();
        let mut body = raw[end + 4..].to_vec();
        if headers.iter().any(|(n, v)| n == "transfer-encoding" && v == "chunked") {
            body = unchunk(&body);
        }
        Answer {
            status: status.parse().expect("a number"),
            headers,
            body,
        }
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    fn code(&self) -> Value {
        serde_json::from_slice::<Value>(&self.body).map_or(Value::Null, |error| error["code"].clone())
    }
}

fn unchunk(mut body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let line = body.windows(2).position(|w| w == b"\r\n").expect("a chunk size");
        let size = usize::from_str_radix(std::str::from_utf8(&body[..line]).expect("text").trim(), 16).expect("hex");
        if size == 0 {
            return out;
        }
        out.extend_from_slice(&body[line + 2..line + 2 + size]);
        body = &body[line + 2 + size + 2..];
    }
}

struct Running {
    server: Killed,
    log: PathBuf,
}

impl Running {
    fn log(&self) -> String {
        fs::read_to_string(&self.log).unwrap_or_default()
    }
}

#[gtest]
fn the_graphs_are_listed_with_whether_each_can_be_used() {
    let home = Home::new();
    let _server = home.serve();

    let graphs = home.json("/api/graphs");

    let names: Vec<_> = graphs
        .as_array()
        .expect("a list")
        .iter()
        .map(|g| (g["name"].clone(), g["usable"].clone()))
        .collect();
    expect_that!(
        names,
        elements_are![
            eq(&(json!("Notes"), json!(true))),
            eq(&(json!("Other"), json!(true))),
            eq(&(json!("Gone"), json!(false)))
        ]
    );
}

#[gtest]
fn a_markdown_record_comes_with_its_text() {
    let home = Home::new();
    let _server = home.serve();

    let alpha = home.json("/api/graphs/Notes/records/Projects/Alpha");
    let beta = home.json("/api/graphs/Notes/records/Projects/Beta");

    expect_that!(alpha["record"]["path"], eq(&json!("Projects/Alpha")));
    expect_that!(alpha["record"]["children"][0]["path"], eq(&json!("Projects/Alpha/pic")));
    expect_that!(alpha["textKind"], eq(&json!("markdown")));
    expect_that!(alpha["text"].as_str(), some(starts_with("# Alpha\n")));
    // The block of fields is the record's fields, not its text.
    expect_that!(beta["text"], eq(&json!("The beta text.\n")));
    expect_that!(beta["record"]["fields"]["status"]["value"], eq(&json!("draft")));
    // Alpha's text is in its folder, so its links are read from it; Beta's from Projects.
    expect_that!(alpha["folder"], eq(&json!(true)));
    expect_that!(beta["folder"], eq(&json!(false)));
}

#[gtest]
fn a_record_comes_with_the_declarations_of_its_fields() {
    let home = Home::new();
    write(
        &home.dir.path().join("Notes/.tree.toml"),
        b"[type.book]\n\n[type.book.fields]\nyear = { kind = \"number\" }\nisbn = { kind = \"text\", internal = true }\n\n\
          [fields]\nrating = { kind = \"number\" }\n",
    );
    write(
        &home.dir.path().join("Notes/Dune.md"),
        b"+++\ntype = \"book\"\nisbn = \"1\"\n+++\n",
    );
    let _server = home.serve();

    let dune = home.json("/api/graphs/Notes/records/Dune");

    expect_that!(
        dune["declared"],
        eq(&json!({
            "year": {"kind": "number"}, "isbn": {"kind": "text", "internal": true}, "rating": {"kind": "number"}
        }))
    );
    expect_that!(dune["typeFields"], eq(&json!(["year", "isbn"])));
}

#[gtest]
fn other_text_is_plain_and_the_root_and_a_path_with_an_extension_are_found() {
    let home = Home::new();
    let _server = home.serve();

    let conf = home.json("/api/graphs/Notes/records/Projects/conf");
    let root = home.json("/api/graphs/Notes/records/");
    let with_extension = home.json("/api/graphs/Notes/records/Projects/Beta.md");
    let pic = home.json("/api/graphs/Notes/records/Projects/Alpha/pic");

    expect_that!(conf["textKind"], eq(&json!("plain")));
    expect_that!(conf["text"], eq(&json!("a = 1\n")));
    expect_that!(root["record"]["path"], eq(&json!("")));
    expect_that!(with_extension["record"]["path"], eq(&json!("Projects/Beta")));
    expect_that!(pic.get("text"), none());
}

#[gtest]
fn counts_say_how_many_records_are_below_each_child() {
    let home = Home::new();
    let _server = home.serve();

    let top = home.json("/api/graphs/Notes/counts/");
    let projects = home.json("/api/graphs/Notes/counts/Projects");

    // Alpha, Beta, conf and report, and Alpha's picture.
    let of_projects = json!({"path": "Projects", "children": 4, "below": 5});
    expect_that!(top.as_array().expect("a list"), contains(eq(&of_projects)));
    let of_alpha = json!({"path": "Projects/Alpha", "children": 1, "below": 1});
    let of_beta = json!({"path": "Projects/Beta", "children": 0, "below": 0});
    expect_that!(projects.as_array().expect("a list"), contains(eq(&of_alpha)));
    expect_that!(projects.as_array().expect("a list"), contains(eq(&of_beta)));
}

#[gtest]
fn children_say_whether_they_have_children_and_what_they_hold() {
    let home = Home::new();
    let _server = home.serve();

    let top = home.json("/api/graphs/Notes/children/");
    let projects = home.json("/api/graphs/Notes/children/Projects");

    let paths: Vec<_> = top
        .as_array()
        .expect("a list")
        .iter()
        .map(|c| c["path"].clone())
        .collect();
    expect_that!(paths, contains(eq(&json!("Projects"))));
    let alpha = projects
        .as_array()
        .expect("a list")
        .iter()
        .find(|c| c["path"] == "Projects/Alpha")
        .expect("Alpha");
    expect_that!(alpha["hasChildren"], eq(&json!(true)));
    expect_that!(alpha["mediaType"], eq(&json!("text/markdown")));
    expect_that!(alpha["title"], eq(&json!("Alpha")));
    expect_that!(alpha["extension"], eq(&json!("md")));
    let conf = projects
        .as_array()
        .expect("a list")
        .iter()
        .find(|c| c["path"] == "Projects/conf")
        .expect("conf");
    expect_that!(conf["hasChildren"], eq(&json!(false)));
}

#[gtest]
fn an_image_is_shown_and_any_other_blob_is_saved() {
    let home = Home::new();
    let _server = home.serve();

    let pic = home.get("/api/graphs/Notes/blob/Projects/Alpha/pic");
    let pdf = home.get("/api/graphs/Notes/blob/Projects/report");

    expect_that!(pic.status, eq(200));
    expect_that!(pic.body, eq(PNG));
    expect_that!(pic.header("content-type"), some(eq("image/png")));
    expect_that!(pic.header("content-disposition"), some(eq("inline")));
    expect_that!(pdf.status, eq(200));
    expect_that!(
        pdf.header("content-disposition"),
        some(eq("attachment; filename*=UTF-8''report%2Epdf"))
    );
    for answer in [&pic, &pdf] {
        expect_that!(answer.header("x-content-type-options"), some(eq("nosniff")));
        expect_that!(
            answer.header("content-security-policy"),
            some(eq("default-src 'none'; sandbox"))
        );
        expect_that!(answer.header("cache-control"), some(eq("private, no-cache")));
        expect_that!(answer.header("access-control-allow-origin"), none());
    }
}

#[gtest]
fn a_pdf_is_shown_to_the_readers_own_pages_and_nothing_else_is_as_one() {
    let home = Home::new();
    let _server = home.serve();

    let pdf = home.get("/api/graphs/Notes/pdf/Projects/report");
    let pic = home.get("/api/graphs/Notes/pdf/Projects/Alpha/pic");

    expect_that!(pdf.status, eq(200));
    expect_that!(pdf.body, eq(b"%PDF-1.4\n"));
    expect_that!(pdf.header("content-type"), some(eq("application/pdf")));
    expect_that!(
        pdf.header("content-disposition"),
        some(eq("inline; filename*=UTF-8''report%2Epdf"))
    );
    expect_that!(pdf.header("x-content-type-options"), some(eq("nosniff")));
    expect_that!(
        pdf.header("content-security-policy"),
        some(eq("frame-ancestors 'self' http://127.0.0.1:4874"))
    );
    expect_that!(pdf.header("access-control-allow-origin"), none());
    expect_that!(pic.status, eq(404));
}

#[gtest]
fn a_wikilink_name_resolves_to_its_one_record() {
    let home = Home::new();
    let _server = home.serve();

    let gamma = home.get("/api/graphs/Notes/resolve?name=conf");
    let beta = home.get("/api/graphs/Notes/resolve?name=beta");
    let none = home.get("/api/graphs/Notes/resolve?name=nothing%20here");

    expect_that!(
        serde_json::from_slice::<Value>(&gamma.body).expect("JSON"),
        eq(&json!({"path": "Projects/conf"}))
    );
    expect_that!(beta.status, eq(409));
    expect_that!(beta.code(), eq(&json!("ambiguous")));
    expect_that!(none.status, eq(404));
}

#[gtest]
fn a_wikilink_name_with_an_extension_finds_its_blob() {
    let home = Home::new();
    let _server = home.serve();

    let pdf = home.json("/api/graphs/Notes/resolve?name=report.pdf");
    let pic = home.json("/api/graphs/Notes/resolve?name=pic.png");
    let wrong = home.get("/api/graphs/Notes/resolve?name=report.png");
    let embedded = home.get("/api/graphs/Notes/named-blob?name=pic.png");

    expect_that!(pdf, eq(&json!({"path": "Projects/report"})));
    expect_that!(pic, eq(&json!({"path": "Projects/Alpha/pic"})));
    expect_that!(wrong.status, eq(404));
    expect_that!(embedded.status, eq(200));
    expect_that!(embedded.body, eq(PNG));
    expect_that!(
        embedded.header("content-security-policy"),
        some(eq("default-src 'none'; sandbox"))
    );
}

#[gtest]
fn a_path_that_finds_nothing_is_read_from_or() {
    let home = Home::new();
    let _server = home.serve();

    // `[beta](Projects/Beta.md)` in Alpha's text: nothing in Alpha's folder, so from the root.
    let beta = home.json("/api/graphs/Notes/records/Projects/Alpha/Projects/Beta.md?or=Projects/Beta.md");
    let alone = home.get("/api/graphs/Notes/records/Projects/Alpha/Projects/Beta.md");
    // The first is taken when it finds a record.
    let first = home.json("/api/graphs/Notes/records/Projects/conf?or=Projects/Beta");
    let pic = home.get("/api/graphs/Notes/blob/Projects/Projects/Alpha/pic?or=Projects/Alpha/pic");

    expect_that!(beta["record"]["path"], eq(&json!("Projects/Beta")));
    expect_that!(alone.status, eq(404));
    expect_that!(first["record"]["path"], eq(&json!("Projects/conf")));
    expect_that!(pic.status, eq(200));
    expect_that!(pic.body, eq(PNG));
}

#[gtest]
fn a_foreign_host_or_another_site_is_refused() {
    let home = Home::new();
    let _server = home.serve();
    let own = format!("127.0.0.1:{}", home.port);
    let local = format!("localhost:{}", home.port);

    for (host, site) in [
        ("evil.example:80".to_owned(), Some("same-origin")),
        (format!("evil.example:{}", home.port), None),
        (format!("127.0.0.1:{}", home.port + 1), None),
        (own.clone(), Some("cross-site")),
        (own.clone(), Some("same-site")),
    ] {
        let headers: Vec<_> = site.map(|site| ("Sec-Fetch-Site", site)).into_iter().collect();
        for path in ["/api/graphs", "/", "/api/graphs/Notes/blob/Projects/Alpha/pic"] {
            let answer = home.request(path, &host, &headers);

            expect_that!(answer.status, eq(403), "{host} {site:?} {path}");
            expect_that!(answer.code(), eq(&json!("forbidden")));
        }
    }
    for (host, site) in [(&own, Some("none")), (&local, Some("same-origin")), (&own, None)] {
        let headers: Vec<_> = site.map(|site| ("Sec-Fetch-Site", site)).into_iter().collect();
        expect_that!(
            home.request("/api/graphs", host, &headers).status,
            eq(200),
            "{host} {site:?}"
        );
    }
}

#[gtest]
fn an_unknown_graph_or_record_is_not_found() {
    let home = Home::new();
    let _server = home.serve();

    let graph = home.get("/api/graphs/Nope/records/");
    let record = home.get("/api/graphs/Notes/records/Projects/Nothing");
    let gone = home.get("/api/graphs/Gone/records/");
    let api = home.get("/api/nothing");

    expect_that!(graph.status, eq(404));
    expect_that!(graph.code(), eq(&json!("unknown_graph")));
    expect_that!(record.status, eq(404));
    expect_that!(record.code(), eq(&json!("not_found")));
    expect_that!(gone.status, eq(409));
    expect_that!(gone.code(), eq(&json!("unusable")));
    expect_that!(api.status, eq(404));
}

#[gtest]
fn a_path_out_of_the_graph_is_refused() {
    let home = Home::new();
    let _server = home.serve();

    for path in [
        "/api/graphs/Notes/blob/../secret.txt",
        "/api/graphs/Notes/blob/..%2Fsecret.txt",
        "/api/graphs/Notes/blob/Projects/..%2F..%2Fsecret",
        "/api/graphs/Notes/records/%2E%2E/secret",
        "/api/graphs/..%2F/records/secret",
    ] {
        let answer = home.get(path);

        expect_that!(answer.status, eq(404), "{path}");
        expect_that!(answer.text(), not(contains_substring("not in the graph")), "{path}");
    }
}

#[gtest]
fn the_log_names_no_record() {
    let home = Home::new();
    let server = home.serve();

    home.get("/api/graphs/Notes/records/Projects/Alpha");
    home.get("/api/graphs/Notes/records/Projects/Nothing");
    home.get("/api/graphs/Notes/search?q=zebrawords");
    home.frame("/api/graphs/Notes/frames/Blocks?block=0");
    drop(server);

    let log = fs::read_to_string(home.dir.path().join("log")).expect("a log");
    expect_that!(log, not(contains_substring("Alpha")));
    expect_that!(log, not(contains_substring("Nothing")));
    expect_that!(log, not(contains_substring("Notes")));
    expect_that!(log, not(contains_substring("zebrawords")));
    expect_that!(log, not(contains_substring("Blocks")));
}

#[gtest]
fn the_app_is_answered_for_any_other_address() {
    let home = Home::new();
    let _server = home.serve();

    let page = home.get("/g/Notes/Projects/Alpha");

    // index.html, or the note that the app wasn't built into this binary.
    expect_that!(page.status, any![eq(200), eq(404)]);
    // Grove's own page may frame it, which the policy says, and this header can't.
    expect_that!(page.header("x-frame-options"), none());
    expect_that!(page.header("referrer-policy"), some(eq("no-referrer")));
}

#[gtest]
fn a_search_finds_records_by_a_word_of_their_text() {
    let home = Home::new();
    let _server = home.serve();

    let found = home.json("/api/graphs/Notes/search?q=beta%20text");
    let blank = home.json("/api/graphs/Notes/search?q=%20");
    let none = home.json("/api/graphs/Notes/search?q=nowhere");

    expect_that!(
        found,
        eq(&json!({
            "records": [{"path": "Projects/Beta", "title": "Beta", "type": "blob", "byMeaning": false}],
            "truncated": false,
        }))
    );
    expect_that!(blank, eq(&json!({"records": [], "truncated": false})));
    expect_that!(none, eq(&json!({"records": [], "truncated": false})));
}

#[gtest]
fn a_markdown_record_comes_with_its_parts_and_its_html_blocks_numbered() {
    let home = Home::new();
    let _server = home.serve();

    let blocks = home.json("/api/graphs/Notes/records/Blocks");

    let parts = blocks["blocks"].as_array().expect("a list");
    let kinds: Vec<_> = parts
        .iter()
        .map(|part| (part["kind"].as_str().unwrap_or_default(), part["block"].as_u64()))
        .collect();
    expect_that!(
        kinds,
        elements_are![
            eq(&("markdown", None)),
            eq(&("mermaid", None)),
            eq(&("markdown", None)),
            eq(&("html", Some(0))),
            eq(&("markdown", None)),
            eq(&("html", Some(1))),
            eq(&("markdown", None)),
            eq(&("html", Some(2))),
        ]
    );
    let whole: String = parts.iter().filter_map(|part| part["text"].as_str()).collect();
    expect_that!(blocks["text"].as_str(), some(eq(whole.as_str())));
    expect_that!(parts[3]["tooLarge"], eq(&json!(false)));
    let big = home.json("/api/graphs/Notes/records/Big");
    expect_that!(big["blocks"][0]["tooLarge"], eq(&json!(true)));
}

#[gtest]
fn an_html_block_is_served_to_a_frame_with_its_policy() {
    let home = Home::new();
    let _server = home.serve();

    let first = home.frame("/api/graphs/Notes/frames/Blocks?block=0");
    let second = home.frame("/api/graphs/Notes/frames/Blocks?block=1");
    let third = home.frame("/api/graphs/Notes/frames/Blocks?block=2");

    expect_that!(first.status, eq(200));
    // The comment it leaves open is closed before the height script.
    expect_that!(
        first.text(),
        starts_with("<p>first</p><!-- left open\n--><script>(()=>{")
    );
    expect_that!(first.text(), contains_substring("upheapFrameHeight"));
    expect_that!(second.text(), starts_with("<p>second</p>\n<script>"));
    expect_that!(third.text(), starts_with("<p>third, unclosed</p>\n<script>"));
    for answer in [&first, &second, &third] {
        expect_that!(answer.header("content-type"), some(eq("text/html; charset=utf-8")));
        expect_that!(
            answer.header("content-security-policy"),
            some(eq(
                "sandbox allow-scripts; default-src 'none'; script-src 'sha256-n0jVdI9k5L2FxTKhheW+jE/pgs01mU0GBstt3K3WTPk='; \
                 style-src 'unsafe-inline'; img-src data:; frame-ancestors 'self' http://127.0.0.1:4874"
            ))
        );
        expect_that!(answer.header("x-content-type-options"), some(eq("nosniff")));
        expect_that!(answer.header("referrer-policy"), some(eq("no-referrer")));
        expect_that!(answer.header("cache-control"), some(eq("private, no-cache")));
        expect_that!(answer.header("x-frame-options"), none());
        expect_that!(answer.header("access-control-allow-origin"), none());
    }
}

#[gtest]
fn an_html_block_is_refused_but_to_a_frame_and_when_there_is_none_or_it_is_too_large() {
    let home = Home::new();
    let _server = home.serve();
    let own = format!("127.0.0.1:{}", home.port);

    let as_page = home.request(
        "/api/graphs/Notes/frames/Blocks?block=0",
        &own,
        &[("Sec-Fetch-Site", "none"), ("Sec-Fetch-Dest", "document")],
    );
    let bare = home.get("/api/graphs/Notes/frames/Blocks?block=0");

    expect_that!(as_page.status, eq(404));
    expect_that!(as_page.text(), not(contains_substring("first")));
    expect_that!(bare.status, eq(404));
    for path in [
        "/api/graphs/Notes/frames/Blocks?block=3",
        "/api/graphs/Notes/frames/Blocks?block=x",
        "/api/graphs/Notes/frames/Blocks",
        "/api/graphs/Notes/frames/Projects/conf?block=0",
        "/api/graphs/Notes/frames/Projects/Alpha/pic?block=0",
    ] {
        expect_that!(home.frame(path).status, eq(404), "{path}");
    }
    let big = home.frame("/api/graphs/Notes/frames/Big?block=0");
    expect_that!(big.status, eq(422));
    expect_that!(big.code(), eq(&json!("too_large")));
    // A frame of another site is refused by the guard.
    let foreign = home.request(
        "/api/graphs/Notes/frames/Blocks?block=0",
        &own,
        &[("Sec-Fetch-Site", "cross-site"), ("Sec-Fetch-Dest", "iframe")],
    );
    expect_that!(foreign.status, eq(403));
}

#[gtest]
fn the_mermaid_frame_page_has_its_own_policy_and_the_app_pages_may_not_be_framed() {
    let home = Home::new();
    let _server = home.serve();

    let mermaid = home.frame("/mermaid-frame.html");
    let as_page = home.get("/mermaid-frame.html");
    let page = home.get("/g/Notes/Blocks");

    // The page, or the note that the app wasn't built into this binary.
    expect_that!(mermaid.status, any![eq(200), eq(404)]);
    expect_that!(
        mermaid.header("content-security-policy"),
        some(eq(
            "sandbox allow-scripts; default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; img-src data:; \
             frame-ancestors 'self' http://127.0.0.1:4874"
        ))
    );
    expect_that!(as_page.status, eq(404));
    expect_that!(as_page.header("content-security-policy"), none());
    expect_that!(
        page.header("content-security-policy"),
        some(ends_with("frame-src 'self'; frame-ancestors http://127.0.0.1:4874"))
    );
}

#[gtest]
fn the_built_assets_are_let_in_from_an_opaque_origin_but_not_from_another_host() {
    let home = Home::new();
    let _server = home.serve();
    let own = format!("127.0.0.1:{}", home.port);

    let from_frame = home.request("/assets/index.js", &own, &[("Sec-Fetch-Site", "cross-site")]);
    let foreign = home.request(
        "/assets/index.js",
        "evil.example:80",
        &[("Sec-Fetch-Site", "cross-site")],
    );

    expect_that!(from_frame.status, not(eq(403)));
    expect_that!(from_frame.header("access-control-allow-origin"), some(eq("*")));
    expect_that!(foreign.status, eq(403));
}

#[gtest]
fn a_graph_that_does_not_allow_the_reader_is_not_there() {
    let home = Home::new();
    let config = home.dir.path().join(".config/typed-graph/config.toml");
    let text = fs::read_to_string(&config).expect("a configuration");
    let other = "root = \"~/Other\"\n";
    let restricted = text.replace(other, &format!("{other}allow = [\"classify\"]\n"));
    write(&config, restricted.as_bytes());
    let _server = home.serve();

    let graphs = home.json("/api/graphs");
    let names: Vec<_> = graphs
        .as_array()
        .expect("a list")
        .iter()
        .map(|graph| &graph["name"])
        .collect();

    expect_eq!(names, vec!["Notes", "Gone"]);
    expect_eq!(home.get("/api/graphs/Other/records/Hello").status, 404);
    expect_eq!(home.get("/api/graphs/Notes/records/Projects").status, 200);
}

/// Runs `grove browse url` with `args` in `home`.
fn url(home: &Home, args: &[&str]) -> std::process::Output {
    keep_secrets_in(home.dir.path(), &mut Command::new(grove()))
        .args(["browse", "url"])
        .args(args)
        .env_remove("GROVE_EXTENSION")
        .output()
        .expect("grove runs")
}

/// Signs in as the browser does with what `url` prints, and gives the cookie it sends back.
fn sign_in(home: &Home, page: &str) -> String {
    let printed = url(home, &["--path", page]);
    let link = String::from_utf8(printed.stdout).expect("text");
    let base = format!("http://127.0.0.1:{}", home.port);
    let address = link.trim().strip_prefix(&base).expect("the reader's address");
    let host = format!("127.0.0.1:{}", home.port);
    let landed = home.request(address, &host, &[("Sec-Fetch-Site", "none")]);
    assert_eq!(landed.status, 303, "{}", landed.text());
    assert_eq!(landed.header("location"), Some(page));
    // A link works once.
    assert_eq!(home.request(address, &host, &[("Sec-Fetch-Site", "none")]).status, 403);
    let cookie = landed.header("set-cookie").expect("a cookie");
    cookie.split(';').next().expect("a pair").to_owned()
}

#[gtest]
fn url_prints_a_link_that_signs_in_and_lands_on_the_page() {
    let home = Home::new();
    let _server = home.serve();

    let cookie = sign_in(&home, "/g/Notes/a%20b?q=1#h");

    let own = format!("127.0.0.1:{}", home.port);
    let ask = |headers: &[(&str, &str)]| {
        let answer = home.request("/api/session", &own, headers);
        serde_json::from_slice::<Value>(&answer.body).expect("JSON")
    };
    expect_eq!(
        ask(&[("Sec-Fetch-Site", "same-origin"), ("Cookie", &cookie)]),
        json!({"signedIn": true})
    );
    expect_eq!(ask(&[("Sec-Fetch-Site", "same-origin")]), json!({"signedIn": false}));
}

/// Saves `text` over the record at `path`, read at `revision`, with these headers besides the page's own.
fn save(home: &Home, path: &str, text: &str, revision: &Value, headers: &[(&str, &str)]) -> Answer {
    let body = json!({"text": text, "revision": revision}).to_string();
    let mut request = format!(
        "PUT /api/graphs/Notes/text/{path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n",
        home.port,
        body.len()
    );
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    ask(home.port, &format!("{request}\r\n{body}"))
}

#[gtest]
fn a_text_is_saved_at_its_revision_and_its_fields_stay() {
    let home = Home::new();
    let _server = home.serve();
    let cookie = sign_in(&home, "/");
    let own = [
        ("Sec-Fetch-Site", "same-origin"),
        ("X-CSRF-Protection", "1"),
        ("Cookie", cookie.as_str()),
    ];
    let file = home.dir.path().join("Notes/Projects/Beta.md");
    let read = home.json("/api/graphs/Notes/records/Projects/Beta");
    expect_eq!(read["editable"], true);
    let revision = &read["record"]["revision"];

    let saved = save(&home, "Projects/Beta", "New é.\n", revision, &own);

    expect_eq!(saved.status, 200);
    expect_eq!(
        fs::read_to_string(&file).expect("the file"),
        "+++\nstatus = \"draft\"\n+++\nNew é.\n"
    );
    let now = home.json("/api/graphs/Notes/records/Projects/Beta");
    let answer: Value = serde_json::from_slice(&saved.body).expect("JSON");
    expect_eq!(answer["revision"], now["record"]["revision"]);

    // The first revision is an old one now.
    let late = save(&home, "Projects/Beta", "Late.\n", revision, &own);
    expect_eq!(late.status, 409);
    expect_eq!(late.code(), json!("conflict"));
    expect_that!(fs::read_to_string(&file).expect("the file"), ends_with("New é.\n"));
}

/// Saves `value` as the field `field` of the record at `path`, read at `revision`, with these headers besides the page's
/// own.
fn save_field(
    home: &Home,
    path: &str,
    field: &str,
    value: &Value,
    revision: &Value,
    headers: &[(&str, &str)],
) -> Answer {
    let body = json!({"field": field, "value": value, "revision": revision});
    put(home, &format!("fields/{path}"), &body, headers)
}

/// Writes `body` to this address of the graph Notes, with these headers besides the page's own.
fn put(home: &Home, address: &str, body: &Value, headers: &[(&str, &str)]) -> Answer {
    let body = body.to_string();
    let mut request = format!(
        "PUT /api/graphs/Notes/{address} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n",
        home.port,
        body.len()
    );
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    ask(home.port, &format!("{request}\r\n{body}"))
}

#[gtest]
fn a_field_is_set_and_taken_out_at_its_revision() {
    let home = Home::new();
    write(
        &home.dir.path().join("Notes/.tree.toml"),
        b"[fields]\nrating = { kind = \"number\" }\n",
    );
    let _server = home.serve();
    let cookie = sign_in(&home, "/");
    let own = [
        ("Sec-Fetch-Site", "same-origin"),
        ("X-CSRF-Protection", "1"),
        ("Cookie", cookie.as_str()),
    ];
    let file = home.dir.path().join("Notes/Gamma.md");
    write(&file, b"Gamma.\n");
    let read = || home.json("/api/graphs/Notes/records/Gamma")["record"].clone();
    let first = read()["revision"].clone();

    let set = save_field(&home, "Gamma", "rating", &json!(4), &first, &own);

    expect_eq!(set.status, 200, "{}", set.text());
    expect_eq!(read()["fields"]["rating"], json!(4));

    // The first revision is an old one now.
    let late = save_field(&home, "Gamma", "rating", &json!(5), &first, &own);
    expect_eq!(late.status, 409);
    expect_eq!(late.code(), json!("conflict"));
    expect_eq!(read()["fields"]["rating"], json!(4));

    let unsigned = save_field(&home, "Gamma", "rating", &json!(1), &read()["revision"], &own[..2]);
    expect_eq!(unsigned.status, 401);
    expect_eq!(read()["fields"]["rating"], json!(4));

    let taken = save_field(&home, "Gamma", "rating", &Value::Null, &read()["revision"], &own);
    expect_eq!(taken.status, 200, "{}", taken.text());
    expect_that!(read()["fields"].get("rating"), none());
}

#[gtest]
fn what_an_agent_wrote_is_listed_until_a_person_confirms_it_as_they_saw_it() {
    let home = Home::new();
    let notes = home.dir.path().join("Notes");
    write(
        &notes.join("Gamma.md"),
        b"+++\naliases = [\"G\"]\norigin = { by = \"agent\", unconfirmed = [\"aliases\", \"content\", \"sources\"] }\n+++\nGamma.\n",
    );
    let _server = home.serve();
    let cookie = sign_in(&home, "/");
    let own = [
        ("Sec-Fetch-Site", "same-origin"),
        ("X-CSRF-Protection", "1"),
        ("Cookie", cookie.as_str()),
    ];
    let listed = || home.json("/api/graphs/Notes/unconfirmed");
    let revision = || home.json("/api/graphs/Notes/records/Gamma")["record"]["revision"].clone();
    let gamma = |parts: Value| json!([{"path": "Gamma", "title": "Gamma", "parts": parts}]);
    let all = gamma(json!(["aliases", "content", "sources"]));
    expect_eq!(listed(), all);
    let first = revision();

    let unsigned = put(&home, "confirmed/Gamma", &json!({"revision": first}), &own[..2]);
    expect_eq!(unsigned.status, 401);
    expect_eq!(listed(), all);

    let one = put(
        &home,
        "confirmed/Gamma",
        &json!({"part": "content", "revision": first}),
        &own,
    );
    expect_eq!(one.status, 200, "{}", one.text());
    expect_eq!(listed(), gamma(json!(["aliases", "sources"])));

    // The first revision is an old one now, and what it holds may not be what the person saw.
    let late = put(&home, "confirmed/Gamma", &json!({"revision": first}), &own);
    expect_eq!(late.status, 409);
    expect_eq!(late.code(), json!("conflict"));
    expect_eq!(listed(), gamma(json!(["aliases", "sources"])));

    let rest = put(&home, "confirmed/Gamma", &json!({"revision": revision()}), &own);
    expect_eq!(rest.status, 200, "{}", rest.text());
    expect_eq!(listed(), json!([]));
    let now = home.json("/api/graphs/Notes/records/Gamma");
    expect_eq!(now["record"]["aliases"], json!(["G"]));
    expect_eq!(now["text"], "Gamma.\n");

    // The root's address ends in a slash.
    let root = home.json("/api/graphs/Notes/records/")["record"]["revision"].clone();
    expect_eq!(put(&home, "confirmed/", &json!({"revision": root}), &own).status, 200);
}

#[gtest]
fn only_a_session_of_the_readers_own_pages_saves() {
    let home = Home::new();
    let _server = home.serve();
    let cookie = sign_in(&home, "/");
    let file = home.dir.path().join("Notes/Projects/Beta.md");
    let before = fs::read(&file).expect("the file");
    let revision = &home.json("/api/graphs/Notes/records/Projects/Beta")["record"]["revision"];
    let (own, header, session) = (
        ("Sec-Fetch-Site", "same-origin"),
        ("X-CSRF-Protection", "1"),
        ("Cookie", cookie.as_str()),
    );

    for (headers, status) in [
        (&[own, header][..], 401),
        (&[own, header, ("Cookie", "grove-browse-1=x")][..], 401),
        (&[own, session][..], 403),
        (&[("Sec-Fetch-Site", "same-site"), header, session][..], 403),
        (&[("Sec-Fetch-Site", "cross-site"), header, session][..], 403),
        (&[own, header, session, ("Grove-Graphs", "Other")][..], 404),
    ] {
        let answer = save(&home, "Projects/Beta", "Not mine.\n", revision, headers);
        expect_eq!(answer.status, status, "{headers:?}");
    }
    expect_eq!(fs::read(&file).expect("the file"), before);
}

#[gtest]
fn only_a_text_that_comes_back_as_it_was_can_be_edited() {
    let home = Home::new();
    let notes = home.dir.path().join("Notes");
    write(
        &notes.join("windows.md"),
        b"+++\r\nstatus = \"x\"\r\n+++\r\none\r\ntwo\r\n",
    );
    write(&notes.join("data.json"), b"{}\n");
    write(&notes.join("mixed.txt"), b"one\r\ntwo\n");
    write(&notes.join("latin.txt"), b"caf\xe9\n");
    write(&notes.join("video.ts"), b"G\0\x11");
    let _server = home.serve();
    let read = |path: &str| home.json(&format!("/api/graphs/Notes/records/{path}"));

    let windows = read("windows");
    expect_eq!(windows["text"], "one\r\ntwo\r\n");
    expect_eq!(windows["editable"], true);
    expect_eq!(read("data")["editable"], true);
    expect_eq!(read("data")["textKind"], "plain");
    expect_eq!(read("Projects/conf")["editable"], true);
    for path in ["mixed", "latin"] {
        expect_eq!(read(path)["editable"], false, "{path}");
    }
    for path in ["video", "Projects/report"] {
        expect_that!(read(path).get("text"), none(), "{path}");
    }
    let cookie = sign_in(&home, "/");
    let headers = [
        ("Sec-Fetch-Site", "same-origin"),
        ("X-CSRF-Protection", "1"),
        ("Cookie", cookie.as_str()),
    ];
    for path in ["mixed", "Projects/report"] {
        let refused = save(&home, path, "x", &read(path)["record"]["revision"], &headers);
        expect_eq!(refused.status, 409, "{path}");
    }
    let revision = &windows["record"]["revision"];
    expect_eq!(save(&home, "windows", "one\r\n", revision, &headers).status, 200);
    expect_eq!(
        fs::read(notes.join("windows.md")).expect("the file"),
        b"+++\r\nstatus = \"x\"\r\n+++\r\none\r\n"
    );
}

#[gtest]
fn url_refuses_what_is_not_a_path_of_the_reader_and_says_when_nothing_answers() {
    let home = Home::new();

    let elsewhere = url(&home, &["--path", "//evil.example"]);
    let stopped = url(&home, &[]);

    expect_eq!(elsewhere.status.code(), Some(2));
    expect_that!(
        String::from_utf8_lossy(&elsewhere.stderr).as_ref(),
        contains_substring("starts with one /")
    );
    expect_eq!(stopped.status.code(), Some(1));
    expect_that!(stopped.stdout, is_empty());
    expect_that!(
        String::from_utf8_lossy(&stopped.stderr).as_ref(),
        contains_substring(format!("nothing answers at http://127.0.0.1:{}/.", home.port))
    );
}

#[gtest]
fn of_two_graphs_with_one_folder_name_each_opens_by_its_own() {
    let home = Home::new();
    let config = home.dir.path().join(".config/typed-graph/config.toml");
    let mut text = fs::read_to_string(&config).expect("a configuration");
    for (folder, says) in [("Work", "at work"), ("Home", "at home")] {
        let root = home.dir.path().join(folder).join("Plans");
        write(&root.join("graph.toml"), b"format = \"0.1\"\n");
        write(&root.join("Today.md"), says.as_bytes());
        text += &format!("[[graphs]]\nroot = \"~/{folder}/Plans\"\n");
    }
    fs::write(&config, text).expect("written");
    let _server = home.serve();

    let today = |graph: &str| home.json(&format!("/api/graphs/{graph}/records/Today"))["text"].clone();

    expect_eq!(today("Plans%20(Work)"), json!("at work"));
    expect_eq!(today("Plans%20(Home)"), json!("at home"));
    // The bare name is neither's, and nothing is guessed.
    expect_eq!(home.get("/api/graphs/Plans/records/Today").status, 404);
}

/// How many `grove watch` run on the graph `Notes` of this home.
fn count_watching(home: &Home) -> usize {
    let listed = Command::new("ps")
        .args(["-axww", "-o", "command="])
        .output()
        .expect("ps runs");
    let folder = home
        .dir
        .path()
        .file_name()
        .expect("a name")
        .to_string_lossy()
        .into_owned();
    String::from_utf8_lossy(&listed.stdout)
        .lines()
        .filter(|line| line.contains(&folder) && line.ends_with(" watch"))
        .count()
}

#[gtest]
fn a_page_is_told_of_each_change_and_leaves_nothing_running() {
    let home = Home::new();
    let mut server = home.serve();
    let open = || {
        let mut stream = TcpStream::connect(("127.0.0.1", home.port)).expect("a connection");
        stream.set_read_timeout(Some(Duration::from_secs(20))).expect("set");
        let host = home.port;
        write!(
            stream,
            "GET /api/graphs/Notes/changes HTTP/1.1\r\nHost: 127.0.0.1:{host}\r\n\r\n"
        )
        .expect("sent");
        stream
    };
    let read_until = |stream: &mut TcpStream, wanted: &str| {
        let mut read = String::new();
        let mut part = [0; 1024];
        while !read.contains(wanted) {
            let n = stream.read(&mut part).expect("an answer in time");
            assert!(n > 0, "it ended after {read:?}");
            read.push_str(&String::from_utf8_lossy(&part[..n]));
        }
        read
    };
    let mut stream = open();
    let start = read_until(&mut stream, ": watching");
    expect_that!(start, contains_substring("content-type: text/event-stream"));

    write(&home.dir.path().join("Notes/New.md"), b"new\n");
    read_until(&mut stream, "data: changed");
    expect_that!(count_watching(&home), eq(1));

    drop(stream);
    let until = Instant::now() + Duration::from_secs(10);
    while count_watching(&home) > 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    expect_that!(count_watching(&home), eq(0));

    // One that is open doesn't keep the server from ending.
    let mut stream = open();
    read_until(&mut stream, ": watching");
    let asked = Instant::now();
    let _ = Command::new("kill").arg(server.server.0.id().to_string()).status();
    server.server.0.wait().expect("it ends");
    expect_that!(asked.elapsed(), lt(Duration::from_secs(3)));
}
