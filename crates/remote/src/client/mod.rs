//! `grove remote`: on the computer that uses graphs of another. All that reaches the other one is here.

mod capture;
mod config;
mod pages;
mod serve;
mod server;
mod state;

use crate::api::{PagePath, Refusal};
use crate::grove::Grove;
use clap::{Args, Parser, Subcommand};
use config::Servers;
use grove_elsewhere::command::Handed;
use grove_elsewhere::name::{graph_root, is_name, split_extension};
use grove_elsewhere::{GIVEN_NAME, GIVEN_SERVER, GIVEN_TOKEN};
use grove_local::own_link;
use grove_pages::app_path::AppPath;
use grove_person::home;
use serde_json::{Value, json};
use server::Server;
use std::io::{IsTerminal, Read, Write};
use std::path::Path;
use std::time::Duration;

/// How long the other computer may take to say how it stands, before it counts as one that can't be reached. `grove`
/// waits five seconds for this program.
const ANSWERS_WITHIN: Duration = Duration::from_secs(4);
/// How long of that is for the extensions there to say how each stands.
const STATUS_WITHIN: Duration = Duration::from_secs(3);

#[derive(Debug, Parser)]
#[command(name = "grove-remote", bin_name = "grove remote", version)]
/// Uses graphs of another computer, where grove share lets this one in.
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Add a computer whose grove share let this one in, with the graphs it gives. Asks for the token, or reads it from
    /// stdin. A name that is there already gets the new address and token.
    Add {
        /// What you call it: letters, digits, - and _. Without it, you are asked.
        name: Option<String>,
        /// Its address, https://…
        address: Option<String>,
    },
    /// Forget a computer, with its token and the entries of its graphs. Nothing changes there.
    Remove { name: String },
    /// Keep its pages at hand on 127.0.0.1, and bring its notices. Runs until stopped.
    Serve,
    /// Print whether each computer can be reached.
    Status,
    /// What grove runs for a graph elsewhere: does what is on stdin.
    #[command(hide = true)]
    Call { server: String, graph: String },
    /// What grove runs to list the graphs of the computer that the environment names.
    #[command(hide = true)]
    Graphs,
    /// What grove runs for an extension elsewhere.
    #[command(hide = true)]
    At {
        extension: String,
        #[command(subcommand)]
        step: Step,
    },
    /// What grove runs to list the extensions elsewhere.
    #[command(hide = true)]
    Extensions {
        #[arg(long)]
        status: bool,
    },
}

#[derive(Debug, Subcommand)]
enum Step {
    /// Print an address of this computer that opens the page.
    Url(Page),
    /// Open the page in the browser.
    Open(Page),
}

#[derive(Debug, Args)]
struct Page {
    /// The page's path, such as `/g/Life`. Without it, the first page.
    #[arg(long, default_value = "/")]
    path: AppPath,
}

#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error("{0}")]
    Said(String),
    /// What a program can tell by its code, as `grove` refuses.
    #[error("{message}")]
    Refused { code: String, message: String },
    #[error("cannot read the input: {0}")]
    Input(std::io::Error),
}

impl Failure {
    fn refused(code: &str, message: String) -> Failure {
        Failure::Refused {
            code: code.to_owned(),
            message,
        }
    }

    /// Prints it as `grove` prints its own, and returns the exit code `grove` has for it.
    fn report(self) -> u8 {
        match self {
            Failure::Refused { code, message } => {
                let exit = match code.as_str() {
                    "not_found" => 4,
                    "invalid_request" => 2,
                    "failed" | "page_down" => 1,
                    _ => 3,
                };
                eprintln!("{}", json!(Refusal { code, message }));
                exit
            }
            other => {
                eprintln!("grove remote: {other}");
                1
            }
        }
    }
}

fn describe() -> Value {
    json!({
        "api": 1,
        "title": "Other computers",
        "about": "Use graphs that are on another computer of yours",
        "scope": "person",
        "serves": true,
        "status": true,
        "needs": [{"config": "servers", "title": "a computer to reach"}],
        "setup": ["add"],
    })
}

/// The address of another computer or of this one as it is kept, or why it isn't one to use.
pub(crate) fn check_address(address: &str) -> Result<String, String> {
    server::check_address(address).map_err(|why| why.to_string())
}

