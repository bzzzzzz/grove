//! A graph whose agent is a model on this computer, with a small server in the place of Ollama.

mod common;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use common::{Output, Setup, answer};
use googletest::prelude::*;
use grove_testing::read_request;
use serde_json::{Value, json};
use std::fs;
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

/// What the stand-in was asked: the call and its body.
type Asked = Arc<Mutex<Vec<(String, Value)>>>;

struct Ollama {
    port: u16,
    asked: Asked,
}

impl Ollama {
    /// Answers each request in turn with the next of these, a status and a body, and the last one from then on.
    fn new(replies: Vec<(u16, Value)>) -> Ollama {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let port = listener.local_addr().expect("an address").port();
        let asked = Asked::default();
        let log = Arc::clone(&asked);
        // It ends with the test's process.
        thread::spawn(move || {
            for (number, stream) in listener.incoming().enumerate() {
                let (status, body) = &replies[number.min(replies.len() - 1)];
                log.lock()
                    .expect("a lock")
                    .push(reply(&stream.expect("a request"), *status, body));
            }
        });
        Ollama { port, asked }
    }

    /// One whose model is on this computer and says these, one for each time it is asked.
    fn saying(answers: &[&str]) -> Ollama {
        let said = answers.iter().map(|said| (200, json!({"message": {"content": said}})));
        Ollama::new(std::iter::once((200, json!({}))).chain(said).collect())
    }

    /// The bodies of the questions.
    fn questions(&self) -> Vec<Value> {
        let asked = self.asked.lock().expect("a lock");
        let chats = asked.iter().filter(|(call, _)| call == "/api/chat");
        chats.map(|(_, body)| body.clone()).collect()
    }

    fn ask(&self, setup: &Setup, reference: &str) -> Output {
        self.classify(setup, &["ask", reference])
    }

    fn ask_model(&self, setup: &Setup, model: &str) -> Output {
        self.run(setup, model, &["ask", "Inbox/scan0042"])
    }

    fn classify(&self, setup: &Setup, args: &[&str]) -> Output {
        self.run(setup, "some-model", args)
    }

    fn run(&self, setup: &Setup, model: &str, args: &[&str]) -> Output {
        setup.configure(&format!("[classify]\nollama = {model:?}\n"));
        setup.classify_in(args, "", &[("GROVE_OLLAMA_PORT", &self.port.to_string())])
    }
}

fn reply(stream: &TcpStream, status: u16, body: &Value) -> (String, Value) {
    let asked = read_request(stream);
    grove_testing::answer(stream, status, &body.to_string());
    let question = serde_json::from_slice(&asked.body).expect("JSON");
    (asked.path().to_owned(), question)
}

fn copy(setup: &Setup, file: &str) {
    let from = grove_testing::repository(&format!("crates/classify/tests/files/{file}"));
    fs::copy(from, setup.path("graph/Inbox").join(file)).expect("a copy");
}

#[gtest]
fn the_model_is_given_the_text_and_held_to_the_places_types_and_fields() {
    let (setup, ollama) = (Setup::new(""), Ollama::saying(&[&answer().to_string()]));

    let output = ollama.ask(&setup, "Inbox/scan0042");

    expect_eq!(output.err, "");
    expect_eq!(output.code, Some(0));
    let question = &ollama.questions()[0];
    let content = question["messages"][0]["content"].as_str().unwrap_or_default();
    expect_that!(content, contains_substring("Bag handle v4, 3 mm leather"));
    expect_that!(content, not(contains_substring("not for the agent")));
    let answers = question["format"]["anyOf"].as_array().expect("the answers");
    let of_type = |name: &str| {
        let is_it = |answer: &&Value| answer["properties"]["type"] == json!({"enum": [name]});
        answers.iter().find(is_it).expect("a schema for the type")
    };
    let template = &of_type("template")["properties"];
    expect_eq!(
        template["place"]["anyOf"][0],
        json!({"enum": ["Books", "Crafts", "Crafts/Bag Handles"]})
    );
    expect_eq!(template["fields"]["properties"]["count"], json!({"type": "number"}));
    expect_eq!(template["fields"]["properties"]["after"]["type"], json!("array"));
    expect_eq!(of_type("part")["properties"]["fields"]["properties"], json!({}));
}

