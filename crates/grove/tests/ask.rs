//! `grove ask`: which agent a graph has, which models may read it, and what the agent gets.

use googletest::prelude::*;
use grove_testing::{Answer, answer, make_executable, read_request, run_with};
use serde_json::{Value, json};
use std::fs;
use std::net::TcpListener;
use std::os::unix::fs::symlink;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;

/// A home with the graphs Life and Papers, and an agent that keeps what it was given in `seen`.
struct Home(grove_testing::Home);

grove_testing::is_a_home!(Home, 0);

fn is_refused(answer: &Answer, exit: i32, code: &str) -> bool {
    answer.out.is_empty() && answer.refusal() == (Some(exit), code.to_owned())
}

impl Home {
    fn new() -> Home {
        let home = Home(grove_testing::Home::default());
        for graph in ["Life", "Papers"] {
            home.graph(graph);
            home.write(&format!("{graph}/Inbox/scan.txt"), "a deed");
            home.write(&format!("{graph}/Inbox/other.txt"), "another's");
        }
        home.write(
            "agent.sh",
            "#!/bin/sh\nmkdir -p \"$HOME/seen\"\nls -A > \"$HOME/seen/files\"\ncat *.txt > \"$HOME/seen/text\"\n\
             cat > \"$HOME/seen/question\"\necho \"$@\" > \"$HOME/seen/args\"\nprintf 'not JSON'\n",
        );
        make_executable(&home.path("agent.sh"));
        home
    }

    fn seen(&self, what: &str) -> String {
        self.read(&format!("seen/{what}"))
    }

    /// `AGENT` in it stands for the agent's command.
    fn configure(&self, config: &str) {
        let config = config.replace("AGENT", &format!("[{:?}, \"{{schema}}\"]", self.path("agent.sh")));
        self.0.configure(&config);
    }

    fn command(&self, graph: &str, args: &[&str]) -> Command {
        let mut command = self.grove(&[]);
        command
            .arg("--graph")
            .arg(self.path(graph))
            .arg("ask")
            .args(args)
            .env("GROVE_OLLAMA_PORT", "1");
        command
    }

    fn ask(&self, graph: &str, input: &Value) -> Answer {
        run_with(&mut self.command(graph, &[]), &input.to_string()).into()
    }

    fn who(&self, graph: &str) -> Answer {
        run_with(&mut self.command(graph, &["--who"]), "").into()
    }

    /// Who is asked with this configuration, or the code of the refusal.
    fn who_with(&self, config: &str) -> String {
        self.configure(config);
        let answer = self.who("Papers");
        let who: Value = serde_json::from_str(&answer.out).unwrap_or_default();
        match who["ollama"].as_str().or(who["agent"][0].as_str()) {
            Some(who) => who.to_owned(),
            None => answer.refusal().1,
        }
    }
}

fn about(reference: &str) -> Value {
    json!({"question": "What is it?", "schema": {"type": "object"}, "record": reference})
}

/// In the place of Ollama, for as long as the test runs: answers each call with this. Its port, and the calls.
fn ollama(reply: &Value) -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let port = listener.local_addr().expect("an address").port();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let (log, reply) = (Arc::clone(&calls), reply.to_string());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let stream = stream.expect("a request");
            log.lock().expect("a lock").push(read_request(&stream).line);
            answer(&stream, 200, &reply);
        }
    });
    (port, calls)
}

#[gtest]
fn the_agent_gets_the_record_alone_and_its_answer_is_printed_as_it_is() {
    let home = Home::new();
    home.configure("[ask]\nagent = AGENT\n");

    let answer = home.ask("Papers", &about("Inbox/scan"));

    expect_eq!(
        (answer.code, answer.out.as_str(), answer.err.as_str()),
        (Some(0), "not JSON", "")
    );
    expect_eq!(home.seen("files"), "scan.txt\n");
    expect_eq!(home.seen("text"), "a deed");
    expect_eq!(
        home.seen("question"),
        "What is it?\nThe files in your folder:\n[\"scan.txt\"]\n"
    );
    expect_eq!(home.seen("args"), "{\"type\":\"object\"}\n");
}

#[gtest]
fn a_sample_is_given_in_place_of_a_record() {
    let home = Home::new();
    home.configure("[ask]\nagent = AGENT\n");

    let answer = home.ask("Papers", &json!({"question": "?", "schema": {}, "sample": "a note"}));

    expect_eq!(answer.code, Some(0));
    expect_eq!(
        (home.seen("files"), home.seen("text")),
        ("sample.txt\n".into(), "a note".into())
    );
}

