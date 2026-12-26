//! `upheap`, the command-line client of Upheap: add, show, edit, move and list a heap's items, list, add and edit its
//! tags, add a heap, pick a default one, and print a guide to all of it.
//!
//! It is a thin client of the HTTP API, like the web app: it never ranks, checks permissions or works out labels,
//! and it reads and writes the API's own types from `api_types`.
//!
//! The binary gathers its environment once ([`Deps::system`]) and calls [`run`]; tests call [`run`] with their own
//! [`Deps`]: an in-memory token store and buffers for the output.

mod agent;
mod auth;
mod client;
mod commands;
mod config;
mod error;
mod lookup;
mod output;

use std::ffi::OsString;
use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use clap::{CommandFactory, Parser, Subcommand};
use reqwest::Url;

pub use crate::agent::{
    Access, AgentTools, Interrupt, ListenForInterrupts, Machine, PullRequestError, PullRequests, SignIn, SignedIn,
    SystemMachine, SystemTools, TokenInSight, Tool, ToolError, ToolReport, ToolStart, UsageLimit, WorkDeps,
};
pub use crate::auth::{KeychainStore, TokenStore, TokenStoreError};
pub use crate::client::HttpClients;
use crate::client::{ApiClient, Credential};
use crate::commands::{SharedArgs, UsageError};
use crate::config::SettingError;
pub use crate::config::{ConfigError, ConfigFile, create_private_dir, open_private_log, update_config};
pub use crate::error::CliError;
use crate::output::{Mode, Output};

/// Tells the time now.
pub type Clock = Arc<dyn Fn() -> jiff::Timestamp + Send + Sync>;

/// Everything a run of the CLI takes from outside: the environment, where the local token is kept, stdin, and the two
/// output streams.
pub struct Deps {
    pub env: Environment,
    pub tokens: Arc<dyn TokenStore>,
    /// Read only by `--description -` and `--context-file -`.
    pub stdin: Box<dyn Read + Send>,
    pub stdout: Box<dyn Write + Send>,
    pub stderr: Box<dyn Write + Send>,
    /// The time now. Read whenever a time is printed in a command that runs long.
    pub clock: Clock,
    /// What `upheap work run` takes from outside: the agent tools, interruptions and waits.
    pub work: WorkDeps,
    /// The HTTP clients every request goes out on.
    pub http: HttpClients,
}

/// The environment, read once at startup.
#[derive(Clone, Debug)]
pub struct Environment {
    /// `UPHEAP_SERVER`.
    pub server: Option<String>,
    /// `UPHEAP_HEAP`.
    pub heap: Option<String>,
    /// `UPHEAP_RUN`: the run an agent writes in. Sent as `Upheap-Run` with every request.
    pub run: Option<String>,
    /// `UPHEAP_REVIEW`: the run whose review an agent writes in. Sent as `Upheap-Review` with every request.
    pub review: Option<String>,
    /// `UPHEAP_TOKEN`, trimmed: a personal token, which every command then uses.
    pub token: Option<String>,
    /// Whether `NO_COLOR` is set to something.
    pub no_color: bool,
    pub stdout_is_terminal: bool,
    pub stderr_is_terminal: bool,
    /// The machine's IANA timezone, sent as `Time-Zone`. `None` when it can't be told, and the server uses UTC.
    pub time_zone: Option<String>,
    /// Where the config file is: `upheap` in the platform's config directory. `None` on a
    /// platform without one.
    pub config_dir: Option<PathBuf>,
    /// The machine's hostname, which names its agent. `None` when it can't be read.
    pub hostname: Option<String>,
    /// The port of the local Upheap server that `grove upheap setup` names in the person's configuration, or `None`
    /// when there is no `[upheap]` table. The owner's token is for that server only.
    pub local_server_port: Option<u16>,
    /// The current directory at startup. In a run, file flags and a document's images read only under it. `None`
    /// when it can't be read, and a run then reads no file but stdin.
    pub working_dir: Option<PathBuf>,
    /// When the command started.
    pub now: jiff::Timestamp,
}

impl Environment {
    /// Reads the process's environment, the system timezone and hostname, the clock and the config directory.
    pub fn read() -> Self {
        let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        Self {
            server: var("UPHEAP_SERVER"),
            heap: var("UPHEAP_HEAP"),
            run: var("UPHEAP_RUN"),
            review: var("UPHEAP_REVIEW"),
            token: var("UPHEAP_TOKEN")
                .map(|token| token.trim().to_owned())
                .filter(|token| !token.is_empty()),
            no_color: var("NO_COLOR").is_some(),
            stdout_is_terminal: std::io::stdout().is_terminal(),
            stderr_is_terminal: std::io::stderr().is_terminal(),
            time_zone: jiff::tz::TimeZone::system().iana_name().map(str::to_owned),
            config_dir: dirs::config_dir().map(|dir| dir.join("upheap")),
            hostname: whoami::hostname().ok(),
            local_server_port: config::local_server_port_in_environment(),
            working_dir: std::env::current_dir().ok(),
            now: jiff::Timestamp::now(),
        }
    }
}