#[gtest]
fn the_first_question_is_only_where_it_goes_and_the_second_the_rest() {
    let rest = json!({"description": "A handle, 3 mm", "links": [{"from": "Books/Meyer", "why": "drawn there"}]});
    let (setup, ollama) = (
        Setup::new(""),
        Ollama::saying(&[&answer().to_string(), &rest.to_string()]),
    );
    setup.write("graph/.tree.toml", "[fields]\ndescription = { kind = \"text\" }\n");

    let output = ollama.ask(&setup, "Inbox/scan0042");

    expect_eq!(output.err, "");
    let printed: Value = serde_json::from_str(&output.out).expect("JSON");
    expect_eq!(printed["form"]["fields"]["description"], json!("A handle, 3 mm"));
    expect_eq!(
        printed["form"]["links"],
        json!([{"from": "Books/Meyer.txt", "note": "drawn there"}])
    );
    expect_eq!(printed["answer"]["sure"], json!(true));
    let questions = ollama.questions();
    let content = |number: usize| questions[number]["messages"][0]["content"].as_str().unwrap_or_default();
    expect_that!(content(0), not(contains_substring("links:")));
    expect_that!(content(0), not(contains_substring("folders:")));
    expect_that!(content(1), contains_substring("\"goes_to\":{"));
    // A place is there, so no folder is asked for.
    expect_eq!(questions[1]["format"]["properties"].get("folder"), None);
}

#[gtest]
fn a_folder_is_asked_for_when_no_place_fits() {
    let nowhere =
        json!({"why": "None fits.", "place": null, "type": null, "name": "Kiln log", "fields": {}, "sure": false});
    let rest = json!({"description": null, "links": [],
        "folder": {"in": "Crafts", "name": "Pottery", "description": "What I fire"}});
    let (setup, ollama) = (
        Setup::new(""),
        Ollama::saying(&[&nowhere.to_string(), &rest.to_string()]),
    );
    setup.write("graph/.tree.toml", "[fields]\ndescription = { kind = \"text\" }\n");

    let output = ollama.ask(&setup, "Inbox/scan0042");

    expect_eq!(output.err, "");
    let printed: Value = serde_json::from_str(&output.out).expect("JSON");
    expect_eq!(printed["form"]["place"], json!("Crafts/Pottery"));
    expect_eq!(
        printed["form"]["folders"],
        json!([{"path": "Crafts/Pottery", "description": "What I fire"}])
    );
    expect_eq!(printed["answer"]["sure"], json!(false));
}

#[gtest]
fn documents_and_pictures_are_read() {
    let (setup, ollama) = (Setup::new(""), Ollama::saying(&[&answer().to_string()]));
    for file in ["five-pages.pdf", "steps.docx", "turned.jpg"] {
        copy(&setup, file);
    }
    setup.write("graph/Inbox/broken.pdf", "%PDF-1.4 nothing");
    let clear = image::RgbaImage::new(4, 4);
    clear.save(setup.path("graph/Inbox/clear.png")).expect("a picture");

    for name in ["five-pages", "steps", "turned", "broken", "clear"] {
        ollama.ask(&setup, &format!("Inbox/{name}"));
    }

    // Each is asked about twice: where it goes, and then the rest.
    let questions: Vec<Value> = ollama.questions().into_iter().step_by(2).collect();
    expect_eq!(questions.len(), 5);
    let decode = |picture: &Value| {
        let png = STANDARD.decode(picture.as_str().unwrap_or_default()).expect("Base64");
        image::load_from_memory(&png).expect("a picture").to_rgb8()
    };
    let pictures = |number: usize| -> Vec<(u32, u32)> {
        let pictures = questions[number]["messages"][0]["images"].as_array().expect("a list");
        pictures.iter().map(|picture| decode(picture).dimensions()).collect()
    };
    let content = |number: usize| questions[number]["messages"][0]["content"].as_str().unwrap_or_default();
    expect_eq!(pictures(0), vec![(1280, 640); 3]);
    expect_that!(content(1), contains_substring("Edge & burnish\nSecond line\n"));
    // Held sideways: 40 by 20 as stored.
    expect_eq!(pictures(2), vec![(20, 40)]);
    expect_eq!(pictures(3), vec![]);
    expect_that!(content(3), contains_substring("judge it by its name"));
    let on_white = decode(&questions[4]["messages"][0]["images"][0]);
    expect_eq!(on_white.get_pixel(1, 1).0, [255; 3]);
}