#[gtest]
fn what_cannot_be_asked_is_refused_without_repeating_the_question() {
    let home = Home::new();
    home.configure("[ask]\nagent = AGENT\n");
    let both = json!({"question": "secret", "schema": {}, "record": "Inbox/scan", "sample": "secret"});
    let neither = json!({"question": "secret", "schema": {}});

    for input in [json!("secret"), json!({"question": ["secret"]}), both, neither] {
        let answer = home.ask("Papers", &input);
        expect_true!(is_refused(&answer, 2, "invalid_question"), "{input}: {}", answer.err);
        expect_that!(answer.err, not(contains_substring("secret")));
    }
    expect_true!(is_refused(&home.ask("Papers", &about("")), 3, "unsupported"));
    expect_true!(is_refused(&home.ask("Papers", &about("Inbox/none")), 4, "not_found"));
    expect_eq!(home.path("seen").exists(), false);
}

#[gtest]
fn an_agent_that_fails_is_told_from_one_that_does_not_start() {
    let home = Home::new();
    home.configure("[ask]\nagent = [\"sh\", \"-c\", \"echo Not logged in; exit 3\"]\n");
    let failed = home.ask("Papers", &about("Inbox/scan"));
    home.configure("[ask]\nagent = [\"/no/such\"]\n");
    let missing = home.ask("Papers", &about("Inbox/scan"));

    expect_true!(is_refused(&failed, 5, "agent_failed"));
    expect_that!(failed.refused("message"), ends_with("\nNot logged in"));
    expect_true!(is_refused(&missing, 5, "agent_not_started"));
}

#[gtest]
fn the_agent_is_the_graphs_own_or_the_one_for_all_and_ask_goes_before_classify() {
    let home = Home::new();
    let own = "[[graphs]]\nroot = \"~/Papers\"\n";
    let (ask, classify) = (
        "[ask]\nollama = \"all-ask\"\n",
        "[classify]\nollama = \"all-classify\"\n",
    );
    let (own_ask, own_classify) = ("ask.ollama = \"own-ask\"\n", "classify.ollama = \"own-classify\"\n");

    for (config, expected) in [
        (format!("{ask}{classify}{own}{own_ask}{own_classify}"), "own-ask"),
        (format!("{ask}{classify}{own}{own_classify}"), "own-classify"),
        (format!("{ask}{classify}{own}"), "all-ask"),
        (format!("{classify}{own}"), "all-classify"),
        // The port of the classifier's page is the classifier's to read.
        (format!("{classify}port = 4999\n{own}"), "all-classify"),
        (ask.to_owned(), "all-ask"),
        (String::new(), "no_agent"),
        // An empty one is none, and not the next.
        (format!("{ask}{own}ask.ollama = \"\"\n{own_classify}"), "no_agent"),
        (format!("{ask}{own}classify.agent = []\n"), "no_agent"),
        (format!("[ask]\nagent = []\n{classify}"), "no_agent"),
        // Two in one place.
        (format!("{ask}{own}{own_ask}ask.agent = [\"sh\"]\n"), "invalid_config"),
        (
            format!("{own}{own_ask}{own_classify}classify.agent = [\"sh\"]\n"),
            "invalid_config",
        ),
        (format!("{ask}agent = [\"sh\"]\n"), "invalid_config"),
        // The graph itself may be the one that was meant.
        (
            format!("{ask}[[graphs]]\nroot = \"~/Moved\"\n{own_ask}"),
            "invalid_config",
        ),
        (
            format!("{ask}[[graphs]]\nroot = \"~/Moved\"\nmodels = \"local\"\n"),
            "invalid_config",
        ),
        (format!("{ask}{own}{own}"), "invalid_config"),
    ] {
        expect_eq!(home.who_with(&config), expected, "{config}");
    }
}

#[gtest]
fn who_says_where_the_files_go_and_asks_nothing() {
    let home = Home::new();
    let this = if cfg!(target_os = "macos") {
        "this Mac"
    } else {
        "this computer"
    };

    home.configure("[ask]\nollama = \"m\"\n");
    expect_eq!(
        home.who("Papers").json(),
        json!({"ollama": "m", "destination": {"kind": "stays", "on": this}})
    );

    home.configure("[ask]\nagent = AGENT\n");
    let who = home.who("Papers").json();
    expect_eq!(who["agent"][0], json!(home.path("agent.sh")));
    expect_eq!(who["destination"], json!({"kind": "goes", "to": "agent.sh"}));
    expect_eq!(home.path("seen").exists(), false);
}

#[gtest]
fn a_key_that_is_not_known_beside_an_agent_asks_none() {
    let home = Home::new();
    for config in [
        "[classify]\nollama = \"m\"\nprot = 4999\n[[graphs]]\nroot = \"~/Papers\"\n",
        "[ask]\nollama = \"m\"\nport = 4999\n[[graphs]]\nroot = \"~/Papers\"\n",
        "[classify]\nollama = \"m\"\n[[graphs]]\nroot = \"~/Papers\"\nclassify.port = 4999\n",
    ] {
        home.configure(config);
        let answer = home.who("Papers");
        expect_eq!((answer.code, answer.out.as_str()), (Some(6), ""), "{config}");
    }
}

