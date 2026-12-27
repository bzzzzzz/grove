//! The command line.

use clap::{Parser, Subcommand, ValueEnum};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::PathBuf;
use typed_graph_core::Writer;

/// Reads and writes a typed graph kept as files.
#[derive(Debug, Parser)]
#[command(name = "grove", version)]
pub struct Cli {
    /// The graph's root folder, or the name of that folder for a graph in ~/.config/typed-graph/config.toml. Default:
    /// the first folder holding graph.toml, from the current one upwards.
    #[arg(long, global = true)]
    pub graph: Option<PathBuf>,
    #[command(subcommand)]
    pub command: Command,
}

/// Those that only read are asked of the service too, as they are.
#[derive(Clone, Debug, Deserialize, Serialize, Subcommand)]
pub enum Command {
    /// Make a folder a graph by writing its graph.toml, then report the problems in what it holds.
    #[serde(skip)]
    Init {
        /// The folder. Default: `--graph`, else the current folder.
        dir: Option<PathBuf>,
    },
    /// Print a record.
    Get {
        /// A graph path from the root, or `id:<id>`. `""` is the root.
        #[arg(value_name = "REF")]
        reference: String,
        /// Include `.service` in the root's children.
        #[arg(long)]
        service: bool,
    },
    /// Print a record and the records below it.
    Tree {
        /// A graph path from the root, or `id:<id>`. Default: the root.
        #[arg(value_name = "REF")]
        reference: Option<String>,
        /// Levels to show below the record; 0 is the record alone.
        #[arg(long)]
        depth: Option<usize>,
        /// Include `.service`.
        #[arg(long)]
        service: bool,
    },
    /// Print what may go under a record: the types and fields that hold there, and what a new child would be.
    Describe {
        /// A graph path from the root, or `id:<id>`. Default: the root.
        #[arg(value_name = "REF")]
        reference: Option<String>,
    },
    /// Report the problems of a record and the records below it. Exits 0 even with problems.
    Check {
        /// A graph path from the root, or `id:<id>`. Default: the root.
        #[arg(value_name = "REF")]
        reference: Option<String>,
        /// Include `.service`.
        #[arg(long)]
        service: bool,
    },
    /// Print the records a query matches, in its order. See the query language in the model specification.
    Query {
        /// For example `from Books where type = note and quotes -> (section ~ "Sword") order by title limit 10`.
        #[arg(value_name = "QUERY")]
        query: String,
        /// Only the records below this one, as `from` does. A graph path from the root, or `id:<id>`.
        #[arg(long, value_name = "REF")]
        scope: Option<String>,
        /// Include `.service`.
        #[arg(long)]
        service: bool,
    },
    /// Print the records where every word appears in the name, title, aliases, fields or text, also inside a longer
    /// word and across Latin and Cyrillic letters, best first. The text of documents counts too, such as PDF, Word and
    /// Excel. Where a model is named for it, records that say the same in other words are among them, with `foundBy`.
    Search {
        #[arg(value_name = "TEXT")]
        text: String,
        /// Only the records below this one, as `from` does. A graph path from the root, or `id:<id>`.
        #[arg(long, value_name = "REF")]
        scope: Option<String>,
        /// Only records of this type; repeat to allow several.
        #[arg(long = "type", value_name = "TYPE")]
        types: Vec<String>,
        /// Include `.service`.
        #[arg(long)]
        service: bool,
        /// Include records that a newer one replaces.
        #[arg(long)]
        replaced: bool,
        /// Only by words, only by meaning, or by both, which is what is done where a model is named.
        #[arg(long)]
        by: Option<By>,
    },
    /// Apply the edits given as a JSON array on stdin, and print what changed. Writes all of them or none.
    #[serde(skip)]
    Apply {
        /// Check the edits and print the answer as if written, but write nothing.
        #[arg(long)]
        dry_run: bool,
        /// A record's revision the edits were made from, as `REF=REV`; a record changed since is a conflict.
        /// Repeat for each record.
        #[arg(long = "revision", value_name = "REF=REV", value_parser = parse_revision)]
        revisions: Vec<(String, String)>,
        /// Who made the change, as `Name <email>`. Used when the graph's settings turn `commit` on. Default: git's.
        #[arg(long)]
        author: Option<String>,
        /// Why, as the commit's message. Used when the graph's settings turn `commit` on.
        #[arg(long, value_name = "TEXT")]
        reason: Option<String>,
        /// Whether a person or an agent wrote the edits, for `origin`: an agent's parts are listed as unconfirmed
        /// and a person's are taken out. Without it `origin` is left as it is.
        #[arg(long = "as", value_enum, value_name = "WRITER")]
        who: Option<Who>,
    },
    /// Copy a file or folder, or write a text, into the graph's `Inbox`, and print the record it became.
    #[serde(skip)]
    Capture {
        /// The file or folder. It stays where it is too.
        #[arg(required_unless_present = "text")]
        path: Option<PathBuf>,
        /// A text to keep as a markdown note, named by its first words.
        #[arg(long, conflicts_with = "path", allow_hyphen_values = true)]
        text: Option<String>,
        /// What it is or where it belongs, in your words. Kept as its `description`, which the classifier goes by.
        #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
        note: Option<String>,
        /// Have a notification say what becomes of it, when an extension that files it runs on the graph.
        #[arg(long)]
        tell: bool,
    },
    /// Suggest a change and leave it to the person: keep the edits given as JSON on stdin, `{"why", "about", "title",
    /// "edits"}`, in `Inbox/Suggestions`, and print the suggestion. Edits that `apply` would refuse are refused.
    #[serde(skip)]
    Suggest {
        /// A file or folder to add: a copy is put in the graph's `Inbox` with the suggestion, which is about it. Its edits
        /// name it `Inbox/<its name>`.
        #[arg(long)]
        file: Option<PathBuf>,
        /// Who suggests it, by name. An extension's own name goes before this.
        #[arg(long, value_name = "NAME")]
        by: Option<String>,
    },
    /// Print the suggestions that wait, each with what it would change now; or settle one.
    #[serde(skip)]
    Suggestions {
        #[command(subcommand)]
        step: Option<Settle>,
    },
    /// Ask the graph's agent, a command or a model on this computer, the question given as JSON on stdin, and print its
    /// answer as it gave it. The question is `{"question", "schema", "record"}`: the agent gets a copy of the record's
    /// files and nothing else of the graph. With `sample`, a text, in place of `record` it is only tried.
    #[serde(skip)]
    Ask {
        /// Print which agent that is, as the configuration names it, and where the files go when it is asked, as
        /// `destination`: `{"kind": "stays", "on"}` with a model on this computer, `{"kind": "goes", "to"}` with a
        /// command. Asks nothing.
        #[arg(long)]
        who: bool,
    },
    /// Stay running, and print a line of JSON after each change to the graph. The first line is `{"watching":true}`, and
    /// each after it `{"changed":true}`.
    #[serde(skip)]
    Watch,
    /// Stay running, and run the extensions of the graphs named in ~/.config/typed-graph/config.toml when one changes.
    #[serde(skip)]
    Serve {
        #[command(subcommand)]
        at_sign_in: Option<AtSignIn>,
    },
    /// Print the graphs named in ~/.config/typed-graph/config.toml, and whether each can be used.
    #[serde(skip)]
    Graphs {
        /// Say what each holds: its folders at the top, with their `description`. Not for a graph on another computer, nor
        /// for one that only a model on this computer may read.
        #[arg(long)]
        folders: bool,
    },
    /// Print the extensions beside grove and in ~/.config/typed-graph/config.toml, and how each stands; or turn one on
    /// or off.
    #[serde(skip)]
    Extensions {
        /// Ask each that is on what waits for you in it, for at most five seconds.
        #[arg(long)]
        status: bool,
        #[command(subcommand)]
        change: Option<Turn>,
    },
    /// Keep a secret of the extension that runs this in the login Keychain, or give it back.
    #[serde(skip)]
    Secret {
        #[command(subcommand)]
        step: SecretStep,
    },
    /// Have Grove.app show a notification of the extension that runs this. It is JSON on stdin: `{"title", "body", "open",
    /// "reveal", "key"}`, of which only `title` must be there. A click opens the extension's page at the path `open`, or
    /// shows the file `reveal` in the Finder. One with the `key` of an earlier one takes its place.
    #[serde(skip)]
    Notify,
    /// Print the text that is in a file, for `grove` itself, which reads each file in a process of its own.
    #[command(hide = true)]
    #[serde(skip)]
    ReadText { file: PathBuf },
    /// Print every command with its flags, and instructions for agents, in one read. It is text, and needs no graph.
    #[serde(skip)]
    Guide,
    /// Run the extension `grove-<name>` from the PATH, with the arguments as given.
    #[command(external_subcommand)]
    #[serde(skip)]
    Extension(Vec<OsString>),
}