/// Runs the command line and returns its exit code.
pub async fn run() -> u8 {
    if grove_person::command::is_described(describe) {
        return 0;
    }
    let command = Cli::parse().command;
    let done = match Grove::given("grove remote") {
        Err(fault) => Err(Failure::Said(fault.to_string())),
        // Another extension that ran it would get past what its own computer lets it do.
        Ok(_) if std::env::var("GROVE_EXTENSION").as_deref() != Ok(grove_elsewhere::REMOTE) => Err(Failure::refused(
            "not_allowed",
            "another extension may not use what is on another computer".to_owned(),
        )),
        Ok(grove) => execute(command, &grove).await,
    };
    done.unwrap_or_else(Failure::report)
}

async fn execute(command: Command, grove: &Grove) -> Result<u8, Failure> {
    let home = home();
    match command {
        Command::Add { name, address } => add(&home, grove, name, address).await?,
        Command::Remove { name } => remove(&home, grove, &name).await?,
        Command::Serve => serve::serve(&home, grove).await?,
        Command::Status => {
            let line = tell_status(&home, grove).await?;
            println!("{:#}", json!({"attention": 0, "line": line}));
        }
        Command::Graphs => print_given(&home, grove).await?,
        Command::Call { server, graph } => return call(&home, grove, &server, &graph).await,
        Command::At { extension, step } => at(&home, grove, &extension, step).await?,
        Command::Extensions { status } => {
            let rows = list_extensions(&home, grove, status).await?;
            println!("{:#}", Value::from(rows));
        }
    }
    Ok(0)
}

/// The computer that the environment names, whose token is a run's of Upheap's.
fn given() -> Option<Result<Server, Failure>> {
    let read = |name| std::env::var(name).unwrap_or_default();
    let address = Some(read(GIVEN_SERVER)).filter(|address| !address.is_empty())?;
    Some(Server::new(GIVEN_NAME, &address, &read(GIVEN_TOKEN)).map(Server::of_a_run))
}

/// Prints the graphs there as `grove graphs` prints those here.
async fn print_given(home: &Path, grove: &Grove) -> Result<(), Failure> {
    let about = open(home, grove, GIVEN_NAME).await?.about().await?;
    let rows: Vec<_> = about
        .graphs
        .into_iter()
        .map(|name| {
            json!({"name": name, "root": graph_root(GIVEN_NAME, &name), "usable": true, "extensions": [],
                   "server": GIVEN_NAME, "remote_name": name})
        })
        .collect();
    println!("{:#}", Value::from(rows));
    Ok(())
}

/// The server of that name, with its token. When the environment names one, there is no other.
async fn open(home: &Path, grove: &Grove, name: &str) -> Result<Server, Failure> {
    if let Some(server) = given() {
        return server;
    }
    let servers = Servers::read(home)?;
    let address = servers.address(name).ok_or_else(|| {
        let message = format!("there is no server {name} under [remote.servers]. Run grove remote add {name}");
        Failure::refused("not_found", message)
    })?;
    Server::new(name, address, &read_token(grove, name).await?)
}

async fn read_token(grove: &Grove, server: &str) -> Result<String, Failure> {
    let token = grove.print(&["secret", "get", &token_name(server)], None).await;
    let token = token.map_err(|why| {
        let message = format!("the token for {server} can't be read: {why}. Run grove remote add {server} again");
        Failure::refused("not_allowed", message)
    })?;
    Ok(token.trim().to_owned())
}

fn token_name(server: &str) -> String {
    format!("token-{server}")
}

/// Does what `grove` handed over, prints what `grove` printed there, and returns its exit code.
async fn call(home: &Path, grove: &Grove, server: &str, graph: &str) -> Result<u8, Failure> {
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text).map_err(Failure::Input)?;
    let handed: Handed =
        serde_json::from_str(&text).map_err(|_| Failure::Said("grove handed over what can't be read".to_owned()))?;
    let server = open(home, grove, server).await?;
    let ran = match handed {
        Handed::Command(command) => server.run(graph, command).await?,
        Handed::Capture { path, options } => {
            // Asked first, so that a large file isn't sent to be refused.
            let about = server.about().await?;
            if !about.graphs.iter().any(|one| one == graph) {
                let message = format!("there is no graph {graph} for this device on {}", server.name);
                return Err(Failure::refused("not_found", message));
            }
            server.capture(graph, path, options).await?
        }
    };
    let _ = std::io::stderr().write_all(ran.err.as_bytes());
    let mut out = std::io::stdout();
    out.write_all(ran.out.as_bytes())
        .and_then(|()| out.flush())
        .map_err(|e| Failure::Said(format!("cannot print: {e}")))?;
    Ok(ran.code)
}