impl Deps {
    /// The real thing: the process's environment, the OS keychain, stdin, stdout and stderr.
    pub fn system() -> Self {
        Self {
            env: Environment::read(),
            tokens: Arc::new(KeychainStore),
            stdin: Box::new(std::io::stdin()),
            stdout: Box::new(std::io::stdout()),
            stderr: Box::new(std::io::stderr()),
            clock: Arc::new(jiff::Timestamp::now),
            work: WorkDeps::system(),
            http: HttpClients::default(),
        }
    }
}

#[derive(Parser)]
#[command(
    name = "upheap",
    version,
    about = "Upheap from the terminal: a heap's items and tags, and heaps.",
    after_help = "Environment:\n  \
        UPHEAP_SERVER  The server's address\n  \
        UPHEAP_HEAP    The heap to work in\n  \
        UPHEAP_RUN     The run an agent writes in\n  \
        UPHEAP_REVIEW  The run whose review an agent writes in\n  \
        UPHEAP_TOKEN   A personal token made on the web app's Account page (`grove upheap open` opens it); for the\n                 \
        local server `grove upheap setup` keeps one, which is used when this is unset. For `work run`, a\n                 \
        worker's token from the Agents page"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Items in a heap
    #[command(subcommand)]
    Item(ItemCommand),
    /// A task's steps
    #[command(subcommand)]
    Step(StepCommand),
    /// Questions and requests on an item
    #[command(subcommand)]
    Question(QuestionCommand),
    /// Comments on an item
    #[command(subcommand)]
    Comment(CommentCommand),
    /// Documents on an item: publish, revise and read
    #[command(subcommand)]
    Doc(DocCommand),
    /// Tags in a heap
    #[command(subcommand)]
    Tag(TagCommand),
    /// What agents work on: the queue, and a run's end
    #[command(subcommand)]
    Work(WorkCommand),
    /// Your heaps, and the default one
    #[command(subcommand)]
    Heap(HeapCommand),
    /// How to use this tool, in one read
    #[command(subcommand)]
    Guide(GuideCommand),
}

#[derive(Subcommand)]
enum ItemCommand {
    /// Add an item
    Add(commands::item::add::AddArgs),
    /// The ranked list, or closed items with --closed
    List(commands::item::list::ListArgs),
    /// Find items by title or key in every heap you can use, open and closed
    Search(commands::item::search::SearchArgs),
    /// One item in full, and with --history what happened to it
    Show(commands::item::show::ShowArgs),
    /// Change an item's fields
    Edit(commands::item::edit::EditArgs),
    /// Move an item to in progress
    Start(commands::ItemArgs),
    /// Move an item to blocked, optionally naming what it waits for
    Block(commands::item::state::BlockArgs),
    /// Close an item as done
    Done(commands::ItemArgs),
    /// Close an item as won't do
    Wontdo(commands::ItemArgs),
    /// Move an item back to open, from any state
    Reopen(commands::ItemArgs),
    /// Make a note a task, in place: it keeps its key, age and history
    ToTask(commands::ItemArgs),
    /// Close a note as became, once items are made from it with `item add --from`
    Became(commands::ItemArgs),
    /// Make a note a step of an existing task in its heap, and close the note as became
    ToStep(commands::item::to_step::ToStepArgs),
    /// Move one or several items to another heap, of any team you may edit items in, with their context, steps,
    /// questions and history
    Move(commands::item::move_item::MoveArgs),
    /// Place an item right above or below another in its heap's list, or put it back where its fields put it. Its
    /// fields don't change
    Place(commands::item::place::PlaceArgs),
    /// Send an item to an agent: to its next stable state, or on until done with --all-the-way
    Send(commands::item::turn::SendArgs),
    /// Take an item back from the agent that has it; what the agent changed stays
    TakeBack(commands::ItemArgs),
}

#[derive(Subcommand)]
enum StepCommand {
    /// Add a step to a task
    Add(commands::step::add::AddArgs),
    /// Tick a step
    Tick(commands::step::state::StepArgs),
    /// Drop a step: it stays, shown as dropped
    Drop(commands::step::state::StepArgs),
    /// Reopen a ticked or dropped step: put it back to open
    Reopen(commands::step::state::StepArgs),
    /// Change a step's title or context
    Edit(commands::step::edit::EditArgs),
    /// Move a step to another place in its task; it keeps its number
    Move(commands::step::move_step::MoveArgs),
}

#[derive(Subcommand)]
enum QuestionCommand {
    /// List the questions, requests, reviews and done proposals that wait for you, across your heaps, most important
    /// first
    List(commands::question::list::ListArgs),
    /// Ask a question on an item, to be answered in free text or by picking a choice
    Ask(commands::question::ask::AskArgs),
    /// Ask for something to do on an item; it is replied to with Done or Can't be done
    Request(commands::question::ask::RequestArgs),
    /// Ask the person to review work at a link, as an agent doing a task; it is replied to with Approved or Changes
    /// asked
    Review(commands::question::ask::ReviewArgs),
    /// Ask the person to review a document's latest version, as an agent doing a task; they answer on the
    /// document's page with Approve or Request changes and comments
    DocReview(commands::question::ask::DocReviewArgs),
    /// Propose closing a task as done, as an agent doing it; the person replies Close as done or Not yet
    ProposeDone(commands::question::ask::ProposeDoneArgs),
    /// Reply to a question, a request, a review, a document review or a done proposal on an item, or change the
    /// reply of an answered one
    Reply(commands::question::reply::ReplyArgs),
}

