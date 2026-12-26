//! `upheap question ask <item> <text>`, `upheap question request <item> <text>`, `upheap question review <item> <link>
//! <text>`, `upheap question doc-review <doc> <text>` and `upheap question propose-done <item> <text>`: put a question,
//! a request for something to do, a review of work at a link, a review of a document, or a proposal to close the
//! task, on an item.
//!
//! One `POST`, with no read before it: the server owns every rule (an open item, the text and the choices, at most
//! 100 questions, a step the item has), and it answers with the whole item, whose newest question, the one with the
//! highest number, is the one asked.

use api_types::common::{ItemDto, QuestionKindDto};
use api_types::questions::AskQuestionDto;
use clap::Args;

use crate::commands::HeapArgs;
use crate::commands::heap_api::read_text_file;
use crate::commands::item::common::{PartRef, locate_item};
use crate::lookup::{ItemName, PartKind, PartName};
use crate::output::{Mode, Output};
use crate::{App, CliError};

#[derive(Args, Debug)]
pub struct AskArgs {
    /// The item: its key, team/heap/key, or a link to it
    #[arg(value_name = "ITEM")]
    pub item: String,
    /// The question in one line, 1 to 300 characters
    #[arg(value_name = "TEXT")]
    pub text: String,
    /// The long version, read from this file, or from stdin for `-`. Up to 20,000 characters
    #[arg(long, value_name = "FILE")]
    pub details_file: Option<String>,
    /// An answer to pick from, up to 100 characters; give it 2 to 10 times. Put the explanation in --details-file. Left
    /// out, the answer is free text
    #[arg(long = "choice", value_name = "LABEL")]
    pub choices: Vec<String>,
    /// Allow picking any number of the choices, not just one
    #[arg(long, requires = "choices")]
    pub many: bool,
    /// The step it is about, named like k3x9a.3 or by its number, 3
    #[arg(long, value_name = "STEP")]
    pub step: Option<String>,
    /// The document it is about, named like k3x9a.d1 or by its number, 1
    #[arg(long, value_name = "DOCUMENT")]
    pub document: Option<String>,
    #[command(flatten)]
    pub heap: HeapArgs,
}

#[derive(Args, Debug)]
pub struct ReviewArgs {
    /// The item: its key, team/heap/key, or a link to it
    #[arg(value_name = "ITEM")]
    pub item: String,
    /// Where the work is to look at, such as a pull request: an http or https link
    #[arg(value_name = "LINK")]
    pub link: String,
    /// What it is, in one line, 1 to 300 characters
    #[arg(value_name = "TEXT")]
    pub text: String,
    /// What you did and how you checked it, read from this file, or from stdin for `-`. Up to 20,000 characters
    #[arg(long, value_name = "FILE")]
    pub details_file: Option<String>,
    /// The piece of work this is about, if it isn't the link, up to 2,000 characters: asking again about the same piece
    /// is the next round
    #[arg(long, value_name = "TEXT")]
    pub piece: Option<String>,
    /// The document it is about, named like k3x9a.d1 or by its number, 1
    #[arg(long, value_name = "DOCUMENT")]
    pub document: Option<String>,
    #[command(flatten)]
    pub heap: HeapArgs,
}

#[derive(Args, Debug)]
pub struct DocReviewArgs {
    /// The document, named as `doc show` takes it: k3x9a.d1 or team/heap/k3x9a.d1
    #[arg(value_name = "DOCUMENT")]
    pub document: String,
    /// What it is, in one line, 1 to 300 characters
    #[arg(value_name = "TEXT")]
    pub text: String,
    /// What to look at, read from this file, or from stdin for `-`. Up to 20,000 characters
    #[arg(long, value_name = "FILE")]
    pub details_file: Option<String>,
    #[command(flatten)]
    pub heap: HeapArgs,
}

#[derive(Args, Debug)]
pub struct ProposeDoneArgs {
    /// The item: its key, team/heap/key, or a link to it
    #[arg(value_name = "ITEM")]
    pub item: String,
    /// What was done, in one line, 1 to 300 characters
    #[arg(value_name = "TEXT")]
    pub text: String,
    /// The result and links, read from this file, or from stdin for `-`. Up to 20,000 characters
    #[arg(long, value_name = "FILE")]
    pub details_file: Option<String>,
    /// The document it is about, named like k3x9a.d1 or by its number, 1
    #[arg(long, value_name = "DOCUMENT")]
    pub document: Option<String>,
    #[command(flatten)]
    pub heap: HeapArgs,
}

#[derive(Args, Debug)]
pub struct RequestArgs {
    /// The item: its key, team/heap/key, or a link to it
    #[arg(value_name = "ITEM")]
    pub item: String,
    /// What to do, in one line, 1 to 300 characters
    #[arg(value_name = "TEXT")]
    pub text: String,
    /// The long version, read from this file, or from stdin for `-`. Up to 20,000 characters
    #[arg(long, value_name = "FILE")]
    pub details_file: Option<String>,
    /// The step it is about, named like k3x9a.3 or by its number, 3
    #[arg(long, value_name = "STEP")]
    pub step: Option<String>,
    /// The document it is about, named like k3x9a.d1 or by its number, 1
    #[arg(long, value_name = "DOCUMENT")]
    pub document: Option<String>,
    #[command(flatten)]
    pub heap: HeapArgs,
}