#[derive(Clone, Debug, Subcommand)]
pub enum AtSignIn {
    /// Have it run in the background, now and from each sign-in on. Again, to have it run the `grove` and the PATH of now.
    On,
    /// Stop it, and have it start no more.
    Off,
    /// Print whether it runs in the background, as JSON.
    Status,
    /// Stop it for now, and keep it set to start at the next sign-in. For `grove telegram setup`.
    #[command(hide = true)]
    Stop,
    /// Start it again as it was set up, after `stop`. For `grove telegram setup`.
    #[command(hide = true)]
    Start,
}

/// Each writes the configuration, which a running service follows, and prints the extension as the list does.
#[derive(Clone, Debug, Subcommand)]
pub enum Turn {
    /// Turn it on. One that runs on a graph is turned on for the graph `--graph` names.
    Enable { name: String },
    /// Turn it off, and keep its settings. One that runs on a graph is turned off for the graph `--graph` names.
    Disable { name: String },
    /// Drop its notices.
    Mute { name: String },
    /// Show its notices again.
    Unmute { name: String },
}

/// What is done with a suggestion. BASIS is the `basis` it was read with: when it, or what it would change, is another by
/// now, nothing is done.
#[derive(Clone, Debug, Subcommand)]
pub enum Settle {
    /// Print one.
    Get { id: String },
    /// Make its edits, as the person's, and take the suggestion away. The person's call.
    Accept {
        id: String,
        /// The `basis` it was read with.
        #[arg(long)]
        basis: String,
        /// Who accepts it, as `Name <email>`. Used when the graph's settings turn `commit` on. Default: git's.
        #[arg(long)]
        author: Option<String>,
    },
    /// Delete it for good, and the capture it is about when that is still in the `Inbox`. The person's call.
    Reject {
        id: String,
        /// The `basis` it was read with.
        #[arg(long)]
        basis: String,
    },
    /// Put what is on stdin, as `suggest` takes it, in its place. Its comments stay, and what it is about.
    Revise {
        id: String,
        /// The `basis` it was read with.
        #[arg(long)]
        basis: String,
    },
    /// Say what is wrong with it, in the text on stdin, and have who made it look again.
    Comment { id: String },
}

#[derive(Clone, Debug, Subcommand)]
pub enum SecretStep {
    /// Keep the secret on stdin, in place of one kept before.
    Set { name: String },
    /// Print it.
    Get { name: String },
    /// Delete it. Nothing when there is none.
    Delete { name: String },
    /// Exit 0 when there is one, and 4 when there is none. It isn't read.
    Has { name: String },
}

/// What a search goes by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
pub enum By {
    Words,
    Meaning,
    Both,
}

/// Who writes: what `--as` takes. An import isn't written by `grove`.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum Who {
    Person,
    Agent,
}

impl From<Who> for Writer {
    fn from(who: Who) -> Writer {
        match who {
            Who::Person => Writer::Person,
            Who::Agent => Writer::Agent,
        }
    }
}

/// `REF=REV`: a reference as `get` takes it, then a revision, which holds no `=`.
fn parse_revision(text: &str) -> Result<(String, String), String> {
    match text.rsplit_once('=') {
        Some((reference, revision)) if !revision.is_empty() => Ok((reference.to_owned(), revision.to_owned())),
        _ => Err(format!("{text:?} is not REF=REV")),
    }
}