#[derive(Subcommand)]
enum CommentCommand {
    /// Add a comment to an item: what you learn, decide or did, without touching its context
    Add(commands::comment::add::AddArgs),
    /// The comments on an item, oldest first
    List(commands::ItemArgs),
}

#[derive(Subcommand)]
enum DocCommand {
    /// Publish a document on an item, as its version 1, and print its link
    Add(commands::doc::add::AddArgs),
    /// Publish the next version of a document, and print its link
    Revise(commands::doc::revise::ReviseArgs),
    /// Read a version of a document: the latest unless --version says
    Show(commands::doc::show::ShowArgs),
    /// What changed between two versions of a document: the latest and the one before unless --from and --to say
    Diff(commands::doc::diff::DiffArgs),
    /// The documents on an item. A comment counts as new when it came after the latest version was published
    List(commands::ItemArgs),
    /// The comments on a document, in threads
    Comments(commands::doc::comments::CommentsArgs),
    /// Comment on a document, on one of its blocks or on the whole of it
    Comment(commands::doc::comment::CommentArgs),
    /// Reply in the thread of a comment on a document
    Reply(commands::doc::reply::ReplyArgs),
}

#[derive(Subcommand)]
enum TagCommand {
    /// The heap's tags and its team's
    List(commands::tag::list::ListArgs),
    /// Add a tag to a heap, or with --team to a team
    Add(commands::tag::add::AddArgs),
    /// Rename a tag or change its description
    Edit(commands::tag::edit::EditArgs),
    /// Make a heap's tag a team tag, which every heap of the team has
    Promote(commands::tag::promote::PromoteArgs),
}

#[derive(Subcommand)]
enum WorkCommand {
    /// The item an agent would work on next, without taking it
    Next(commands::work::QueueArgs),
    /// The agents' whole queue, in order, with why each item is there
    Queue(commands::work::QueueArgs),
    /// What the agents reached in the last 30 days, newest first
    Log(commands::work::log::LogArgs),
    /// Take the next item and start a run on it
    Claim(commands::work::QueueArgs),
    /// The heaps this host takes work from
    Heaps(commands::work::heaps::HeapsListArgs),
    /// Add a heap to the heaps this host takes work from
    Accept(commands::work::heaps::AcceptArgs),
    /// Take a heap out of the heaps this host takes work from
    Leave(commands::work::heaps::LeaveArgs),
    /// Work the queue: claim an item, start an agent tool on it, record how the run ended, and go on
    Run(commands::work::run::RunArgs),
    /// Say the run reached the turn's goal (needs UPHEAP_RUN)
    Reached(commands::work::reached::ReachedArgs),
    /// Give the turn back: there was nothing to do for its goal (needs UPHEAP_RUN)
    HandBack(commands::work::hand_back::HandBackArgs),
    /// End the run to wait on its own pull request: the item comes back on a comment, a failed check, a merge conflict, a merge or a close (needs UPHEAP_RUN)
    Watch(commands::work::watch::WatchArgs),
    /// End the run and record what it cost (needs UPHEAP_RUN)
    Finish(commands::work::finish::FinishArgs),
    /// Start the review of a run that ended: a short second pass that may add items linked to it
    ReviewStart(commands::work::review_start::ReviewStartArgs),
    /// Finish the review of a run, and record what it cost and left
    ReviewFinish(commands::work::review_finish::ReviewFinishArgs),
}

#[derive(Subcommand)]
enum HeapCommand {
    /// Add a heap to a team
    Add(commands::heap::add::AddArgs),
    /// Every heap you can use, by team
    List(commands::heap::list::ListArgs),
    /// Make a heap the default for commands that work in one
    Use(commands::heap::use_heap::UseArgs),
    /// A heap's name, weights and context
    Show(commands::heap::HeapNameArgs),
    /// Write or clear a heap's context
    Edit(commands::heap::edit::EditArgs),
    /// Suggest a change to a heap's context or links, for the person to accept or not (in a run or its review)
    Suggest(commands::heap::suggest::SuggestArgs),
    /// Change a heap's ranking weights in one save
    Weights(commands::heap::weights::WeightsArgs),
    Priority(commands::heap::priority::PriorityArgs),
    /// Archive a heap, read-only for everyone; with --with-descendants, the heaps under it too
    Archive(commands::heap::archive::ArchiveArgs),
    /// Make an archived heap writable again, with the heaps archived with it
    Unarchive(commands::heap::HeapNameArgs),
}

#[derive(Subcommand)]
enum GuideCommand {
    /// Every command with its arguments and flags, and instructions for agents
    Show(commands::guide::show::ShowArgs),
}

impl Command {
    /// Whether a run's own commands show it the person's new comments first: not `guide`, not `work claim` and
    /// `work run`, which refuse inside a run, not `work finish`, which the loop sends after the tool exited, and not
    /// the commands that end the run, which the server refuses while a comment is unshown (and that refusal shows it).
    fn shows_new_comments(&self) -> bool {
        !matches!(
            self,
            Self::Guide(_)
                | Self::Work(
                    WorkCommand::Claim(_)
                        | WorkCommand::Run(_)
                        | WorkCommand::Finish(_)
                        | WorkCommand::ReviewStart(_)
                        | WorkCommand::ReviewFinish(_)
                        | WorkCommand::Reached(_)
                        | WorkCommand::HandBack(_)
                        | WorkCommand::Watch(_)
                )
                | Self::Item(ItemCommand::Became(_) | ItemCommand::ToStep(_))
                | Self::Question(
                    QuestionCommand::Ask(_)
                        | QuestionCommand::Request(_)
                        | QuestionCommand::Review(_)
                        | QuestionCommand::DocReview(_)
                        | QuestionCommand::ProposeDone(_)
                )
        )
    }