/// Asks a question. Human output names it; `--quiet` prints its name and `--json` the item.
pub async fn run_ask(args: AskArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let asking = Asking {
        choices: args.choices,
        many: args.many,
        step: args.step,
        document: args.document,
        ..Asking::new(
            QuestionKindDto::Question,
            args.item,
            args.text,
            args.details_file,
            args.heap,
        )
    };
    run(asking, app, out).await
}

/// Makes a request. Output as for [`run_ask`].
pub async fn run_request(args: RequestArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let asking = Asking {
        step: args.step,
        document: args.document,
        ..Asking::new(
            QuestionKindDto::Request,
            args.item,
            args.text,
            args.details_file,
            args.heap,
        )
    };
    run(asking, app, out).await
}

/// Asks for a review of the work at a link. Human output names the review and its round; `--quiet` prints its name
/// and `--json` the item.
pub async fn run_review(args: ReviewArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let asking = Asking {
        link: Some(args.link),
        piece: args.piece,
        document: args.document,
        ..Asking::new(
            QuestionKindDto::Review,
            args.item,
            args.text,
            args.details_file,
            args.heap,
        )
    };
    run(asking, app, out).await
}

/// Asks for a review of a document's latest version, answered on the document's page. Output as for [`run_review`].
pub async fn run_doc_review(args: DocReviewArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let name = PartName::parse(PartKind::Document, &args.document)?;
    let asking = Asking {
        document: Some(args.document),
        ..Asking::new(
            QuestionKindDto::DocumentReview,
            name.item_typed.clone(),
            args.text,
            args.details_file,
            args.heap,
        )
    };
    run(asking, app, out).await
}

/// Proposes closing the task. Human output names the proposal; `--quiet` prints its name and `--json` the item.
pub async fn run_propose_done(args: ProposeDoneArgs, app: &App, out: &mut Output) -> Result<(), CliError> {
    let asking = Asking {
        document: args.document,
        ..Asking::new(
            QuestionKindDto::DoneProposal,
            args.item,
            args.text,
            args.details_file,
            args.heap,
        )
    };
    run(asking, app, out).await
}

/// What any verb asks for.
struct Asking {
    kind: QuestionKindDto,
    item: String,
    text: String,
    details_file: Option<String>,
    choices: Vec<String>,
    many: bool,
    step: Option<String>,
    link: Option<String>,
    piece: Option<String>,
    /// The document as typed: a name or a number.
    document: Option<String>,
    heap: HeapArgs,
}

impl Asking {
    /// What every verb gives, with the rest left out.
    fn new(kind: QuestionKindDto, item: String, text: String, details_file: Option<String>, heap: HeapArgs) -> Self {
        Self {
            kind,
            item,
            text,
            details_file,
            choices: Vec::new(),
            many: false,
            step: None,
            link: None,
            piece: None,
            document: None,
            heap,
        }
    }
}

async fn run(asking: Asking, app: &App, out: &mut Output) -> Result<(), CliError> {
    let name = ItemName::parse(&asking.item)?;
    let part = |kind, raw: &Option<String>| raw.as_deref().map(|raw| PartRef::parse(kind, raw)).transpose();
    let step = part(PartKind::Step, &asking.step)?;
    let document = part(PartKind::Document, &asking.document)?;
    let at = locate_item(&asking.item, name, asking.heap.name.as_deref(), app)?;
    let step = step.map(|step| step.number_in(&asking.item, &at)).transpose()?;
    let document = document
        .map(|document| document.number_in(&asking.item, &at))
        .transpose()?;
    let details = match &asking.details_file {
        Some(path) => Some(read_text_file(path, "--details-file", app).await?),
        None => None,
    };
    let (api, key) = at.open(&asking.heap.shared, app).await?;
    let body = AskQuestionDto {
        kind: asking.kind,
        text: asking.text,
        details,
        choices: (!asking.choices.is_empty()).then_some(asking.choices),
        many: asking.many.then_some(true),
        step,
        link: asking.link,
        piece: asking.piece,
        document,
    };
    let asked = api.post_to_open_item(&asking.item, &key, "questions", &body).await?;
    report(&asked.value, asking.kind, &asked.body, out)
}

/// Says what was asked: human output names the question, `--quiet` prints its name and `--json` the item.
fn report(item: &ItemDto, kind: QuestionKindDto, body: &str, out: &mut Output) -> Result<(), CliError> {
    // Numbers only grow, so the question just asked has the highest.
    let question = item.questions.iter().flatten().max_by_key(|question| question.number);
    match (out.mode(), question) {
        (Mode::Json, _) => out.json(body)?,
        (Mode::Quiet, Some(question)) => out.line(&format!("{}.q{}", item.key, question.number))?,
        (Mode::Human, Some(question)) => {
            let line = match (kind, &question.review) {
                (QuestionKindDto::Review | QuestionKindDto::DocumentReview, Some(review)) => format!(
                    "Asked for review {}.q{} (round {} of {}).",
                    item.key, question.number, review.round, review.piece
                ),
                (QuestionKindDto::DoneProposal, _) => {
                    format!("Proposed closing {} ({}.q{}).", item.key, item.key, question.number)
                }
                (QuestionKindDto::Request, _) => {
                    format!("Requested {}.q{}: {}", item.key, question.number, question.text)
                }
                _ => format!("Asked {}.q{}: {}", item.key, question.number, question.text),
            };
            out.line(&line)?;
        }
        (Mode::Quiet | Mode::Human, None) => {}
    }
    Ok(())
}