#[gtest]
fn an_answer_that_breaks_off_is_asked_for_once_more() {
    let broken = "{\"why\": \"it";
    let (setup, once) = (Setup::new(""), Ollama::saying(&[broken, &answer().to_string()]));

    expect_eq!(once.ask(&setup, "Inbox/scan0042").code, Some(0));
    let temperatures: Vec<_> = once
        .questions()
        .iter()
        .map(|question| question["options"]["temperature"].clone())
        .collect();
    // The last is the second question.
    expect_eq!(temperatures, vec![json!(0.0), json!(0.7), json!(0.0)]);

    let twice = Ollama::saying(&[broken]);
    expect_eq!(twice.ask(&setup, "Inbox/scan0042").code, Some(3));
    expect_eq!(twice.questions().len(), 2);
}

#[gtest]
fn a_model_on_a_server_is_not_sent_anything() {
    let (setup, ollama) = (
        Setup::new(""),
        Ollama::new(vec![(200, json!({"remote_host": "https://ollama.com:443"}))]),
    );

    let output = ollama.ask(&setup, "Inbox/scan0042");

    expect_eq!(output.code, Some(5));
    expect_that!(output.err, contains_substring("not on this computer"));
    expect_eq!(ollama.asked.lock().expect("a lock").len(), 1);
    expect_eq!(ollama.questions(), Vec::<Value>::new());

    // Ollama passes these on to its servers, and its answer about them doesn't say so.
    let ollama = Ollama::saying(&[&answer().to_string()]);
    for model in ["big:cloud", "big:120b-cloud", "big:120B-Cloud ", "big: cloud"] {
        let output = ollama.ask_model(&setup, model);
        expect_eq!(output.code, Some(5), "{model}");
        expect_that!(output.err, contains_substring("not on this computer"));
    }
    expect_eq!(ollama.asked.lock().expect("a lock").len(), 0);
}

#[gtest]
fn ollama_is_told_to_ask_no_server() {
    let setup = Setup::new("");
    for (model, asked) in [
        ("small", "small:local"),
        ("small:9b", "small:9b:local"),
        ("small:local", "small:local"),
    ] {
        let ollama = Ollama::saying(&[&answer().to_string()]);
        ollama.ask_model(&setup, model);
        let calls = ollama.asked.lock().expect("a lock");
        let models: Vec<_> = calls.iter().map(|(_, body)| body["model"].clone()).collect();
        expect_eq!(models.len(), 4);
        expect_true!(models.iter().all(|model| *model == json!(asked)));
    }
}

#[gtest]
fn without_ollama_or_the_model_it_says_what_to_do_and_marks_nothing() {
    let setup = Setup::new("");
    setup.turn_on();
    let missing = Ollama::new(vec![(404, json!({"error": "model not found"}))]);
    let output = missing.classify(&setup, &["run"]);
    expect_eq!(output.code, Some(5));
    expect_that!(output.err, contains_substring("ollama pull some-model"));

    setup.configure("[classify]\nollama = \"some-model\"\n");
    // Nothing listens there.
    let output = setup.classify_in(&["run"], "", &[("GROVE_OLLAMA_PORT", "1")]);
    expect_eq!(output.code, Some(5));
    expect_that!(output.err, contains_substring("is it installed and running?"));
    expect_eq!(setup.get("Inbox/scan0042")["fields"]["classify"], Value::Null);
}

#[gtest]
fn a_graph_with_a_model_of_its_own_is_never_left_to_the_agent_for_all() {
    let setup = Setup::new("touch \"$SEEN/asked\"");
    let script = setup.path("agent.sh");
    let for_all = format!("[classify]\nagent = [{script:?}]\n");
    let ask = |graph: &str| {
        setup.configure(&format!("{for_all}[[graphs]]\nroot = \"~/../graph\"\n{graph}\n"));
        setup.classify_in(&["ask", "Inbox/scan0042"], "", &[("GROVE_OLLAMA_PORT", "1")])
    };

    let down = ask("classify.ollama = \"some-model\"");
    let both = ask("classify.ollama = \"some-model\"\nclassify.agent = [\"sh\"]");
    let none = ask("classify.ollama = \"\"");

    expect_eq!([down.code, both.code, none.code], [Some(5), Some(6), Some(6)]);
    expect_that!(both.err, contains_substring("name one"));
    expect_eq!(setup.path("asked").exists(), false);
}