    /// The flags every command that talks to the server takes. `None` for one that doesn't.
    fn shared(&self) -> Option<&SharedArgs> {
        Some(match self {
            Self::Item(ItemCommand::Add(args)) => &args.heap.shared,
            Self::Item(ItemCommand::List(args)) => &args.heap.shared,
            Self::Item(ItemCommand::Search(args)) => &args.shared,
            Self::Item(ItemCommand::Show(args)) => &args.heap.shared,
            Self::Item(ItemCommand::Edit(args)) => &args.heap.shared,
            Self::Item(
                ItemCommand::Start(args)
                | ItemCommand::Done(args)
                | ItemCommand::Wontdo(args)
                | ItemCommand::Reopen(args)
                | ItemCommand::ToTask(args)
                | ItemCommand::Became(args),
            ) => &args.heap.shared,
            Self::Item(ItemCommand::Block(args)) => &args.state.heap.shared,
            Self::Item(ItemCommand::ToStep(args)) => &args.state.heap.shared,
            Self::Item(ItemCommand::Move(args)) => &args.heap.shared,
            Self::Item(ItemCommand::Place(args)) => &args.heap.shared,
            Self::Item(ItemCommand::Send(args)) => &args.heap.shared,
            Self::Item(ItemCommand::TakeBack(args)) => &args.heap.shared,
            Self::Step(StepCommand::Add(args)) => &args.heap.shared,
            Self::Step(StepCommand::Tick(args) | StepCommand::Drop(args) | StepCommand::Reopen(args)) => {
                &args.heap.shared
            }
            Self::Step(StepCommand::Edit(args)) => &args.heap.shared,
            Self::Step(StepCommand::Move(args)) => &args.heap.shared,
            Self::Question(QuestionCommand::List(args)) => &args.shared,
            Self::Question(QuestionCommand::Ask(args)) => &args.heap.shared,
            Self::Question(QuestionCommand::Request(args)) => &args.heap.shared,
            Self::Question(QuestionCommand::Review(args)) => &args.heap.shared,
            Self::Question(QuestionCommand::DocReview(args)) => &args.heap.shared,
            Self::Question(QuestionCommand::ProposeDone(args)) => &args.heap.shared,
            Self::Comment(CommentCommand::Add(args)) => &args.heap.shared,
            Self::Comment(CommentCommand::List(args)) => &args.heap.shared,
            Self::Doc(DocCommand::Add(args)) => &args.heap.shared,
            Self::Doc(DocCommand::Revise(args)) => &args.heap.shared,
            Self::Doc(DocCommand::Show(args)) => &args.heap.shared,
            Self::Doc(DocCommand::Diff(args)) => &args.heap.shared,
            Self::Doc(DocCommand::List(args)) => &args.heap.shared,
            Self::Doc(DocCommand::Comments(args)) => &args.heap.shared,
            Self::Doc(DocCommand::Comment(args)) => &args.heap.shared,
            Self::Doc(DocCommand::Reply(args)) => &args.heap.shared,
            Self::Question(QuestionCommand::Reply(args)) => &args.heap.shared,
            Self::Tag(TagCommand::List(args)) => &args.heap.shared,
            Self::Tag(TagCommand::Add(args)) => &args.heap.shared,
            Self::Tag(TagCommand::Edit(args)) => &args.heap.shared,
            Self::Tag(TagCommand::Promote(args)) => &args.heap.shared,
            Self::Heap(HeapCommand::Add(args)) => &args.shared,
            Self::Work(WorkCommand::Next(args)) => &args.shared,
            Self::Work(WorkCommand::Queue(args)) => &args.shared,
            Self::Work(WorkCommand::Log(args)) => &args.shared,
            Self::Work(WorkCommand::Claim(args)) => &args.shared,
            Self::Work(WorkCommand::Heaps(args)) => &args.shared,
            Self::Work(WorkCommand::Accept(args)) => &args.shared,
            Self::Work(WorkCommand::Leave(args)) => &args.shared,
            Self::Work(WorkCommand::Run(args)) => &args.shared,
            Self::Work(WorkCommand::Reached(args)) => &args.shared,
            Self::Work(WorkCommand::HandBack(args)) => &args.shared,
            Self::Work(WorkCommand::Watch(args)) => &args.shared,
            Self::Work(WorkCommand::Finish(args)) => &args.shared,
            Self::Work(WorkCommand::ReviewStart(args)) => &args.shared,
            Self::Work(WorkCommand::ReviewFinish(args)) => &args.shared,
            Self::Heap(HeapCommand::List(args)) => &args.shared,
            Self::Heap(HeapCommand::Use(args)) => &args.shared,
            Self::Heap(HeapCommand::Show(args)) => &args.shared,
            Self::Heap(HeapCommand::Edit(args)) => &args.shared,
            Self::Heap(HeapCommand::Suggest(args)) => &args.heap.shared,
            Self::Heap(HeapCommand::Weights(args)) => &args.shared,
            Self::Heap(HeapCommand::Priority(args)) => &args.shared,
            Self::Heap(HeapCommand::Archive(args)) => &args.shared,
            Self::Heap(HeapCommand::Unarchive(args)) => &args.shared,
            Self::Guide(GuideCommand::Show(_)) => return None,
        })
    }
}

