//! The `grove` command line: parses the arguments, reads or writes the graph and prints one JSON document.
//!
//! `run` takes its streams so the whole program can be called from a test; `main` only passes the real ones.
//! Every command on a graph but `init` first finishes an `apply` that was interrupted.

#![forbid(unsafe_code)]

mod access;
mod ask;
mod cli;
mod config;
mod elsewhere;
mod extension;
mod extensions;
mod finding;
mod folders;
mod guide;
mod kept;
mod notices;
mod plan;
mod reading;
mod secret;
mod serve;
mod sign_in;
mod state;
mod suggest;
mod watch;

use access::Chain;
use clap::Parser;
use cli::{AtSignIn, Cli, Command, Turn};
use config::{Config, ConfigError, Elsewhere, Models};
use grove_elsewhere::{GIVEN_NAME, name};
use serde::Serialize;
use serde_json::json;
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use typed_graph_core::{ApplyOptions, ApplyRefusal, Edit, Graph, Ref, Refusal};
use typed_graph_files::{
    ApplyError, Capture, ReadError, WriteError, Written, apply_with, capture, find_root, init, read_folder_with,
    read_graph, recover,
};

/// The version of what `grove` gives an extension: the variables it sets and the commands it takes with `--graph`.
const API: &str = "0.1";

/// Runs `grove` and returns its exit code: 0 done, 1 an IO error, 2 a wrong command line, a command that isn't built in
/// and has no extension, or edits that aren't valid, 3 an ambiguous reference, or a query, an `apply` or the use of a
/// graph refused, 4 an unknown reference or secret, 5 an agent that can't be run or failed, 6 a configuration or a graph
/// that can't be read as one. An extension takes the place of `grove`, so then it doesn't return.
pub fn run<I, T>(args: I, input: &mut dyn Read, out: &mut dyn Write, err: &mut dyn Write) -> u8
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(usage) => {
            // Nowhere to report a failure to print the usage.
            let _ = if usage.use_stderr() {
                write!(err, "{}", usage.render())
            } else {
                write!(out, "{}", usage.render())
            };
            return u8::try_from(usage.exit_code()).unwrap_or(2);
        }
    };
    match execute(cli, input, out, err) {
        Ok(()) => 0,
        Err(failure) => report(failure, err),
    }
}