async fn at(home: &Path, grove: &Grove, name: &str, step: Step) -> Result<(), Failure> {
    let (extension, server) = split_extension(name)
        .ok_or_else(|| Failure::Said(format!("{name:?} isn't an extension on another computer")))?;
    let opens = matches!(step, Step::Open(_));
    let (Step::Url(page) | Step::Open(page)) = step;
    let server = open(home, grove, server).await?;
    let path = server
        .link(
            extension,
            PagePath {
                path: page.path.to_string(),
            },
        )
        .await?;
    let port = state::read_ports(home).get(name).copied();
    let answers = match port {
        Some(port) => tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_ok(),
        None => false,
    };
    let (Some(port), true) = (port, answers) else {
        let message = "the pages of other computers aren't at hand. Turn the service on with grove serve on, or run \
                       grove remote serve";
        return Err(Failure::Said(message.to_owned()));
    };
    let url = format!("http://127.0.0.1:{port}{path}");
    if opens {
        own_link::open(&url).map_err(|fault| Failure::Said(fault.to_string()))?;
        // Not the link, which may sign in.
        println!("Opened {name} in the browser.");
    } else {
        println!("{url}");
    }
    Ok(())
}

/// The extensions of each server. Without `ask`, as `serve` last found them.
async fn list_extensions(home: &Path, grove: &Grove, ask: bool) -> Result<Vec<Value>, Failure> {
    let servers = Servers::read(home)?;
    let mut known = state::read_extensions(home);
    let asked = servers.names().map(|name| async move {
        if !ask {
            return (name, None);
        }
        let answer = tokio::time::timeout(ANSWERS_WITHIN, async {
            let server = open(home, grove, name).await?;
            // One extension there that is slow to say how it stands doesn't make the computer one that can't be reached.
            let (full, plain) = tokio::join!(
                tokio::time::timeout(STATUS_WITHIN, server.extensions(true)),
                server.extensions(false)
            );
            full.unwrap_or(plain)
        })
        .await;
        (
            name,
            Some(answer.unwrap_or_else(|_| Err(server::unreachable(name, "it doesn't answer")))),
        )
    });
    let mut rows = Vec::new();
    for (name, asked) in futures_util::future::join_all(asked).await {
        let found = match asked {
            Some(Ok(rows)) => state::Found { rows, problem: None },
            Some(Err(why)) => state::Found {
                rows: known.remove(name).unwrap_or_default().rows,
                problem: Some(why.to_string()),
            },
            None => known.remove(name).unwrap_or_default(),
        };
        rows.extend(
            found
                .rows
                .into_iter()
                .filter_map(|row| rename(row, name, found.problem.as_deref())),
        );
    }
    Ok(rows)
}

/// The row as it is told here: with the server in its name, without what can only be done there.
fn rename(mut row: Value, server: &str, problem: Option<&str>) -> Option<Value> {
    let fields = row.as_object_mut()?;
    let name = fields.get("name")?.as_str().filter(|name| is_name(name))?.to_owned();
    if let Some(description) = fields.get_mut("description").and_then(Value::as_object_mut) {
        let title = description.get("title").and_then(Value::as_str).unwrap_or(&name);
        let title = format!("{title} ({server})");
        description.insert("title".to_owned(), json!(title));
        for of_there in ["needs", "setup", "actions"] {
            description.insert(of_there.to_owned(), json!([]));
        }
    }
    for of_there in ["missing", "retry_at"] {
        fields.shift_remove(of_there);
    }
    fields.insert("name".to_owned(), json!(format!("{name}@{server}")));
    fields.insert("server".to_owned(), json!(server));
    // What can't be reached is told as such, not as off.
    fields.insert("on".to_owned(), json!(true));
    if let Some(problem) = problem {
        fields.insert("state".to_owned(), json!("unusable"));
        fields.insert("why".to_owned(), json!(problem));
        fields.shift_remove("status");
    }
    Some(row)
}