/// Runs the command `args` (the program name first) with `deps`, and returns its exit code.
pub async fn run<I, T>(args: I, deps: Deps) -> ExitCode
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let Deps {
        env,
        tokens,
        stdin,
        mut stdout,
        mut stderr,
        clock,
        work,
        http,
    } = deps;
    let color = env.stdout_is_terminal && !env.no_color;
    // An agent writes in a review as in a run, so its errors get the hints for an agent too.
    let in_run = env.run.is_some() || env.review.is_some();
    let has_env_token = env.token.is_some();
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(err) => {
            let text = if color {
                err.render().ansi().to_string()
            } else {
                err.render().to_string()
            };
            let stream = if err.use_stderr() { &mut stderr } else { &mut stdout };
            // Nowhere left to report a failure to write the usage.
            let _ = write!(stream, "{text}");
            return ExitCode::from(u8::try_from(err.exit_code()).unwrap_or(2));
        }
    };
    let mode = match cli.command.shared() {
        Some(shared) if shared.json => Mode::Json,
        Some(shared) if shared.quiet => Mode::Quiet,
        _ => Mode::Human,
    };
    let mut out = Output::new(stdout, stderr, mode, color).on_terminals(env.stdout_is_terminal, env.stderr_is_terminal);
    let result = match cli.command {
        // Before the config file is read, so the guide can be read on a machine where nothing is set up yet.
        Command::Guide(GuideCommand::Show(_)) => {
            commands::guide::show::run(&Cli::command(), &mut out).map_err(CliError::from)
        }
        command => match load_app(env, tokens, stdin, clock, http) {
            // Before any request, so a bad run ID is told of once, not as a refusal.
            Ok(app) => match check_run_env(&app.env).and_then(|()| check_server_flag(&command, &app, has_env_token)) {
                Ok(()) => match command.shared() {
                    Some(shared) if command.shows_new_comments() => {
                        match commands::work::news::show_new_comments(&app, shared, &mut out).await {
                            Ok(()) => dispatch(command, &app, work, &mut out).await,
                            Err(err) => Err(err),
                        }
                    }
                    _ => dispatch(command, &app, work, &mut out).await,
                },
                Err(err) => Err(err.into()),
            },
            Err(err) => Err(err.into()),
        },
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        // The reader went away, as `| head` does once it has its lines: nothing more to say, and nobody to say it to.
        Err(CliError::Output(err)) if err.kind() == std::io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(err) => {
            let err = if has_env_token { err.refused_env_token() } else { err };
            report(&err, &mut out, in_run);
            ExitCode::from(err.exit_code())
        }
    }
}

/// Where the credential for a server comes from, tried in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CredentialSource {
    /// `UPHEAP_TOKEN`.
    Env,
    /// The owner's token that `grove upheap setup` keeps in the keychain, for a server on this machine.
    LocalToken,
    /// None: the server isn't the local one.
    Nothing,
}