#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error(transparent)]
    Read(#[from] ReadError),
    #[error(transparent)]
    Refused(#[from] Refusal),
    /// An `apply` that was refused, with nothing written.
    #[error(transparent)]
    Rejected(ApplyRefusal),
    #[error(transparent)]
    Write(#[from] WriteError),
    /// For a log, so it names no file: a file's name is a record's.
    #[error("an interrupted change to the graph can't be finished: {0}; any other grove command there says more")]
    Unfinished(String),
    #[error("cannot read the input: {0}")]
    Input(io::Error),
    #[error("the edits are not valid: {0}")]
    Edits(serde_json::Error),
    #[error("the suggestion is not valid: {0}")]
    Suggestion(serde_json::Error),
    #[error("cannot write the result: {0}")]
    Output(io::Error),
    #[error(
        "{name:?} is not a grove command, and there is no grove-{name} beside grove or on the PATH; see grove --help"
    )]
    NoExtension { name: String },
    #[error("cannot run grove-{name}: {source}")]
    Extension { name: String, source: io::Error },
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Ask(#[from] ask::Refused),
    /// What isn't done, for a reason a program can tell by its code.
    #[error("{message}")]
    Denied { code: &'static str, message: String },
    /// What another `grove` said: the service, or the one on the computer that has the graph, or why that can't be asked.
    /// Said as it is, with its exit code.
    #[error("{said}")]
    There { code: u8, said: String },
    #[error("the graph can't be watched: {why}")]
    Unwatched { why: String },
    #[error("the Keychain: {0}")]
    Keychain(String),
    #[error("none of the graphs can be served")]
    NothingServed,
    #[error("starting at sign-in is only built for macOS; have `grove serve` started another way")]
    NoSignIn,
    #[error("launchd doesn't start the service: {why}")]
    NotStarted { why: String },
    #[error("The service isn't on. Turn it on with grove serve on.")]
    NotOn,
    #[error("launchd doesn't stop the service")]
    NotStopped,
    #[error("cannot find the running grove: {0}")]
    OwnPath(io::Error),
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
}

impl From<ApplyError> for Failure {
    fn from(error: ApplyError) -> Failure {
        match error {
            ApplyError::Read(read) => Failure::Read(read),
            ApplyError::Refused(refusal) => Failure::Rejected(refusal),
            ApplyError::Write(write) => Failure::Write(write),
        }
    }
}

/// What kind of failure it is, without the file it is about.
fn name_kind(error: &WriteError) -> String {
    match error {
        WriteError::Io { source, .. } | WriteError::Copy { source, .. } => source.kind().to_string(),
        WriteError::Journal { .. } => "its journal isn't valid".to_owned(),
    }
}

/// Prints the failure to `err` and returns its exit code.
fn report(failure: Failure, err: &mut dyn Write) -> u8 {
    let (code, line) = match &failure {
        Failure::There { code, said } => (*code, said.trim_end().to_owned()),
        Failure::Refused(refusal) => {
            let body = json!({"code": refusal.code(), "message": refusal.to_string()});
            let code = match refusal {
                Refusal::Ambiguous { .. } | Refusal::InvalidQuery { .. } | Refusal::Unsupported { .. } => 3,
                Refusal::NotFound { .. } => 4,
            };
            (code, body.to_string())
        }
        Failure::Rejected(refusal) => {
            // A refusal is plain data, so it always serialises.
            let body = serde_json::to_string(refusal).unwrap_or_default();
            let exit = match refusal.code {
                "not_found" => 4,
                "invalid_edits" => 2,
                _ => 3,
            };
            (exit, body)
        }
        Failure::Denied { code, message } => {
            let exit = match *code {
                "not_found" => 4,
                "invalid_notice" => 2,
                _ => 3,
            };
            (exit, json!({"code": code, "message": message}).to_string())
        }
        Failure::Ask(refused) => {
            let (code, exit) = refused.codes();
            (exit, json!({"code": code, "message": refused.to_string()}).to_string())
        }
        Failure::Edits(_) | Failure::Suggestion(_) | Failure::NoExtension { .. } => (2, format!("grove: {failure}")),
        Failure::NoSignIn => (3, format!("grove: {failure}")),
        Failure::Config(_) | Failure::NothingServed => (6, format!("grove: {failure}")),
        Failure::Write(_)
        | Failure::Unfinished(_)
        | Failure::Input(_)
        | Failure::Extension { .. }
        | Failure::NotStarted { .. }
        | Failure::NotOn
        | Failure::Unwatched { .. }
        | Failure::NotStopped
        | Failure::OwnPath(_)
        | Failure::Keychain(_)
        | Failure::Io { .. } => (1, format!("grove: {failure}")),
        Failure::Read(read) => {
            let code = match read {
                ReadError::NoGraph { .. }
                | ReadError::GraphToml { .. }
                | ReadError::FormatMissing
                | ReadError::FormatUnsupported { .. } => 6,
                ReadError::Io { .. } => 1,
            };
            (code, format!("grove: {failure}"))
        }
        // A reader that stopped early, such as `| head -1`, isn't an error.
        Failure::Output(e) if e.kind() == io::ErrorKind::BrokenPipe => return 0,
        Failure::Output(_) => (1, format!("grove: {failure}")),
    };
    // Nowhere to report a failure to print the error.
    let _ = writeln!(err, "{line}");
    code
}

fn execute(cli: Cli, input: &mut dyn Read, out: &mut dyn Write, err: &mut dyn Write) -> Result<(), Failure> {
    let home = grove_person::home();
    let chain = Chain::given();
    let (command, graph) = (cli.command, cli.graph);
    if elsewhere::is_server_given() && !matches!(command, Command::Guide) {
        return use_given(command, graph, &chain, input, out, err);
    }
    match &command {
        Command::Serve { at_sign_in } => return serve(&home, at_sign_in.as_ref(), out),
        Command::Graphs { folders } => return graphs(&home, &chain, *folders, out),
        Command::Guide => return guide::print(out),
        Command::ReadText { file } => {
            return out
                .write_all(finding::read_text(file).as_bytes())
                .map_err(Failure::Output);
        }
        Command::Extensions { status, change: None } => {
            return print_json(out, &extensions::list(&home, &chain, *status)?);
        }
        Command::Extensions {
            change: Some(change), ..
        } => {
            let turn = |name: &str, on| {
                extensions::turn(&home, &chain, name, on, || match find_graph(&home, graph)? {
                    Place::Here(root) => Ok(root),
                    Place::There(there) => Err(elsewhere::turned_on_there(&there.server)),
                })
            };
            let listed = match change {
                Turn::Enable { name } => turn(name, true),
                Turn::Disable { name } => turn(name, false),
                Turn::Mute { name } => extensions::mute(&home, &chain, name, true),
                Turn::Unmute { name } => extensions::mute(&home, &chain, name, false),
            }?;
            return print_json(out, &listed);
        }
        Command::Secret { step } => return secret::run(step, &chain, input, out),
        Command::Notify => {
            // It is about the graph its extension runs on, when it does.
            let graph = graph.or_else(|| std::env::var_os("GROVE_ROOT").map(PathBuf::from));
            return notices::run(&home, &chain, graph, input);
        }
        Command::Extension(args) => {
            let name = args[0].to_string_lossy();
            if name::split_extension(&name).is_some() {
                return elsewhere::run_page(args, &chain);
            }
            let first = args.get(1).and_then(|arg| arg.to_str());
            if extension::runs_outside(&home, &name, first, graph.is_some())? {
                return run_extension(None, args, &chain);
            }
        }
        _ => {}
    }
    let place = match &command {
        Command::Init { dir } => Place::Here(dir.clone().or(graph).unwrap_or_else(|| PathBuf::from("."))),
        _ => find_graph(&home, graph)?,
    };
    let root = match place {
        Place::Here(root) => root,
        Place::There(there) => return elsewhere::run(&there, command, &chain, input, out, err),
    };
    // Every command from here on is on the graph at `root`, so this is the one place that says who may use it.
    match &command {
        Command::Extension(args) => access::check(&home, &root, &chain.then(&args[0].to_string_lossy()))?,
        _ => access::check(&home, &root, &chain)?,
    }
    if let Command::Init { .. } = command {
        init(&root)?;
        let graph = load(&root)?;
        return print_json(out, &graph.check(graph.resolve(&Ref::parse(""))?, false));
    }
    recover(&root).map_err(|error| match &command {
        // The service runs these, and what they say goes to its log.
        Command::Extension(args) if args.get(1).is_some_and(|first| first == "changed") => {
            Failure::Unfinished(name_kind(&error))
        }
        _ => error.into(),
    })?;
    match command {
        Command::Init { .. }
        | Command::Serve { .. }
        | Command::Graphs { .. }
        | Command::Guide
        | Command::ReadText { .. }
        | Command::Extensions { .. }
        | Command::Secret { .. }
        | Command::Notify => unreachable!("handled before the graph is read"),
        Command::Get { .. }
        | Command::Tree { .. }
        | Command::Describe { .. }
        | Command::Check { .. }
        | Command::Query { .. }
        | Command::Search { .. } => read(&home, &root, command, out, err),
        Command::Watch => watch::print_changes(&root, out),
        Command::Apply {
            dry_run,
            revisions,
            author,
            reason,
            who,
        } => {
            let edits = read_edits(input)?;
            let options = ApplyOptions {
                revisions: revisions.into_iter().collect(),
                dry_run,
                author,
                reason,
                r#as: who.map(Into::into),
            };
            let written = apply_with(&root, &edits, &options, &mut kept::hashes(&home, &root))?;
            print_written(&written, out, err)
        }
        Command::Capture { path, text, note, tell } => {
            // One of the two is there, as the command line has it.
            let what = path.map_or_else(|| Capture::Text(text.unwrap_or_default()), Capture::Path);
            let note = note.as_deref().map(str::trim).filter(|note| !note.is_empty());
            // Where no extension runs, nothing becomes of it by itself. A configuration that can't be read is said elsewhere.
            let is_told = tell
                && Config::read(&home).is_ok_and(|config| {
                    let entries = access::find_entries(&config.graphs, &root);
                    entries.iter().any(|graph| !graph.extensions.is_empty())
                });
            let mut hashes = kept::hashes(&home, &root);
            let captured = capture(&root, &what, note, is_told, &mut hashes)?;
            let graph = Graph::load(read_folder_with(&root, &mut hashes)?.records);
            print_json(out, &graph.view(graph.resolve(&Ref::parse(&captured))?, false))
        }
        Command::Suggest { file, by } => suggest::suggest(&home, &root, &chain, file.as_deref(), by, input, out),
        Command::Suggestions { step } => suggest::settle(&home, &root, step, input, out, err),
        Command::Ask { who: true } => ask::who(&home, &root, out),
        Command::Ask { who: false } => ask::ask(&home, &root, input, out),
        Command::Extension(args) => run_extension(Some(&root), &args, &chain),
    }
}

/// A graph of the configuration, as `grove graphs` tells it.
#[derive(Serialize)]
struct Listed {
    /// What `--graph` takes.
    name: String,
    root: PathBuf,
    usable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    problem: Option<String>,
    /// Those that run on it, as its entry lists them.
    extensions: Vec<String>,
    /// Which models may read it, when that is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    models: Option<Models>,
    /// The agents of Upheap's workers may read it.
    #[serde(skip_serializing_if = "is_false")]
    workers: bool,
    /// What it holds, when that is asked for.
    #[serde(flatten)]
    holds: Option<folders::Holds>,
    /// For one on another computer, its server, and what it is called there.
    #[serde(skip_serializing_if = "Option::is_none")]
    server: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    remote_name: Option<String>,
}

fn is_false(value: &bool) -> bool {
    !value
}

/// Prints the graphs of the configuration that the chain may use, none when there are none. Extensions run where a graph
/// is, so they aren't told of one elsewhere. Whether that can be used isn't asked.
///
/// With `folders`, also what each holds. What prints it may be read by any model, so a graph for local ones is left out.
fn graphs(home: &Path, chain: &Chain, folders: bool, out: &mut dyn Write) -> Result<(), Failure> {
    let config = Config::read(home)?;
    let mut listed: Vec<_> = config
        .graphs
        .iter()
        .filter(|graph| access::find_refusal(&config.graphs, &graph.root, chain).is_none())
        .map(|graph| {
            let mut problem = plan::find_problem(graph);
            // As `grove ask` has it: one entry for the folder that says so is enough.
            let entries = access::find_entries(&config.graphs, &graph.root);
            let models = entries.iter().find_map(|entry| entry.models);
            let mut holds = None;
            if folders && problem.is_none() && models.is_none() {
                match folders::read(home, &graph.root) {
                    Ok(read) => holds = Some(read),
                    Err(failure) => problem = Some(failure.to_string()),
                }
            }
            Listed {
                name: plan::tell_apart(&config.graphs, &graph.root),
                root: graph.root.clone(),
                usable: problem.is_none(),
                problem,
                extensions: graph.extensions.clone(),
                models,
                // One inside it that isn't open would be read with it.
                workers: entries.iter().all(|entry| entry.workers),
                holds,
                server: None,
                remote_name: None,
            }
        })
        .collect();
    if chain.last().is_none() {
        listed.extend(config.elsewhere.iter().map(|graph| Listed {
            name: plan::name_elsewhere(&config, graph),
            root: graph.root().into(),
            usable: true,
            problem: None,
            extensions: Vec::new(),
            models: None,
            workers: false,
            holds: None,
            server: Some(graph.server.clone()),
            remote_name: Some(graph.name.clone()),
        }));
    }
    print_json(out, &listed)
}

/// Does the command on the graphs of the computer that the environment names, which are then all there are: neither the
/// configuration nor a folder here is looked at.
fn use_given(
    command: Command,
    graph: Option<PathBuf>,
    chain: &Chain,
    input: &mut dyn Read,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), Failure> {
    if let Command::Graphs { .. } = command {
        return elsewhere::print_given(chain, out);
    }
    let name = graph.and_then(|graph| graph.into_os_string().into_string().ok());
    let name = name.ok_or_else(|| Failure::Denied {
        code: "not_found",
        message: "name a graph of the other computer with --graph; grove graphs lists them".to_owned(),
    })?;
    let own = name::graph_root(GIVEN_NAME, "");
    let there = Elsewhere {
        server: GIVEN_NAME.to_owned(),
        name: name.strip_prefix(&own).map(str::to_owned).unwrap_or(name),
    };
    elsewhere::run(&there, command, chain, input, out, err)
}

fn serve(home: &Path, at_sign_in: Option<&AtSignIn>, out: &mut dyn Write) -> Result<(), Failure> {
    let line = match at_sign_in {
        None => return serve::serve(home),
        Some(AtSignIn::On) => {
            // So a mistake in it is seen here, not in the log.
            serve::check(home)?;
            let log = sign_in::turn_on(home)?;
            format!(
                "The service is on, also after the next sign-in. What it does is in {}",
                log.display()
            )
        }
        Some(AtSignIn::Status) => {
            #[derive(serde::Serialize)]
            struct Status {
                running: bool,
            }
            let running = sign_in::is_running(home)?;
            return print_json(out, &Status { running });
        }
        Some(AtSignIn::Stop) => {
            sign_in::pause(home)?;
            "The service is stopped.".to_owned()
        }
        Some(AtSignIn::Start) => {
            let log = sign_in::resume(home)?;
            format!("The service is on. What it does is in {}", log.display())
        }
        Some(AtSignIn::Off) if sign_in::turn_off(home)? => "The service is off.".to_owned(),
        Some(AtSignIn::Off) => "The service wasn't on.".to_owned(),
    };
    writeln!(out, "{line}").map_err(Failure::Output)
}

/// Where a graph is.
enum Place {
    Here(PathBuf),
    There(Elsewhere),
}

/// The graph `--graph` names, else the one the current folder is in.
fn find_graph(home: &Path, graph: Option<PathBuf>) -> Result<Place, Failure> {
    match graph {
        Some(dir) => find_named(home, dir),
        None => {
            let here = std::env::current_dir().map_err(|source| ReadError::Io {
                path: PathBuf::from("."),
                source,
            })?;
            Ok(Place::Here(find_root(&here)?))
        }
    }
}

/// The folder given as `--graph`, or, when it is only a name and no graph is there, that of the one configured graph
/// that has the name, be it its folder's or the one `grove graphs` gives it.
fn find_named(home: &Path, dir: PathBuf) -> Result<Place, Failure> {
    if dir.components().count() != 1 || dir.join("graph.toml").is_file() {
        return Ok(Place::Here(dir));
    }
    let config = Config::read(home)?;
    let graphs = &config.graphs;
    let mut named = graphs.iter().map(|graph| &graph.root).filter(|root| {
        root.file_name().is_some_and(|name| name.eq_ignore_ascii_case(&dir))
            || dir.as_os_str().eq_ignore_ascii_case(plan::tell_apart(graphs, root))
    });
    match (named.next(), named.next()) {
        (Some(root), None) => Ok(Place::Here(root.clone())),
        _ => {
            let there = config.elsewhere.iter().find(|graph| {
                let given = dir.as_os_str();
                given == graph.root().as_str() || given.eq_ignore_ascii_case(plan::name_elsewhere(&config, graph))
            });
            Ok(there.map_or(Place::Here(dir), |graph| Place::There(graph.clone())))
        }
    }
}

/// Replaces `grove` with `grove-<name>`, so it only returns when it can't.
fn run_extension(root: Option<&Path>, args: &[OsString], chain: &Chain) -> Result<(), Failure> {
    let name = args[0].to_string_lossy().into_owned();
    let root = root
        .map(|root| {
            std::path::absolute(root).map_err(|source| ReadError::Io {
                path: root.to_path_buf(),
                source,
            })
        })
        .transpose()?;
    let program = extension::find(&name).ok_or_else(|| Failure::NoExtension { name: name.clone() })?;
    let mut command = extension::command(&program, &name, root.as_deref(), chain)?;
    let source = command.args(&args[1..]).exec();
    Err(Failure::Extension { name, source })
}

/// Prints what a command that reads asks for: the service's answer when it runs, else from the folder.
fn read(home: &Path, root: &Path, command: Command, out: &mut dyn Write, err: &mut dyn Write) -> Result<(), Failure> {
    let now = jiff::ZonedDateTime::now();
    let Some(printed) = kept::read(home, root, &command, &now) else {
        return reading::read(home, root, command, now, out, err);
    };
    if printed.code != 0 {
        return Err(Failure::There {
            code: printed.code,
            said: printed.err,
        });
    }
    // What the answer lacks, which is no failure, and neither is that it can't be said.
    let _ = err.write_all(printed.err.as_bytes());
    out.write_all(printed.out.as_bytes()).map_err(Failure::Output)
}

fn load(root: &Path) -> Result<Graph, Failure> {
    Ok(Graph::load(read_graph(root)?))
}

/// The edits: a JSON array on stdin.
fn read_edits(input: &mut dyn Read) -> Result<Vec<Edit>, Failure> {
    let mut text = String::new();
    input.read_to_string(&mut text).map_err(Failure::Input)?;
    serde_json::from_str(&text).map_err(Failure::Edits)
}

/// Prints what an `apply` answers, and says when it isn't committed.
fn print_written(written: &Written, out: &mut dyn Write, err: &mut dyn Write) -> Result<(), Failure> {
    if let Some(why) = &written.uncommitted {
        // The change is written, so a failure to say so isn't one.
        let _ = writeln!(err, "grove: the change is written but not committed: {why}");
    }
    print_json(out, &written.applied)
}

/// Writes one JSON document, pretty-printed with a two-space indent, and a newline.
fn print_json(out: &mut dyn Write, value: &impl serde::Serialize) -> Result<(), Failure> {
    serde_json::to_writer_pretty(&mut *out, value).map_err(|e| Failure::Output(e.into()))?;
    writeln!(out).map_err(Failure::Output)
}