#[gtest]
fn a_graph_for_local_models_refuses_any_command_before_it_reads_anything() {
    let home = Home::new();
    home.write("Papers/sub/graph.toml", "format = \"0.1\"\n");
    home.write("graph.toml", "format = \"0.1\"\n");
    symlink(home.path("Papers"), home.path("linked")).expect("a link");
    let papers = "[[graphs]]\nroot = \"~/Papers\"\nmodels = \"local\"\n";
    home.configure(&format!(
        "[ask]\nagent = AGENT\n[[graphs]]\nroot = \"~/Life\"\n{papers}"
    ));

    // Its own folder, by another name, one inside it, and one that holds it.
    for graph in ["Papers", "linked", "Papers/sub", ""] {
        // No such record: that would be the refusal if the graph was read first.
        let answer = home.ask(graph, &about("Inbox/none"));
        expect_true!(is_refused(&answer, 6, "not_local"), "{graph}: {}", answer.err);
        expect_that!(answer.refused("message"), contains_substring("ask.ollama = "));
        expect_true!(is_refused(&home.who(graph), 6, "not_local"));
    }
    expect_eq!(home.path("seen").exists(), false);
    expect_eq!(home.ask("Life", &about("Inbox/scan")).code, Some(0));

    home.configure(&format!("{papers}classify.agent = AGENT\n"));
    expect_true!(is_refused(&home.who("Papers"), 6, "not_local"));
}

#[gtest]
fn what_the_configuration_says_wrongly_of_models_lets_none_read() {
    let home = Home::new();
    let graph = |models: &str| format!("[ask]\nagent = AGENT\n[[graphs]]\nroot = \"~/Papers\"\n{models}\n");
    let twice = "models = \"local\"\n[[graphs]]\nroot = \"~/Papers/\"\n";

    for models in [
        "models = \"locl\"",
        "models = \"Local\"",
        "models = \"\"",
        "models = [\"local\"]",
        "model = \"local\"",
        "models = ",
        twice,
    ] {
        home.configure(&graph(models));
        let answer = home.ask("Papers", &about("Inbox/scan"));
        expect_eq!((answer.code, answer.out.as_str()), (Some(6), ""), "{models}");
    }
    let config = home.path(".config/typed-graph/config.toml");
    fs::remove_file(&config).expect("it is there");
    fs::create_dir(&config).expect("a folder in its place");
    expect_that!(home.ask("Papers", &about("Inbox/scan")).code, not(some(eq(0))));
    expect_eq!(home.path("seen").exists(), false);
}

#[gtest]
fn a_graph_for_local_models_is_read_by_one_that_runs_here_only() {
    let home = Home::new();
    let papers = |model: &str| format!("[[graphs]]\nroot = \"~/Papers\"\nmodels = \"local\"\nask.ollama = {model:?}\n");
    let ask = |port: u16, reference: &str| {
        let mut command = home.command("Papers", &[]);
        command.env("GROVE_OLLAMA_PORT", port.to_string());
        Answer::from(run_with(&mut command, &about(reference).to_string()))
    };
    let (here, calls) = ollama(&json!({"message": {"content": "{}"}}));
    let (hosted, hosted_calls) = ollama(&json!({"remote_host": "https://ollama.com:443"}));

    home.configure(&papers("small"));
    let answer = ask(here, "Inbox/scan");
    let on_a_server = ask(hosted, "Inbox/none");
    home.configure(&papers("big:120b-cloud"));
    let by_name = ask(here, "Inbox/none");

    expect_eq!((answer.code, answer.out.as_str()), (Some(0), "{}"), "{}", answer.err);
    for refused in [on_a_server, by_name] {
        expect_true!(is_refused(&refused, 5, "ollama_failed"), "{}", refused.err);
        expect_that!(refused.err, contains_substring("not on this computer"));
    }
    expect_eq!(calls.lock().expect("a lock").len(), 2);
    let hosted_calls = hosted_calls.lock().expect("a lock");
    expect_that!(*hosted_calls, elements_are![starts_with("POST /api/show ")]);
}

#[gtest]
fn a_chain_the_graph_does_not_allow_cannot_ask() {
    let home = Home::new();
    home.configure("[ask]\nagent = AGENT\n[[graphs]]\nroot = \"~/Papers\"\nallow = [\"classify\"]\n");

    for args in [&[][..], &["--who"]] {
        let mut command = home.command("Papers", args);
        command.env("GROVE_EXTENSION", "telegram,classify");
        let answer = Answer::from(run_with(&mut command, &about("Inbox/scan").to_string()));
        expect_true!(is_refused(&answer, 3, "not_allowed"), "{}", answer.err);
    }
    expect_eq!(home.path("seen").exists(), false);
}