/// The first place to look for the credential for `server`: the token in the environment, else the local server's token
/// when `server` is on this machine's loopback address at the port of the local server (`local_port`, which is none
/// when the person has none), else none. Any other server on the loopback is somebody else's program.
fn credential_source(has_env_token: bool, server: &Url, local_port: Option<u16>) -> CredentialSource {
    // A URL's host is lowercased, and an IPv6 address keeps its brackets.
    let on_loopback = matches!(server.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"))
        && local_port.is_some_and(|port| server.port_or_known_default() == Some(port));
    if has_env_token {
        CredentialSource::Env
    } else if on_loopback {
        CredentialSource::LocalToken
    } else {
        CredentialSource::Nothing
    }
}

/// `UPHEAP_RUN`, when set, must be a run ID.
fn check_run_env(env: &Environment) -> Result<(), UsageError> {
    match &env.run {
        Some(run) if uuid::Uuid::parse_str(run).is_err() => Err(UsageError::BadRunEnv),
        _ => Ok(()),
    }
}

/// A `--server` that would take a credential elsewhere. `UPHEAP_TOKEN` is sent only to the server `UPHEAP_SERVER` or
/// the config file names, as it never rotates and can do anything its owner can. Inside a run, every command talks
/// only to `UPHEAP_SERVER`, so an agent can't be talked into reaching another server. A review is held to the same rule as a run, since an agent runs there.
fn check_server_flag(command: &Command, app: &App, has_env_token: bool) -> Result<(), UsageError> {
    let Some(flag) = command.shared().and_then(|shared| shared.server.as_deref()) else {
        return Ok(());
    };
    // A flag that isn't a server address fails as such in the command, before any request.
    let Ok(wanted) = config::resolve_server(Some(flag), None, None) else {
        return Ok(());
    };
    let same = |own: Option<Url>| own.is_some_and(|own| config::server_key(&own) == config::server_key(&wanted));
    let server = flag.to_owned();
    if app.env.run.is_some() || app.env.review.is_some() {
        let own = app
            .env
            .server
            .as_deref()
            .map(|env| config::resolve_server(Some(env), None, None));
        if !same(own.and_then(Result::ok)) {
            return Err(UsageError::ServerNotRuns { server });
        }
    }
    if has_env_token {
        let own = config::resolve_server(None, app.env.server.as_deref(), app.config.server.as_deref());
        if !same(own.ok()) {
            return Err(UsageError::ServerNotTokens { server });
        }
    }
    Ok(())
}

fn load_app(
    env: Environment,
    tokens: Arc<dyn TokenStore>,
    stdin: Box<dyn Read + Send>,
    clock: Clock,
    http: HttpClients,
) -> Result<App, ConfigError> {
    let config = match &env.config_dir {
        Some(dir) => config::load_config(dir)?,
        None => ConfigFile::default(),
    };
    Ok(App {
        env,
        tokens,
        stdin: Arc::new(Mutex::new(stdin)),
        config,
        clock,
        http,
        worker_token: OnceLock::new(),
    })
}

/// The document commands, apart from [`dispatch`] to keep its frame small: in a debug build each arm's future adds to
/// it, and the golden path test runs it on a thread with a 2 MiB stack, which it overflowed with these arms in it.
async fn run_doc(command: DocCommand, app: &App, out: &mut Output) -> Result<(), CliError> {
    match command {
        DocCommand::Add(args) => commands::doc::add::run(args, app, out).await,
        DocCommand::Revise(args) => commands::doc::revise::run(args, app, out).await,
        DocCommand::Show(args) => commands::doc::show::run(args, app, out).await,
        DocCommand::Diff(args) => commands::doc::diff::run(args, app, out).await,
        DocCommand::List(args) => commands::doc::list::run(args, app, out).await,
        DocCommand::Comments(args) => commands::doc::comments::run(args, app, out).await,
        DocCommand::Comment(args) => commands::doc::comment::run(args, app, out).await,
        DocCommand::Reply(args) => commands::doc::reply::run(args, app, out).await,
    }
}

async fn dispatch(command: Command, app: &App, work: WorkDeps, out: &mut Output) -> Result<(), CliError> {
    use commands::item::state::{StateVerb, run_block, run_verb};
    use commands::step::state::{StepVerb, run_verb as run_step_verb};
    match command {
        Command::Item(ItemCommand::Add(args)) => commands::item::add::run(args, app, out).await,
        Command::Item(ItemCommand::List(args)) => commands::item::list::run(args, app, out).await,
        Command::Item(ItemCommand::Search(args)) => commands::item::search::run(args, app, out).await,
        Command::Item(ItemCommand::Show(args)) => commands::item::show::run(args, app, out).await,
        Command::Item(ItemCommand::Edit(args)) => commands::item::edit::run(args, app, out).await,
        Command::Item(ItemCommand::Start(args)) => run_verb(StateVerb::Start, args, app, out).await,
        Command::Item(ItemCommand::Block(args)) => run_block(args, app, out).await,
        Command::Item(ItemCommand::Done(args)) => run_verb(StateVerb::Done, args, app, out).await,
        Command::Item(ItemCommand::Wontdo(args)) => run_verb(StateVerb::WontDo, args, app, out).await,
        Command::Item(ItemCommand::Reopen(args)) => run_verb(StateVerb::Reopen, args, app, out).await,
        Command::Item(ItemCommand::ToTask(args)) => commands::item::to_task::run(args, app, out).await,
        Command::Item(ItemCommand::Became(args)) => commands::item::became::run(args, app, out).await,
        Command::Item(ItemCommand::ToStep(args)) => commands::item::to_step::run(args, app, out).await,
        Command::Item(ItemCommand::Move(args)) => commands::item::move_item::run(args, app, out).await,
        Command::Item(ItemCommand::Place(args)) => commands::item::place::run(args, app, out).await,
        Command::Item(ItemCommand::Send(args)) => commands::item::turn::run_send(args, app, out).await,
        Command::Item(ItemCommand::TakeBack(args)) => commands::item::turn::run_take_back(args, app, out).await,
        Command::Step(StepCommand::Add(args)) => commands::step::add::run(args, app, out).await,
        Command::Step(StepCommand::Tick(args)) => run_step_verb(StepVerb::Tick, args, app, out).await,
        Command::Step(StepCommand::Drop(args)) => run_step_verb(StepVerb::Drop, args, app, out).await,
        Command::Step(StepCommand::Reopen(args)) => run_step_verb(StepVerb::Reopen, args, app, out).await,
        Command::Step(StepCommand::Edit(args)) => commands::step::edit::run(args, app, out).await,
        Command::Step(StepCommand::Move(args)) => commands::step::move_step::run(args, app, out).await,
        Command::Question(QuestionCommand::List(args)) => commands::question::list::run_list(args, app, out).await,
        Command::Question(QuestionCommand::Ask(args)) => commands::question::ask::run_ask(args, app, out).await,
        Command::Question(QuestionCommand::Request(args)) => commands::question::ask::run_request(args, app, out).await,
        Command::Question(QuestionCommand::Review(args)) => commands::question::ask::run_review(args, app, out).await,
        Command::Question(QuestionCommand::DocReview(args)) => {
            commands::question::ask::run_doc_review(args, app, out).await
        }
        Command::Question(QuestionCommand::ProposeDone(args)) => {
            commands::question::ask::run_propose_done(args, app, out).await
        }
        Command::Comment(CommentCommand::Add(args)) => commands::comment::add::run(args, app, out).await,
        Command::Comment(CommentCommand::List(args)) => commands::comment::list::run(args, app, out).await,
        Command::Doc(command) => run_doc(command, app, out).await,
        Command::Question(QuestionCommand::Reply(args)) => commands::question::reply::run_reply(args, app, out).await,
        Command::Tag(TagCommand::List(args)) => commands::tag::list::run(args, app, out).await,
        Command::Tag(TagCommand::Add(args)) => commands::tag::add::run(args, app, out).await,
        Command::Tag(TagCommand::Edit(args)) => commands::tag::edit::run(args, app, out).await,
        Command::Tag(TagCommand::Promote(args)) => commands::tag::promote::run(args, app, out).await,
        Command::Heap(HeapCommand::Add(args)) => commands::heap::add::run(args, app, out).await,
        Command::Work(WorkCommand::Next(args)) => commands::work::next::run(args, app, out).await,
        Command::Work(WorkCommand::Queue(args)) => commands::work::queue::run(args, app, out).await,
        Command::Work(WorkCommand::Log(args)) => commands::work::log::run(args, app, out).await,
        Command::Work(WorkCommand::Claim(args)) => commands::work::claim::run(args, app, out).await,
        Command::Work(WorkCommand::Heaps(args)) => commands::work::heaps::list(args, app, out).await,
        Command::Work(WorkCommand::Accept(args)) => commands::work::heaps::accept(args, app, out).await,
        Command::Work(WorkCommand::Leave(args)) => commands::work::heaps::leave(args, app, out).await,
        Command::Work(WorkCommand::Run(args)) => commands::work::run::run(args, app, work, out).await,
        Command::Work(WorkCommand::Reached(args)) => commands::work::reached::run(args, app, out).await,
        Command::Work(WorkCommand::HandBack(args)) => commands::work::hand_back::run(args, app, out).await,
        Command::Work(WorkCommand::Watch(args)) => commands::work::watch::run(args, app, out).await,
        Command::Work(WorkCommand::Finish(args)) => commands::work::finish::run(args, app, out).await,
        Command::Work(WorkCommand::ReviewStart(args)) => commands::work::review_start::run(args, app, out).await,
        Command::Work(WorkCommand::ReviewFinish(args)) => commands::work::review_finish::run(args, app, out).await,
        Command::Heap(HeapCommand::List(args)) => commands::heap::list::run(args, app, out).await,
        Command::Heap(HeapCommand::Use(args)) => commands::heap::use_heap::run(args, app, out).await,
        Command::Heap(HeapCommand::Show(args)) => commands::heap::show::run(args, app, out).await,
        Command::Heap(HeapCommand::Edit(args)) => commands::heap::edit::run(args, app, out).await,
        Command::Heap(HeapCommand::Suggest(args)) => commands::heap::suggest::run(args, app, out).await,
        Command::Heap(HeapCommand::Weights(args)) => commands::heap::weights::run(args, app, out).await,
        Command::Heap(HeapCommand::Priority(args)) => commands::heap::priority::run(args, app, out).await,
        Command::Heap(HeapCommand::Archive(args)) => commands::heap::archive::run(args, app, out).await,
        Command::Heap(HeapCommand::Unarchive(args)) => commands::heap::archive::run_unarchive(args, app, out).await,
        Command::Guide(GuideCommand::Show(_)) => Ok(commands::guide::show::run(&Cli::command(), out)?),
    }
}

/// Writes `err` to stderr: the server's problem body as it came with `--json`, a message otherwise.
fn report(err: &CliError, out: &mut Output, in_run: bool) {
    if out.mode() == Mode::Json
        && let Some(body) = err.problem_body()
    {
        let _ = out.json_note(body);
        return;
    }
    for line in err.to_message(in_run) {
        // Nowhere left to report a failure to write to stderr.
        let _ = out.note(&line);
    }
}

/// What every command works with: the environment, the config file as it was at startup, the token store and
/// stdin.
pub(crate) struct App {
    pub env: Environment,
    pub tokens: Arc<dyn TokenStore>,
    /// Shared so a read can run on a blocking thread, as stdin may be a terminal that never ends.
    stdin: Arc<Mutex<Box<dyn Read + Send>>>,
    pub config: ConfigFile,
    /// The time now, as opposed to `env.now`, when the command started: a loop that lives for hours must see its
    /// access token go stale. The wall clock, not time elapsed, which stands still while the machine sleeps.
    clock: Clock,
    http: HttpClients,
    /// The token `work run` was given when it was let in as a worker. In memory only, until the loop stops.
    worker_token: OnceLock<String>,
}

impl App {
    /// The time now.
    pub fn now(&self) -> jiff::Timestamp {
        (self.clock)()
    }

    /// The time now, as files have it. The system's own when its clock can't hold that of [`App::now`].
    pub(crate) fn file_time_now(&self) -> std::time::SystemTime {
        std::time::SystemTime::try_from(self.now()).unwrap_or_else(|_| std::time::SystemTime::now())
    }

    /// All of stdin, read to its end as UTF-8.
    pub async fn read_stdin(&self, flag: &'static str) -> Result<String, UsageError> {
        let stdin = Arc::clone(&self.stdin);
        tokio::task::spawn_blocking(move || {
            let mut text = String::new();
            let mut reader = stdin.lock().unwrap_or_else(PoisonError::into_inner);
            reader.read_to_string(&mut text).map(|_| text)
        })
        .await
        .map_err(std::io::Error::other)
        .and_then(|read| read)
        .map_err(|source| UsageError::UnreadableStdin { flag, source })
    }

    pub fn config_dir(&self) -> Result<&Path, ConfigError> {
        self.env.config_dir.as_deref().ok_or(ConfigError::NoConfigDir)
    }

    /// The server `shared` names, or the environment or config file does.
    pub fn server(&self, shared: &SharedArgs) -> Result<Url, SettingError> {
        config::resolve_server(
            shared.server.as_deref(),
            self.env.server.as_deref(),
            self.config.server.as_deref(),
        )
    }

    /// The heap `flag` names, or the environment or config file does, as typed.
    pub fn heap_name<'a>(&'a self, flag: Option<&'a str>) -> Option<&'a str> {
        config::resolve_heap(flag, self.env.heap.as_deref(), self.config.heap.as_deref()).ok()
    }

    /// A client of the server [`App::server`] finds, as the caller.
    pub async fn connect(&self, shared: &SharedArgs) -> Result<ApiClient, CliError> {
        self.connect_to(self.server(shared)?).await
    }

    /// A client of `server`, as the caller, writing in the run or the review the environment names.
    pub async fn connect_to(&self, server: Url) -> Result<ApiClient, CliError> {
        let http = self.http.for_server(&server)?;
        let credential = self.credential(&server).await?;
        let client = ApiClient::new(http, server, credential, self.env.time_zone.clone());
        Ok(client.in_run(self.env.run.clone()).in_review(self.env.review.clone()))
    }

    /// A client of `server` with no credential, to ask to be let in.
    pub fn connect_as_nobody(&self, server: Url) -> Result<ApiClient, CliError> {
        let http = self.http.for_server(&server)?;
        Ok(ApiClient::new(
            http,
            server,
            Credential::Nobody,
            self.env.time_zone.clone(),
        ))
    }

    /// Whether there is somewhere to look for a credential for `server`.
    pub fn has_credential_for(&self, server: &Url) -> bool {
        credential_source(self.env.token.is_some(), server, self.env.local_server_port) != CredentialSource::Nothing
    }

    /// Uses `token` from now on: `work run` was let in as a worker, once, before anything else is asked for.
    pub fn sign_in_as_worker(&self, token: String) {
        let _ = self.worker_token.set(token);
    }

    /// The credential for `server`: the worker's token once `work run` was let in, else `UPHEAP_TOKEN` when it is set, which is sent to the server the
    /// environment or config file names only. Without it, for a server on this machine's loopback address, the owner's
    /// token that `grove upheap setup` keeps in the keychain, when there is one. Otherwise there is none, and the
    /// error says how to get one.
    async fn credential(&self, server: &Url) -> Result<Credential, CliError> {
        if let Some(token) = self.worker_token.get() {
            return Ok(Credential::Bearer(token.clone()));
        }
        match credential_source(self.env.token.is_some(), server, self.env.local_server_port) {
            CredentialSource::Env => {
                if let Some(token) = &self.env.token {
                    return Ok(Credential::Bearer(token.clone()));
                }
            }
            CredentialSource::LocalToken => {
                if let Some(token) = auth::load_local_token(&self.tokens).await? {
                    return Ok(Credential::Bearer(token));
                }
            }
            CredentialSource::Nothing => {}
        }
        Err(auth::NoCredential {
            server: config::server_key(server),
        }
        .into())
    }
}

#[cfg(test)]
mod tests {
    use googletest::prelude::*;

    use super::*;

    fn source(has_env_token: bool, server: &str) -> CredentialSource {
        credential_source(has_env_token, &Url::parse(server).expect("a URL"), Some(4870))
    }

    #[gtest]
    fn the_environments_token_comes_first_for_any_server() {
        for server in ["http://127.0.0.1:4870", "https://upheap.example.com"] {
            expect_that!(source(true, server), eq(CredentialSource::Env), "{server}");
        }
    }

    #[gtest]
    fn the_local_server_takes_the_local_token() {
        for server in [
            "http://127.0.0.1:4870",
            "http://[::1]:4870",
            "http://localhost:4870",
            "http://LOCALHOST:4870/",
        ] {
            expect_that!(source(false, server), eq(CredentialSource::LocalToken), "{server}");
        }
    }

    #[gtest]
    fn another_port_on_the_loopback_takes_no_local_token() {
        let other = Url::parse("http://127.0.0.1:8080").expect("a URL");
        let url = Url::parse("http://127.0.0.1:4870").expect("a URL");

        expect_that!(
            credential_source(false, &other, Some(4870)),
            eq(CredentialSource::Nothing)
        );
        expect_that!(
            credential_source(false, &url, Some(4871)),
            eq(CredentialSource::Nothing)
        );
        expect_that!(credential_source(false, &url, None), eq(CredentialSource::Nothing));
    }

    #[gtest]
    fn any_other_server_takes_no_credential() {
        for server in [
            "https://upheap.example.com",
            "http://192.168.1.5:4870",
            "http://127.0.0.1.example.com",
            "http://localhost.example.com",
        ] {
            expect_that!(source(false, server), eq(CredentialSource::Nothing), "{server}");
        }
    }
}