async fn tell_status(home: &Path, grove: &Grove) -> Result<String, Failure> {
    let servers = Servers::read(home)?;
    let asked = servers.names().map(|name| async move {
        let asked = async { open(home, grove, name).await?.about().await };
        match tokio::time::timeout(ANSWERS_WITHIN, asked).await {
            Ok(Ok(_)) => format!("{name} is connected"),
            Ok(Err(why)) => why.to_string(),
            Err(_) => server::unreachable(name, "it doesn't answer").to_string(),
        }
    });
    let lines = futures_util::future::join_all(asked).await;
    Ok(if lines.is_empty() {
        "No other computer".to_owned()
    } else {
        lines.join("; ")
    })
}

fn ask(question: &str) -> Result<String, Failure> {
    print!("{question}: ");
    std::io::stdout().flush().map_err(Failure::Input)?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).map_err(Failure::Input)?;
    Ok(line.trim().to_owned())
}

async fn add(home: &Path, grove: &Grove, name: Option<String>, address: Option<String>) -> Result<(), Failure> {
    let is_terminal = std::io::stdin().is_terminal();
    if !is_terminal && (name.is_none() || address.is_none()) {
        return Err(Failure::Said("give the computer's name and its address".to_owned()));
    }
    let name = name.map_or_else(|| ask("What you call the other computer, such as home"), Ok)?;
    if !is_name(&name) {
        return Err(Failure::Said(format!(
            "{name:?} isn't a name: letters, digits, - and _"
        )));
    }
    let address = address.map_or_else(|| ask("Its address, https://…"), Ok)?;
    let address = server::check_address(&address)?;
    let token = if is_terminal {
        rpassword::prompt_password("The token that grove share add printed there: ").map_err(Failure::Input)?
    } else {
        ask_silently()?
    };
    let server = Server::new(&name, &address, token.trim())?;
    let about = server.about().await?;
    // Kept only once it was let in.
    grove
        .print(&["secret", "set", &token_name(&name)], Some(token.trim()))
        .await
        .map_err(|why| Failure::Said(format!("the token can't be kept: {why}")))?;
    config::change(home, |document| config::add(document, &name, &address, &about.graphs))?;
    let list = |names: &[String]| {
        if names.is_empty() {
            "none".to_owned()
        } else {
            names.join(", ")
        }
    };
    println!(
        "Added {name}. Its graphs: {}. Its pages: {}.",
        list(&about.graphs),
        list(&about.pages)
    );
    if !about.pages.is_empty() {
        println!("The service brings the pages: grove serve on, if it isn't.");
    }
    Ok(())
}

fn ask_silently() -> Result<String, Failure> {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).map_err(Failure::Input)?;
    Ok(line)
}

async fn remove(home: &Path, grove: &Grove, name: &str) -> Result<(), Failure> {
    if Servers::read(home)?.address(name).is_none() {
        return Err(Failure::refused("not_found", format!("there is no server {name}")));
    }
    grove
        .print(&["secret", "delete", &token_name(name)], None)
        .await
        .map_err(|why| Failure::Said(format!("the token can't be deleted: {why}")))?;
    config::change(home, |document| config::remove(document, name))?;
    state::forget(home, name);
    println!("Forgot {name}. On {name}, grove share remove takes this computer's token back.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn a_row_from_elsewhere_has_the_server_in_its_name_and_nothing_to_do_there() {
        let row = json!({
            "name": "classify", "on": true, "state": "running", "missing": [], "status": {"attention": 2},
            "description": {"title": "Classifier", "page": true, "setup": ["setup"], "actions": [{"title": "Run"}]},
        });

        let told = rename(row.clone(), "home", None).expect("a row");
        expect_eq!(told["name"], "classify@home");
        expect_eq!(told["server"], "home");
        expect_eq!(told["description"]["title"], "Classifier (home)");
        expect_eq!(told["description"]["actions"], json!([]));
        expect_eq!(told["status"]["attention"], 2);

        let lost = rename(row, "home", Some("home can't be reached")).expect("a row");
        expect_eq!(
            (&lost["state"], &lost["why"]),
            (&json!("unusable"), &json!("home can't be reached"))
        );
        expect_eq!(rename(json!({"name": "../x"}), "home", None), None);
    }
}
