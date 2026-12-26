//! Every endpoint, called by every kind of caller and against an archived heap.
//!
//! The table below only says who each endpoint is open to: anyone, anyone signed in, or the members of a heap's or a
//! team's team. An endpoint in the OpenAPI document that is missing from the table fails
//! `every_endpoint_is_in_the_table`.

mod common;

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU32, Ordering};

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use common::{TestApp, TestResponse, registered};
use googletest::prelude::*;
use serde_json::{Value, json};
use upheap_testing::PNG;

/// Who an endpoint is open to.
#[derive(Clone, Copy)]
enum Access {
    /// Anyone, signed in or not.
    Public,
    /// Any signed-in user; nothing is scoped to a team.
    SignedIn,
    /// Members of the heap's team. Writes are refused while the heap is archived.
    Heap { writes: bool },
    /// Members of the team.
    Team,
    /// A run of the caller's own. Anyone signed in may call it, but a run belongs to the user who claimed it, so
    /// the outsider, who can't claim in the shared heap, finds none.
    OwnRun,
    /// A member of the heap's team, in a run. No call of this table is in one.
    HeapInRun,
    /// A worker or a run, with its own token (`workers.rs`). A session is neither.
    WorkerItself,
}

/// What a request needs to exist before it is sent.
#[derive(Clone, Copy)]
enum Target {
    Nothing,
    /// The text to search for, in the query.
    Search,
    Heap,
    /// The shared heap, with its version for `If-Match`.
    HeapVersion,
    /// A heap of its own, so archiving it leaves the shared heap alone.
    FreshHeap,
    OpenItem,
    ClosedItem,
    /// An open item in the shared heap, and a second heap of the team to move it to, in the request's body.
    ItemAndSecondHeap,
    /// An open item in the shared heap, and a second heap of the team to move it to, both in the request's body.
    ItemsAndSecondHeap,
    /// An open item in `{item}`, and another open item of the heap, whose ID the body names as the anchor.
    ItemAndAnchor,
    /// A task with one step, in `{item}` and `{step}`, with the step's version for `If-Match`.
    TaskWithStep,
    /// An item with one open question, in `{item}` and `{question}`, with the question's version for `If-Match`.
    ItemWithQuestion,
    /// An open note with a task made from it, in `{item}`.
    NoteWithTaskMade,
    /// An item with one published document, in `{item}` and `{document}`.
    ItemWithDocument,
    /// An item with one published document of two versions, in `{item}` and `{document}`.
    ItemWithTwoVersions,
    /// An item with one published document with one comment, in `{item}`, `{document}` and `{comment}`.
    ItemWithDocumentComment,
    /// An item with one published document whose one block is an `html` block, in `{item}`, `{document}`, `{version}`
    /// and `{key}`.
    ItemWithHtmlBlock,
    /// An item with one uploaded image, in `{item}` and `{sha}`.
    ItemWithImage,
    /// An open note in `{item}`, and an open task of the heap, whose ID the body names.
    NoteAndTask,
    /// An open note of the heap, whose ID the body names as the origin of a new heap.
    NoteForHeap,
    /// An agent of the caller's, made by a claim that names it, in `{agent}`.
    OwnAgent,
    Tag,
    /// A tag of the shared team, with its version for `If-Match`.
    TeamTag,
    /// A session of its own, so signing out doesn't end the caller's shared session.
    FreshSession,
    /// The shared team, with its version for `If-Match`.
    Team,
    /// The caller's own user, with its version for `If-Match`.
    Me,
    /// A personal token of the caller, in `{id}`.
    PersonalToken,
    /// A change to the shared heap that the owner's agent suggests, with its ID in `{suggestion}`.
    Suggestion,
    /// No more workers waiting to be let in than there may be before one asks.
    RoomToJoin,
    /// A worker that waits to be let in, with its code in `{code}`. The body has its secret.
    WaitingWorker,
    /// The shared heap in the query string, as the agent's queue takes its heaps.
    Queue,
    /// An item with an open turn in the shared heap, so the queue has something to claim.
    Claimable,
    /// An item whose turn is stuck, in `{item}`.
    StuckItem,
    /// An item whose turn a run reached, in `{item}`: its changes can be asked.
    ReachedItem,
    /// A turn that watches a pull request, in `{turn}`.
    WatchingTurn,
    /// A run the caller claimed on an item that has a context, in `{run}`. A caller who can't claim gets a run ID
    /// nobody has.
    OwnRun,
    /// A run of the caller's that has ended, in `{run}`.
    EndedRun,
    /// A run of the caller's that has ended and has a review, in `{run}`.
    ReviewedRun,
}

/// The body a request carries.
#[derive(Clone, Copy)]
enum RequestBody {
    Empty,
    /// A personal token's name.
    NewPersonalToken,
    Suggestion,
    AcceptSuggestion,
    DismissSuggestion,
    WorkerName,
    /// The secret of [`Target::WaitingWorker`].
    WorkerSecret,
    WorkerReport,
    NewItem,
    Rename,
    /// The second heap of [`Target::ItemAndSecondHeap`], to move the item to.
    MoveItem,
    /// The other item of [`Target::ItemAndAnchor`], to place the item above.
    PlaceItem,
    /// The item and the second heap of [`Target::ItemsAndSecondHeap`], to move the item to.
    MoveItems,
    /// The task of [`Target::NoteAndTask`], to make the note a step of.
    NoteToStep,
    /// A heap made from the note of [`Target::NoteForHeap`], with a context.
    HeapFromNote,
    /// A step to add.
    NewStep,
    /// A step ticked.
    TickStep,
    /// A question to ask.
    NewQuestion,
    /// The reply to the target question, which has no choices.
    ReplyToQuestion,
    /// A comment to add.
    NewComment,
    /// A document, or a version of one, to publish.
    NewDocument,
    /// A PNG, as the raw body of an upload.
    NewImage,
    /// Sending an item to an agent, one state.
    SendToAgent,
    /// Asking for changes to a reached turn.
    RedoTurn,
    /// A claim over the shared heap.
    Claim,
    /// A run reaching its goal.
    Reached,
    HandBack,
    /// A run watching a pull request.
    Watch,
    /// What came while a pull request was watched.
    FireWatch,
    /// A run finishing.
    Finish,
    /// A tag name no other request used, since names are unique per heap.
    NewTag,
    RenameTag,
    /// A team, heap or saved view name.
    Name,
    /// A new context for the heap.
    HeapContext,
    /// A new list of links for the heap.
    HeapLinks,
    /// A new need weight for the heap.
    Weights,
    /// A new priority for the heap.
    HeapPriority,
    /// A ranking preview with the stored weights.
    RankingPreview,
    DisplayName,
    /// The way to open items.
    ItemOpening,
}

struct Endpoint {
    method: Method,
    /// Path under `/api/v1`, exactly as the OpenAPI document spells it.
    path: &'static str,
    access: Access,
    target: Target,
    body: RequestBody,
    /// Status of a successful call.
    success: StatusCode,
}

fn endpoints() -> Vec<Endpoint> {
    use Access::{Heap, HeapInRun, Public, SignedIn, Team, WorkerItself};
    let view = Heap { writes: false };
    let edit = Heap { writes: true };
    let row = |method, path, access, target, body, success| Endpoint {
        method,
        path,
        access,
        target,
        body,
        success,
    };
    vec![
        row(
            Method::POST,
            "/auth/logout",
            Public,
            Target::FreshSession,
            RequestBody::Empty,
            StatusCode::NO_CONTENT,
        ),
        row(
            Method::GET,
            "/me",
            SignedIn,
            Target::Nothing,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::PATCH,
            "/me",
            SignedIn,
            Target::Me,
            RequestBody::DisplayName,
            StatusCode::OK,
        ),
        row(
            Method::PUT,
            "/me/item-opening",
            SignedIn,
            Target::Nothing,
            RequestBody::ItemOpening,
            StatusCode::NO_CONTENT,
        ),
        row(
            Method::GET,
            "/me/waiting",
            SignedIn,
            Target::Nothing,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/me/agent-heaps",
            SignedIn,
            Target::Nothing,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/me/agents",
            SignedIn,
            Target::Nothing,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::DELETE,
            "/me/agents/{agent}",
            SignedIn,
            Target::OwnAgent,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/me/results",
            SignedIn,
            Target::Nothing,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/me/items",
            SignedIn,
            Target::Nothing,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/me/items/closed",
            SignedIn,
            Target::Nothing,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/me/audit",
            SignedIn,
            Target::Nothing,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/me/search",
            SignedIn,
            Target::Search,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/me/personal-tokens",
            SignedIn,
            Target::Nothing,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/me/personal-tokens",
            SignedIn,
            Target::Nothing,
            RequestBody::NewPersonalToken,
            StatusCode::CREATED,
        ),
        row(
            Method::DELETE,
            "/me/personal-tokens/{id}",
            SignedIn,
            Target::PersonalToken,
            RequestBody::Empty,
            StatusCode::NO_CONTENT,
        ),
        row(
            Method::GET,
            "/me/history",
            SignedIn,
            Target::Nothing,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/due-choices",
            SignedIn,
            Target::Nothing,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams",
            SignedIn,
            Target::Nothing,
            RequestBody::Name,
            StatusCode::CREATED,
        ),
        row(
            Method::GET,
            "/teams/{team}",
            Team,
            Target::Nothing,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/teams/{team}/audit",
            Team,
            Target::Nothing,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::PATCH,
            "/teams/{team}",
            Team,
            Target::Team,
            RequestBody::Name,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps",
            Team,
            Target::Nothing,
            RequestBody::Name,
            StatusCode::CREATED,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps",
            Team,
            Target::NoteForHeap,
            RequestBody::HeapFromNote,
            StatusCode::CREATED,
        ),
        row(
            Method::GET,
            "/teams/{team}/heaps/{heap}",
            view,
            Target::Heap,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::PATCH,
            "/teams/{team}/heaps/{heap}",
            edit,
            Target::HeapVersion,
            RequestBody::Name,
            StatusCode::OK,
        ),
        row(
            Method::PATCH,
            "/teams/{team}/heaps/{heap}",
            edit,
            Target::HeapVersion,
            RequestBody::HeapContext,
            StatusCode::OK,
        ),
        row(
            Method::PATCH,
            "/teams/{team}/heaps/{heap}",
            edit,
            Target::HeapVersion,
            RequestBody::HeapLinks,
            StatusCode::OK,
        ),
        row(
            Method::PATCH,
            "/teams/{team}/heaps/{heap}/weights",
            edit,
            Target::HeapVersion,
            RequestBody::Weights,
            StatusCode::OK,
        ),
        row(
            Method::PUT,
            "/teams/{team}/heaps/{heap}/priority",
            view,
            Target::Heap,
            RequestBody::HeapPriority,
            StatusCode::OK,
        ),
        row(
            Method::PUT,
            "/teams/{team}/heaps/{heap}/default",
            view,
            Target::Heap,
            RequestBody::Empty,
            StatusCode::NO_CONTENT,
        ),
        row(
            Method::DELETE,
            "/teams/{team}/heaps/{heap}/default",
            view,
            Target::Heap,
            RequestBody::Empty,
            StatusCode::NO_CONTENT,
        ),
        row(
            Method::PUT,
            "/teams/{team}/heaps/{heap}/agent",
            view,
            Target::Heap,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::DELETE,
            "/teams/{team}/heaps/{heap}/agent",
            view,
            Target::Heap,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/ranking/preview",
            view,
            Target::Heap,
            RequestBody::RankingPreview,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/archive",
            view,
            Target::FreshHeap,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/unarchive",
            view,
            Target::FreshHeap,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/teams/{team}/heaps/{heap}/items",
            view,
            Target::Heap,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/teams/{team}/heaps/{heap}/items/closed",
            view,
            Target::Heap,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/teams/{team}/heaps/{heap}/audit",
            view,
            Target::Heap,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/items",
            edit,
            Target::Heap,
            RequestBody::NewItem,
            StatusCode::CREATED,
        ),
        row(
            Method::GET,
            "/teams/{team}/heaps/{heap}/items/{item}",
            view,
            Target::OpenItem,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::PATCH,
            "/teams/{team}/heaps/{heap}/items/{item}",
            edit,
            Target::OpenItem,
            RequestBody::Rename,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/items/{item}/steps",
            edit,
            Target::TaskWithStep,
            RequestBody::NewStep,
            StatusCode::CREATED,
        ),
        row(
            Method::PATCH,
            "/teams/{team}/heaps/{heap}/items/{item}/steps/{step}",
            edit,
            Target::TaskWithStep,
            RequestBody::TickStep,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/items/{item}/questions",
            edit,
            Target::OpenItem,
            RequestBody::NewQuestion,
            StatusCode::CREATED,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/items/{item}/comments",
            edit,
            Target::OpenItem,
            RequestBody::NewComment,
            StatusCode::CREATED,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/items/{item}/documents",
            edit,
            Target::OpenItem,
            RequestBody::NewDocument,
            StatusCode::CREATED,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/items/{item}/documents/{document}/versions",
            edit,
            Target::ItemWithDocument,
            RequestBody::NewDocument,
            StatusCode::CREATED,
        ),
        row(
            Method::GET,
            "/teams/{team}/heaps/{heap}/items/{item}/documents",
            view,
            Target::OpenItem,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/teams/{team}/heaps/{heap}/items/{item}/documents/{document}",
            view,
            Target::ItemWithDocument,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/items/{item}/images",
            edit,
            Target::OpenItem,
            RequestBody::NewImage,
            StatusCode::CREATED,
        ),
        row(
            Method::GET,
            "/teams/{team}/heaps/{heap}/items/{item}/images/{sha}",
            view,
            Target::ItemWithImage,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/teams/{team}/heaps/{heap}/items/{item}/documents/{document}/versions/{version}/blocks/{key}",
            view,
            Target::ItemWithHtmlBlock,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/teams/{team}/heaps/{heap}/items/{item}/documents/{document}/diff",
            view,
            Target::ItemWithTwoVersions,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/items/{item}/documents/{document}/comments",
            edit,
            Target::ItemWithDocument,
            RequestBody::NewComment,
            StatusCode::CREATED,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/items/{item}/documents/{document}/comments/{comment}/replies",
            edit,
            Target::ItemWithDocumentComment,
            RequestBody::NewComment,
            StatusCode::CREATED,
        ),
        row(
            Method::GET,
            "/teams/{team}/heaps/{heap}/items/{item}/documents/{document}/comments",
            view,
            Target::ItemWithDocument,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::PATCH,
            "/teams/{team}/heaps/{heap}/items/{item}/questions/{question}",
            edit,
            Target::ItemWithQuestion,
            RequestBody::ReplyToQuestion,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/items/{item}/turn",
            edit,
            Target::OpenItem,
            RequestBody::SendToAgent,
            StatusCode::CREATED,
        ),
        row(
            Method::DELETE,
            "/teams/{team}/heaps/{heap}/items/{item}/turn",
            edit,
            Target::OpenItem,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/items/{item}/turn/retry",
            edit,
            Target::StuckItem,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/items/{item}/turn/redo",
            edit,
            Target::ReachedItem,
            RequestBody::RedoTurn,
            StatusCode::CREATED,
        ),
        row(
            Method::GET,
            "/work/next",
            edit,
            Target::Queue,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/work/queue",
            edit,
            Target::Queue,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/work/runs",
            edit,
            Target::Claimable,
            RequestBody::Claim,
            StatusCode::CREATED,
        ),
        row(
            Method::POST,
            "/work/runs/{run}/heartbeat",
            Access::OwnRun,
            Target::OwnRun,
            RequestBody::Empty,
            StatusCode::NO_CONTENT,
        ),
        row(
            Method::POST,
            "/work/runs/{run}/new-comments",
            Access::OwnRun,
            Target::OwnRun,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/work/runs/{run}/reached",
            Access::OwnRun,
            Target::OwnRun,
            RequestBody::Reached,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/work/runs/{run}/hand-back",
            Access::OwnRun,
            Target::OwnRun,
            RequestBody::HandBack,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/work/runs/{run}/watch",
            Access::OwnRun,
            Target::OwnRun,
            RequestBody::Watch,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/work/watches",
            edit,
            Target::Queue,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/work/watches/{turn}/fire",
            edit,
            Target::WatchingTurn,
            RequestBody::FireWatch,
            StatusCode::NO_CONTENT,
        ),
        row(
            Method::POST,
            "/work/runs/{run}/finish",
            Access::OwnRun,
            Target::OwnRun,
            RequestBody::Finish,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/work/runs/{run}/review",
            Access::OwnRun,
            Target::EndedRun,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/work/runs/{run}/review/finish",
            Access::OwnRun,
            Target::ReviewedRun,
            RequestBody::Finish,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/items/{item}/reopen",
            edit,
            Target::ClosedItem,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/items/{item}/became",
            edit,
            Target::NoteWithTaskMade,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/items/{item}/to-step",
            edit,
            Target::NoteAndTask,
            RequestBody::NoteToStep,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/items/{item}/move",
            edit,
            Target::ItemAndSecondHeap,
            RequestBody::MoveItem,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/items/{item}/place",
            edit,
            Target::ItemAndAnchor,
            RequestBody::PlaceItem,
            StatusCode::OK,
        ),
        row(
            Method::DELETE,
            "/teams/{team}/heaps/{heap}/items/{item}/place",
            edit,
            Target::OpenItem,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/items/move",
            Team,
            Target::ItemsAndSecondHeap,
            RequestBody::MoveItems,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/teams/{team}/heaps/{heap}/tags",
            view,
            Target::Heap,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/tags",
            edit,
            Target::Heap,
            RequestBody::NewTag,
            StatusCode::CREATED,
        ),
        row(
            Method::PATCH,
            "/teams/{team}/heaps/{heap}/tags/{tag_id}",
            edit,
            Target::Tag,
            RequestBody::RenameTag,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/teams/{team}/tags",
            Team,
            Target::Nothing,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/tags",
            Team,
            Target::Nothing,
            RequestBody::NewTag,
            StatusCode::CREATED,
        ),
        row(
            Method::PATCH,
            "/teams/{team}/tags/{tag_id}",
            Team,
            Target::TeamTag,
            RequestBody::RenameTag,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/teams/{team}/heaps/{heap}/suggestions",
            view,
            Target::Heap,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/suggestions",
            HeapInRun,
            Target::Heap,
            RequestBody::Suggestion,
            StatusCode::CREATED,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/suggestions/{suggestion}/accept",
            edit,
            Target::Suggestion,
            RequestBody::AcceptSuggestion,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/teams/{team}/heaps/{heap}/suggestions/{suggestion}/dismiss",
            edit,
            Target::Suggestion,
            RequestBody::DismissSuggestion,
            StatusCode::NO_CONTENT,
        ),
        row(
            Method::POST,
            "/workers/join",
            Public,
            Target::RoomToJoin,
            RequestBody::WorkerName,
            StatusCode::CREATED,
        ),
        row(
            Method::POST,
            "/workers/join/wait",
            Public,
            Target::WaitingWorker,
            RequestBody::WorkerSecret,
            StatusCode::OK,
        ),
        row(
            Method::GET,
            "/workers/waiting/{code}",
            SignedIn,
            Target::WaitingWorker,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/workers/waiting/{code}/let-in",
            SignedIn,
            Target::WaitingWorker,
            RequestBody::Empty,
            StatusCode::NO_CONTENT,
        ),
        row(
            Method::GET,
            "/me/worker-tokens",
            SignedIn,
            Target::Nothing,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::POST,
            "/me/worker-tokens",
            SignedIn,
            Target::Nothing,
            RequestBody::WorkerName,
            StatusCode::CREATED,
        ),
        row(
            Method::DELETE,
            "/me/agents/{agent}/worker",
            SignedIn,
            Target::OwnAgent,
            RequestBody::Empty,
            StatusCode::NO_CONTENT,
        ),
        row(
            Method::GET,
            "/worker",
            WorkerItself,
            Target::Nothing,
            RequestBody::Empty,
            StatusCode::OK,
        ),
        row(
            Method::PUT,
            "/worker",
            WorkerItself,
            Target::Nothing,
            RequestBody::WorkerReport,
            StatusCode::NO_CONTENT,
        ),
        row(
            Method::DELETE,
            "/worker",
            WorkerItself,
            Target::Nothing,
            RequestBody::Empty,
            StatusCode::NO_CONTENT,
        ),
        row(
            Method::GET,
            "/run",
            WorkerItself,
            Target::Nothing,
            RequestBody::Empty,
            StatusCode::OK,
        ),
    ]
}

#[derive(Clone, Copy, Debug)]
enum Caller {
    Anonymous,
    Outsider,
    Owner,
}

/// What a call should return: a status, plus the problem `code` for errors.
#[derive(Debug, PartialEq)]
struct Outcome {
    status: StatusCode,
    code: Option<String>,
}

impl Outcome {
    fn success(status: StatusCode) -> Self {
        Self { status, code: None }
    }

    fn problem(status: StatusCode, code: &str) -> Self {
        Self {
            status,
            code: Some(code.to_owned()),
        }
    }

    fn of(response: &TestResponse) -> Self {
        let code = if response.status.is_success() {
            None
        } else {
            response.body["code"].as_str().map(str::to_owned)
        };
        Self {
            status: response.status,
            code,
        }
    }
}

fn expected_outcome(endpoint: &Endpoint, caller: Caller, archived: bool) -> Outcome {
    let writes = match endpoint.access {
        Access::Public => return Outcome::success(endpoint.success),
        Access::SignedIn
        | Access::Heap { .. }
        | Access::Team
        | Access::OwnRun
        | Access::HeapInRun
        | Access::WorkerItself
            if matches!(caller, Caller::Anonymous) =>
        {
            return Outcome::problem(StatusCode::UNAUTHORIZED, "unauthenticated");
        }
        Access::SignedIn => return Outcome::success(endpoint.success),
        Access::HeapInRun if matches!(caller, Caller::Owner) => {
            return Outcome::problem(StatusCode::CONFLICT, "not_in_run");
        }
        Access::HeapInRun => return Outcome::problem(StatusCode::NOT_FOUND, "not_found"),
        Access::WorkerItself => return Outcome::problem(StatusCode::NOT_FOUND, "not_found"),
        Access::OwnRun => {
            return if matches!(caller, Caller::Outsider) {
                Outcome::problem(StatusCode::NOT_FOUND, "not_found")
            } else {
                Outcome::success(endpoint.success)
            };
        }
        Access::Heap { writes } => writes,
        Access::Team => false,
    };
    // Non-members can't tell a heap or team they may not see from one that doesn't exist.
    if matches!(caller, Caller::Outsider) {
        return Outcome::problem(StatusCode::NOT_FOUND, "not_found");
    }
    if archived && writes {
        return Outcome::problem(StatusCode::CONFLICT, "heap_archived");
    }
    Outcome::success(endpoint.success)
}

struct Account {
    session: String,
}

/// A team with its owner and one heap, plus a user from another team.
struct World {
    app: TestApp,
    owner: Account,
    outsider: Account,
    heap: String,
    /// The shared team's and heap's slugs, for `{team}` and `{heap}`.
    team_slug: String,
    heap_slug: String,
    /// Counter for names that must be unique: emails and tag names.
    unique_names: AtomicU32,
}

impl World {
    async fn build() -> Result<Self> {
        let app = TestApp::start().await?;
        let (owner_session, _) = app.register_as("owner@example.test", "Ada").await?;
        let (outsider_session, _) = app.register("outsider@example.test").await?;

        let created = app
            .post(&owner_session, "/api/v1/teams", json!({ "name": "Shared" }))
            .await?;
        let team_slug = created.body["slug"].as_str().context("team has no slug")?.to_owned();
        let created = app
            .post(
                &owner_session,
                &format!("/api/v1/teams/{team_slug}/heaps"),
                json!({ "name": "Shared" }),
            )
            .await?;
        let heap = created.body["id"].as_str().context("heap has no id")?.to_owned();
        let heap_slug = created.body["slug"].as_str().context("heap has no slug")?.to_owned();

        Ok(Self {
            app,
            owner: Account { session: owner_session },
            outsider: Account {
                session: outsider_session,
            },
            heap,
            team_slug,
            heap_slug,
            unique_names: AtomicU32::new(0),
        })
    }

    fn account(&self, caller: Caller) -> Option<&Account> {
        match caller {
            Caller::Anonymous => None,
            Caller::Outsider => Some(&self.outsider),
            Caller::Owner => Some(&self.owner),
        }
    }

    /// The shared heap's path under `/api/v1`.
    fn heap_path(&self) -> String {
        format!("/api/v1/teams/{}/heaps/{}", self.team_slug, self.heap_slug)
    }

    /// Creates an item as the owner, closing it when `closed`, and returns its key and version.
    async fn create_item(&self, closed: bool) -> Result<(String, String)> {
        let created = self
            .app
            .post(
                &self.owner.session,
                &format!("{}/items", self.heap_path()),
                json!({ "need": "expected", "title": "Target" }),
            )
            .await?;
        let key = created.body["key"].as_str().context("item has no key")?.to_owned();
        if !closed {
            return Ok((key, created.body["version"].to_string()));
        }
        let done = self
            .app
            .send_with(
                Method::PATCH,
                &format!("{}/items/{key}", self.heap_path()),
                Some(&self.owner.session),
                Some(json!({ "state": "done" })),
                &[
                    ("x-csrf-protection", "1"),
                    ("if-match", &created.body["version"].to_string()),
                ],
            )
            .await?;
        Ok((key, done.body["version"].to_string()))
    }

    /// Creates a task with one step as the owner and returns the task's key and the step's version.
    async fn create_task_with_step(&self) -> Result<(String, String)> {
        let (key, version) = self.create_item(false).await?;
        let item_path = format!("{}/items/{key}", self.heap_path());
        let admin = &self.owner.session;
        self.app
            .patch(admin, &item_path, &json!(version), json!({ "kind": "task" }))
            .await?
            .ensure(StatusCode::OK, "make task")?;
        let added = self
            .app
            .post(admin, &format!("{item_path}/steps"), json!({ "title": "Target step" }))
            .await?
            .ensure(StatusCode::CREATED, "add step")?;
        Ok((key, added.body["steps"][0]["version"].to_string()))
    }

    /// Creates an open note as the owner, and a task made from it. Returns the note's key.
    async fn create_note_with_task_made(&self) -> Result<String> {
        let (key, _) = self.create_item(false).await?;
        let note = self
            .app
            .read(&self.owner.session, &format!("{}/items/{key}", self.heap_path()))
            .await?;
        self.app
            .post(
                &self.owner.session,
                &format!("{}/items", self.heap_path()),
                json!({
                    "title": "Made",
                    "need": "nice_to_have",
                    "kind": "task",
                    "origin": { "item_id": note["id"], "age": "keep" },
                }),
            )
            .await?
            .ensure(StatusCode::CREATED, "split")?;
        Ok(key)
    }

    /// Creates an item with one open question as the owner and returns the item's key and the question's version.
    async fn create_item_with_question(&self) -> Result<(String, String)> {
        let (key, _) = self.create_item(false).await?;
        let asked = self
            .app
            .post(
                &self.owner.session,
                &format!("{}/items/{key}/questions", self.heap_path()),
                json!({ "kind": "question", "text": "Which CA?" }),
            )
            .await?
            .ensure(StatusCode::CREATED, "ask")?;
        Ok((key, asked.body["questions"][0]["version"].to_string()))
    }

    /// Creates an item as the owner and publishes a document on it. Returns its key.
    async fn create_item_with_document(&self) -> Result<String> {
        Ok(self.create_item_with_source("# Plan\n\nDo it.\n").await?.0)
    }

    /// Creates an item as the owner and publishes a document of `source` on it. Returns its key and the key of the
    /// document's first block.
    async fn create_item_with_source(&self, source: &str) -> Result<(String, String)> {
        let (key, _) = self.create_item(false).await?;
        let published = self
            .app
            .post(
                &self.owner.session,
                &format!("{}/items/{key}/documents", self.heap_path()),
                json!({ "title": "Plan", "source": source }),
            )
            .await?
            .ensure(StatusCode::CREATED, "publish")?;
        let block = published.body["blocks"][0]["key"].as_str().context("no block")?;
        Ok((key, block.to_owned()))
    }

    /// Creates an item as the owner with a context, and has `sender` (who puts the heap in their agent heaps) send it
    /// to an agent: only its sender's agent takes it. Returns its key.
    async fn create_item_with_turn(&self, sender: &str, need: &str) -> Result<String> {
        let created = self
            .app
            .post(
                &self.owner.session,
                &format!("{}/items", self.heap_path()),
                json!({ "need": need, "title": "Target", "description": "Why and how" }),
            )
            .await?;
        let key = created.body["key"].as_str().context("item has no key")?.to_owned();
        self.app
            .put_empty(sender, &format!("{}/agent", self.heap_path()))
            .await?
            .ensure(StatusCode::OK, "joining")?;
        self.app
            .post(
                sender,
                &format!("{}/items/{key}/turn", self.heap_path()),
                json!({ "reach": "one" }),
            )
            .await?
            .ensure(StatusCode::CREATED, "send")?;
        Ok(key)
    }

    async fn end_run(&self, session: &str, run: &str) -> Result<()> {
        let path = format!("/api/v1/work/runs/{run}/finish");
        self.app
            .post(session, &path, json!({ "failure": "crashed" }))
            .await?
            .ensure(StatusCode::OK, "finish")?;
        Ok(())
    }

    async fn start_review(&self, session: &str, run: &str) -> Result<()> {
        let path = format!("/api/v1/work/runs/{run}/review");
        self.app
            .post_empty(session, &path)
            .await?
            .ensure(StatusCode::OK, "review")?;
        Ok(())
    }

    /// Claims as `session` until the run holds `key`; the runs of other items it claims on the way stay live.
    /// Returns the run's ID.
    async fn claim_item(&self, session: &str, key: &str) -> Result<String> {
        let heaps = json!({ "heaps": [format!("{}/{}", self.team_slug, self.heap_slug)] });
        for _ in 0..50 {
            let claimed = self.app.post(session, "/api/v1/work/runs", heaps.clone()).await?;
            anyhow::ensure!(claimed.status.is_success(), "claim failed: {}", claimed.body);
            let run = &claimed.body["run"];
            anyhow::ensure!(!run.is_null(), "nothing left to claim");
            if run["item"]["key"].as_str() == Some(key) {
                return Ok(run["id"].as_str().context("run has no id")?.to_owned());
            }
        }
        anyhow::bail!("{key} was not claimed")
    }

    /// Creates an item whose turn is stuck: three claims of it as the owner, each finished as failed. Returns its key.
    /// Creates an item with context, sends it to an agent and has a run reach the goal. Returns its key.
    async fn create_reached_item(&self) -> Result<String> {
        let key = self.create_item_with_turn(&self.owner.session, "critical").await?;
        let run = self.claim_item(&self.owner.session, &key).await?;
        self.app
            .post(
                &self.owner.session,
                &format!("/api/v1/work/runs/{run}/reached"),
                json!({ "result": "Added the context" }),
            )
            .await?
            .ensure(StatusCode::OK, "reached")?;
        Ok(key)
    }

    /// Creates an item with context, sends it to an agent and has a run end by watching a pull request. Returns the
    /// turn's ID.
    async fn create_watching_turn(&self, sender: &str) -> Result<String> {
        let key = self.create_item_with_turn(sender, "critical").await?;
        let run = self.claim_item(sender, &key).await?;
        self.app
            .post(
                sender,
                &format!("/api/v1/work/runs/{run}/watch"),
                json!({ "url": "https://example.test/acme/app/pull/1" }),
            )
            .await?
            .ensure(StatusCode::OK, "watch")?;
        let watches = self
            .app
            .read(
                sender,
                &format!("/api/v1/work/watches?heaps={}/{}", self.team_slug, self.heap_slug),
            )
            .await?;
        let found = watches["watches"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|watch| watch["key"].as_str() == Some(key.as_str()))
            .context("the watch isn't listed")?;
        Ok(found["turn_id"].as_str().context("no turn id")?.to_owned())
    }

    async fn create_stuck_item(&self, sender: &str) -> Result<String> {
        let key = self.create_item_with_turn(sender, "critical").await?;
        for _ in 0..3 {
            let run = self.claim_item(sender, &key).await?;
            self.app
                .post(
                    sender,
                    &format!("/api/v1/work/runs/{run}/finish"),
                    json!({ "failure": "crashed" }),
                )
                .await?
                .ensure(StatusCode::OK, "finish")?;
        }
        Ok(key)
    }

    /// Creates a tag as the owner and returns its ID and version.
    async fn create_tag(&self) -> Result<(String, String)> {
        let created = self
            .app
            .post(
                &self.owner.session,
                &format!("{}/tags", self.heap_path()),
                json!({ "name": self.unique_name("target") }),
            )
            .await?;
        let id = created.body["id"].as_str().context("tag has no id")?.to_owned();
        Ok((id, created.body["version"].to_string()))
    }

    /// Creates a tag of the shared team as the owner and returns its ID and version.
    async fn create_team_tag(&self) -> Result<(String, String)> {
        let created = self
            .app
            .post(
                &self.owner.session,
                &format!("/api/v1/teams/{}/tags", self.team_slug),
                json!({ "name": self.unique_name("team-target") }),
            )
            .await?;
        let id = created.body["id"].as_str().context("team tag has no id")?.to_owned();
        Ok((id, created.body["version"].to_string()))
    }

    /// A new heap in the shared team, created by its admin. Returns its slug.
    async fn new_heap(&self) -> Result<String> {
        let created = self.create_heap().await?;
        Ok(created["slug"].as_str().context("heap has no slug")?.to_owned())
    }

    /// Makes a heap in the shared team as the owner and returns its body.
    async fn create_heap(&self) -> Result<Value> {
        let created = self
            .app
            .post(
                &self.owner.session,
                &format!("/api/v1/teams/{}/heaps", self.team_slug),
                json!({ "name": "Fresh" }),
            )
            .await?
            .ensure(StatusCode::CREATED, "create heap")?;
        Ok(created.body)
    }

    async fn create_note(&self) -> Result<(String, Value)> {
        let (key, _) = self.create_item(false).await?;
        let found = self
            .app
            .read(&self.owner.session, &format!("{}/items/{key}", self.heap_path()))
            .await?;
        Ok((key, found))
    }

    async fn create_task(&self) -> Result<Value> {
        let created = self
            .app
            .post(
                &self.owner.session,
                &format!("{}/items", self.heap_path()),
                json!({ "need": "expected", "title": "A task", "kind": "task" }),
            )
            .await?
            .ensure(StatusCode::CREATED, "create task")?;
        Ok(created.body)
    }

    fn unique_name(&self, prefix: &str) -> String {
        format!("{prefix}{}", self.unique_names.fetch_add(1, Ordering::Relaxed))
    }

    /// A second session of the account's user.
    async fn sign_in(&self, account: &Account) -> Result<String> {
        let id = self.app.user_id(&account.session).await?;
        let grant = self
            .app
            .services
            .start_session(domain::UserId::from_uuid(id.parse()?))
            .await?;
        Ok(grant.token.expose().to_owned())
    }

    /// The body for `body`. `parameter` is what the target made that the body names: a heap, an item or a note.
    /// The ID of a change to the shared heap, suggested in a new run of the owner's.
    async fn suggestion(&self) -> Result<String> {
        self.create_item_with_turn(&self.owner.session, "critical").await?;
        let run = self.app.claimed(&self.owner.session, &self.heap).await?;
        let made = self
            .app
            .send_in_run(
                &self.owner.session,
                &run,
                Method::POST,
                &format!("{}/suggestions", self.heap_path()),
                Some(json!({ "context": self.unique_name("Context"), "why": "It moved" })),
            )
            .await?
            .ensure(StatusCode::CREATED, "suggest")?;
        made.body["id"].as_str().map(str::to_owned).context("no id")
    }

    /// A worker that waits to be let in, once those before it wait no more.
    async fn waiting_worker(&self) -> Result<Value> {
        self.app.clock.advance(domain::worker::CODE_GOOD_FOR);
        let name = json!({ "name": self.unique_name("worker") });
        let asked = self
            .app
            .send(Method::POST, "/api/v1/workers/join", None, Some(name))
            .await?;
        Ok(asked.ensure(StatusCode::CREATED, "join")?.body)
    }

    fn body(&self, body: RequestBody, parameter: &Value) -> Option<Value> {
        match body {
            RequestBody::Empty => None,
            RequestBody::NewPersonalToken => Some(json!({ "name": "ci" })),
            RequestBody::Suggestion => Some(json!({ "context": "Built with Bazel", "why": "It moved" })),
            RequestBody::AcceptSuggestion => Some(json!({})),
            RequestBody::DismissSuggestion => Some(json!({ "because": "Not true any more" })),
            RequestBody::WorkerName => Some(json!({ "name": self.unique_name("worker") })),
            RequestBody::WorkerSecret => Some(json!({ "secret": parameter })),
            RequestBody::WorkerReport => Some(json!({ "version": null, "signed_out_of": [] })),
            RequestBody::NewItem => Some(json!({ "title": "New", "need": "expected" })),
            RequestBody::Rename => Some(json!({ "title": "Renamed" })),
            RequestBody::NoteToStep => Some(json!({ "task_id": parameter["id"] })),
            RequestBody::HeapFromNote => Some(json!({
                "name": self.unique_name("name"),
                "context": "A project.",
                "origin_id": parameter["id"],
            })),
            RequestBody::MoveItem => Some(json!({ "heap_id": parameter["id"] })),
            RequestBody::PlaceItem => Some(json!({ "anchor": parameter["id"], "side": "above" })),
            RequestBody::MoveItems => Some(parameter.clone()),
            RequestBody::NewStep => Some(json!({ "title": "A step" })),
            RequestBody::TickStep => Some(json!({ "state": "ticked" })),
            RequestBody::NewQuestion => Some(json!({ "kind": "question", "text": "Which CA?" })),
            RequestBody::ReplyToQuestion => Some(json!({ "reply": { "comment": "Internal" } })),
            RequestBody::NewComment => Some(json!({ "body": "Use the internal CA." })),
            RequestBody::NewImage => None,
            RequestBody::NewDocument => Some(json!({ "title": "Plan", "source": "# Plan\n\nDo it.\n" })),
            RequestBody::SendToAgent => Some(json!({ "reach": "one" })),
            RequestBody::RedoTurn => Some(json!({ "line": "Use the new CA." })),
            RequestBody::Claim => Some(json!({ "heaps": [format!("{}/{}", self.team_slug, self.heap_slug)] })),
            RequestBody::Reached => {
                Some(json!({ "result": "Added the context", "links": ["https://example.test/pr/1"] }))
            }
            RequestBody::HandBack => Some(json!({ "reason": "Nothing to do" })),
            RequestBody::Watch => Some(json!({ "url": "https://example.test/acme/app/pull/1" })),
            RequestBody::FireWatch => Some(json!({ "what": "- Merged." })),
            RequestBody::Finish => Some(json!({})),
            RequestBody::NewTag => Some(json!({ "name": self.unique_name("new") })),
            RequestBody::RenameTag => Some(json!({ "name": self.unique_name("renamed") })),
            RequestBody::Name => Some(json!({ "name": self.unique_name("name") })),
            RequestBody::HeapContext => Some(json!({ "context": "Where the work is reviewed" })),
            RequestBody::HeapLinks => Some(json!({ "links": [{ "name": "Repo", "url": "https://example.com" }] })),
            RequestBody::Weights => Some(json!({ "need": 11 })),
            RequestBody::HeapPriority => Some(json!({ "priority": 3 })),
            RequestBody::RankingPreview => Some(json!({})),
            RequestBody::ItemOpening => Some(json!({ "item_opening": "full_screen" })),
            RequestBody::DisplayName => Some(json!({ "display_name": self.unique_name("Name") })),
        }
    }

    /// The session that sends the item an endpoint works on: the caller's own, or the owner's when they can't send (an
    /// outsider or no one).
    fn sender<'a>(&'a self, session: Option<&'a str>, caller: Caller) -> &'a str {
        match session {
            Some(session) if !matches!(caller, Caller::Outsider) => session,
            _ => &self.owner.session,
        }
    }

    /// Prepares what `endpoint` needs, then calls it as `caller`, with the heap archived for the call when asked.
    async fn call(&self, endpoint: &Endpoint, caller: Caller, archived: bool) -> Result<TestResponse> {
        // A send is refused in a heap outside the sender's agent heaps, and an earlier call may have taken it out.
        self.app.accept_heap(&self.owner.session, &self.heap).await?;
        let account = self.account(caller);
        let mut session = account.map(|a| a.session.clone());
        let mut path = endpoint
            .path
            .replace("{heap}", &self.heap_slug)
            .replace("{team}", &self.team_slug);
        let mut if_match = None;
        let mut parameter = Value::Null;
        match endpoint.target {
            Target::Nothing | Target::Heap => {}
            Target::Search => path.push_str("?q=rotate"),
            Target::HeapVersion => {
                let heap = self.app.get(&self.owner.session, &self.heap_path()).await?;
                if_match = Some(heap.body["version"].to_string());
            }
            Target::FreshHeap => {
                path = endpoint
                    .path
                    .replace("{heap}", &self.new_heap().await?)
                    .replace("{team}", &self.team_slug);
            }
            Target::Team => {
                let team = self
                    .app
                    .get(&self.owner.session, &format!("/api/v1/teams/{}", self.team_slug))
                    .await?;
                if_match = Some(team.body["version"].to_string());
            }
            Target::Me => {
                if let Some(session) = &session {
                    let me = self.app.me(session).await?;
                    if_match = Some(me["user"]["version"].to_string());
                }
            }
            Target::PersonalToken => {
                // Anonymous callers get a token's shape and no token, and are refused before it matters.
                let mut id = "7a1f9c2e-0d0b-4f5e-9a39-6c1e5d2b8f40".to_owned();
                if let Some(session) = &session {
                    let made = self.app.make_personal_token(session, "ci", None).await?;
                    id = made.body["token"]["id"]
                        .as_str()
                        .context("no personal token made")?
                        .to_owned();
                }
                path = path.replace("{id}", &id);
            }
            Target::Suggestion => path = path.replace("{suggestion}", &self.suggestion().await?),
            Target::RoomToJoin => {
                self.waiting_worker().await?;
                self.app.clock.advance(domain::worker::CODE_GOOD_FOR);
            }
            Target::WaitingWorker => {
                let asked = self.waiting_worker().await?;
                path = path.replace("{code}", asked["code"].as_str().context("a code")?);
                parameter = asked["secret"].clone();
            }
            Target::Queue => path.push_str(&format!("?heaps={}/{}", self.team_slug, self.heap_slug)),
            Target::Claimable => {
                // Only a member can take work, so an outsider's or anonymous call finds the owner's send.
                let sender = match session.as_deref() {
                    Some(session) if !matches!(caller, Caller::Outsider) => session,
                    _ => &self.owner.session,
                };
                self.create_item_with_turn(sender, "critical").await?;
            }
            // Sent by the caller, or the owner's when the caller can't send.
            Target::StuckItem => {
                let sender = self.sender(session.as_deref(), caller);
                path = path.replace("{item}", &self.create_stuck_item(sender).await?);
            }
            Target::WatchingTurn => {
                let sender = self.sender(session.as_deref(), caller);
                path = path.replace("{turn}", &self.create_watching_turn(sender).await?);
            }
            Target::ReachedItem => path = path.replace("{item}", &self.create_reached_item().await?),
            Target::OwnAgent => {
                if let Some(session) = session.as_deref() {
                    let claimed = self
                        .app
                        .post(session, "/api/v1/work/runs", json!({ "agent": "laptop" }))
                        .await?;
                    anyhow::ensure!(claimed.status.is_success(), "claim failed: {}", claimed.body);
                }
                path = path.replace("{agent}", "laptop");
            }
            Target::OwnRun | Target::EndedRun | Target::ReviewedRun => {
                let run = match session.as_deref() {
                    // Only a member of the team can claim in its heap.
                    Some(_) if matches!(caller, Caller::Outsider) => "7a1f9c2e-0d0b-4f5e-9a39-6c1e5d2b8f40".to_owned(),
                    Some(session) => {
                        let key = self.create_item_with_turn(session, "critical").await?;
                        let run = self.claim_item(session, &key).await?;
                        if !matches!(endpoint.target, Target::OwnRun) {
                            self.end_run(session, &run).await?;
                        }
                        if matches!(endpoint.target, Target::ReviewedRun) {
                            self.start_review(session, &run).await?;
                        }
                        run
                    }
                    None => "7a1f9c2e-0d0b-4f5e-9a39-6c1e5d2b8f40".to_owned(),
                };
                path = path.replace("{run}", &run);
            }
            Target::OpenItem | Target::ClosedItem => {
                let closed = matches!(endpoint.target, Target::ClosedItem);
                let (key, version) = self.create_item(closed).await?;
                path = path.replace("{item}", &key);
                if_match = Some(version);
            }
            Target::ItemAndSecondHeap => {
                let (key, version) = self.create_item(false).await?;
                path = path.replace("{item}", &key);
                if_match = Some(version);
                // The body reads the heap's ID from here, as it reads a parameter's.
                parameter = self.create_heap().await?;
            }
            Target::ItemAndAnchor => {
                let (key, version) = self.create_item(false).await?;
                path = path.replace("{item}", &key);
                if_match = Some(version);
                // The body reads the anchor's ID from here.
                parameter = self.create_task().await?;
            }
            Target::ItemsAndSecondHeap => {
                let (key, _) = self.create_item(false).await?;
                let item = self
                    .app
                    .get(&self.owner.session, &format!("{}/items/{key}", self.heap_path()))
                    .await?;
                let heap = self.create_heap().await?;
                // The body reads both from here.
                parameter = json!({ "heap_id": heap["id"], "items": [{ "id": item.body["id"], "version": item.body["version"] }] });
            }
            Target::TaskWithStep => {
                let (key, version) = self.create_task_with_step().await?;
                path = path.replace("{item}", &key).replace("{step}", "1");
                if_match = Some(version);
            }
            Target::NoteAndTask => {
                let (key, _) = self.create_item(false).await?;
                path = path.replace("{item}", &key);
                // The body reads the task's ID from here.
                parameter = self.create_task().await?;
            }
            Target::NoteForHeap => {
                let (_, note) = self.create_note().await?;
                // The body reads the note's ID from here.
                parameter = note;
            }
            Target::NoteWithTaskMade => {
                let key = self.create_note_with_task_made().await?;
                path = path.replace("{item}", &key);
            }
            Target::ItemWithDocument => {
                let key = self.create_item_with_document().await?;
                path = path.replace("{item}", &key).replace("{document}", "1");
            }
            Target::ItemWithTwoVersions => {
                let key = self.create_item_with_document().await?;
                self.app
                    .post(
                        &self.owner.session,
                        &format!("{}/items/{key}/documents/1/versions", self.heap_path()),
                        json!({ "title": "Plan", "source": "# Plan\n\nDo it today.\n" }),
                    )
                    .await?
                    .ensure(StatusCode::CREATED, "publish")?;
                path = path.replace("{item}", &key).replace("{document}", "1");
            }
            Target::ItemWithDocumentComment => {
                let key = self.create_item_with_document().await?;
                self.app
                    .post(
                        &self.owner.session,
                        &format!("{}/items/{key}/documents/1/comments", self.heap_path()),
                        json!({ "body": "A first comment." }),
                    )
                    .await?
                    .ensure(StatusCode::CREATED, "comment")?;
                path = path
                    .replace("{item}", &key)
                    .replace("{document}", "1")
                    .replace("{comment}", "1");
            }
            Target::ItemWithHtmlBlock => {
                let (key, block) = self.create_item_with_source("```html\n<b>Mockup</b>\n```\n").await?;
                path = path
                    .replace("{item}", &key)
                    .replace("{document}", "1")
                    .replace("{version}", "1")
                    .replace("{key}", &block);
            }
            Target::ItemWithImage => {
                let (key, _) = self.create_item(false).await?;
                let uploaded = self
                    .app
                    .send_bytes(
                        Method::POST,
                        &format!("{}/items/{key}/images", self.heap_path()),
                        Some(&self.owner.session),
                        PNG.to_vec(),
                        &[common::CSRF],
                    )
                    .await?
                    .ensure(StatusCode::CREATED, "upload")?;
                let sha = uploaded.body["address"]
                    .as_str()
                    .and_then(|address| address.strip_prefix("image:"))
                    .context("no address")?;
                path = path.replace("{item}", &key).replace("{sha}", sha);
            }
            Target::ItemWithQuestion => {
                let (key, version) = self.create_item_with_question().await?;
                path = path.replace("{item}", &key).replace("{question}", "1");
                if_match = Some(version);
            }
            Target::Tag => {
                let (id, version) = self.create_tag().await?;
                path = path.replace("{tag_id}", &id);
                if_match = Some(version);
            }
            Target::TeamTag => {
                let (id, version) = self.create_team_tag().await?;
                path = path.replace("{tag_id}", &id);
                if_match = Some(version);
            }
            Target::FreshSession => {
                session = match account {
                    Some(account) => Some(self.sign_in(account).await?),
                    None => None,
                };
            }
        }
        let mut headers = vec![("x-csrf-protection", "1")];
        if let Some(version) = &if_match {
            headers.push(("if-match", version));
        }
        // An HTML block is served only to a frame.
        if matches!(endpoint.target, Target::ItemWithHtmlBlock) {
            headers.push(("sec-fetch-dest", "iframe"));
        }

        if archived {
            self.app.set_heap_archived(&self.heap, true).await?;
        }
        let response = if matches!(endpoint.body, RequestBody::NewImage) {
            self.app
                .send_bytes(
                    endpoint.method.clone(),
                    &format!("/api/v1{path}"),
                    session.as_deref(),
                    PNG.to_vec(),
                    &headers,
                )
                .await
        } else {
            self.app
                .send_with(
                    endpoint.method.clone(),
                    &format!("/api/v1{path}"),
                    session.as_deref(),
                    self.body(endpoint.body, &parameter),
                    &headers,
                )
                .await
        };
        if archived {
            self.app.set_heap_archived(&self.heap, false).await?;
        }
        response
    }
}

impl World {
    /// Calls every one of `endpoints` as each of `callers`, with the heap `archived` or not, and names the answers that
    /// aren't the expected ones.
    async fn mismatches(&self, endpoints: Vec<Endpoint>, callers: &[Caller], archived: bool) -> Result<Vec<String>> {
        let mut mismatches = Vec::new();
        for endpoint in endpoints {
            for &caller in callers {
                let response = self.call(&endpoint, caller, archived).await?;
                let (got, want) = (Outcome::of(&response), expected_outcome(&endpoint, caller, archived));
                if got != want {
                    mismatches.push(format!(
                        "{} {} as {caller:?}: got {got:?}, want {want:?}",
                        endpoint.method, endpoint.path
                    ));
                }
            }
        }
        Ok(mismatches)
    }
}

#[gtest]
#[tokio::test]
async fn every_endpoint_answers_each_caller_as_the_table_says() -> Result<()> {
    // Arrange
    let world = World::build().await?;
    let callers = [Caller::Anonymous, Caller::Outsider, Caller::Owner];

    // Act
    let mismatches = world.mismatches(endpoints(), &callers, false).await?;

    // Assert
    expect_that!(mismatches, is_empty());
    Ok(())
}

#[gtest]
#[tokio::test]
async fn archived_heaps_refuse_writes_and_allow_reads() -> Result<()> {
    // Arrange
    let world = World::build().await?;
    let heap_endpoints = endpoints()
        .into_iter()
        .filter(|e| matches!(e.access, Access::Heap { .. }))
        .collect();

    // Act
    let mismatches = world.mismatches(heap_endpoints, &[Caller::Owner], true).await?;

    // Assert
    expect_that!(mismatches, is_empty());
    Ok(())
}

#[gtest]
#[test]
fn every_endpoint_is_in_the_table() -> Result<()> {
    // Arrange
    let spec = serde_json::to_value(api::openapi())?;
    let paths = spec["paths"].as_object().context("spec has no paths")?;
    let documented: BTreeSet<String> = paths
        .iter()
        .flat_map(|(path, item)| {
            let methods = item
                .as_object()
                .map(|m| m.keys().cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            methods
                .into_iter()
                .map(move |method| format!("{} {path}", method.to_uppercase()))
        })
        .filter(|route| !route.starts_with("PARAMETERS "))
        .collect();

    // Act
    let tabled: BTreeSet<String> = endpoints()
        .iter()
        .map(|e| format!("{} /api/v1{}", e.method, e.path))
        .collect();

    // Assert
    expect_that!(
        documented.difference(&tabled).collect::<Vec<_>>(),
        is_empty(),
        "endpoints missing from the table"
    );
    expect_that!(
        tabled.difference(&documented).collect::<Vec<_>>(),
        is_empty(),
        "table rows with no endpoint"
    );
    Ok(())
}

/// The OpenAPI document offers the bearer scheme on an operation exactly when its handler takes a token: every
/// operation that lists the session scheme is called with a working personal token and nothing else, and answers
/// `401 unauthenticated` if and only if the document leaves the bearer scheme off. Path parameters are a made-up ID
/// and bodies are empty, so most calls fail later, on what they name; only the `401` counts.
#[gtest]
#[tokio::test]
async fn the_bearer_scheme_is_offered_exactly_where_a_token_is_taken() -> Result<()> {
    // Arrange
    let (app, session, _) = registered().await?;
    let made = app.make_personal_token(&session, "ci", None).await?;
    let token = made.body["secret"].as_str().context("no secret")?.to_owned();
    let spec = serde_json::to_value(api::openapi())?;
    let paths = spec["paths"].as_object().context("spec has no paths")?;
    let made_up = "7a1f9c2e-0d0b-4f5e-9a39-6c1e5d2b8f40";
    let mut mismatches = Vec::new();

    // Act
    for (path, item) in paths {
        let url = path
            .split('/')
            .map(|segment| if segment.starts_with('{') { made_up } else { segment })
            .collect::<Vec<_>>()
            .join("/");
        for (method, operation) in item.as_object().into_iter().flatten() {
            let schemes: BTreeSet<&str> = operation["security"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|requirement| requirement.as_object())
                .flat_map(|requirement| requirement.keys().map(String::as_str))
                .collect();
            if !schemes.contains("session") {
                continue;
            }
            let method = Method::from_bytes(method.to_uppercase().as_bytes())?;
            let body = matches!(method, Method::POST | Method::PUT | Method::PATCH).then(|| json!({}));
            let response = app.send_bearer(method.clone(), &url, &token, body).await?;
            let refused = Outcome::of(&response) == Outcome::problem(StatusCode::UNAUTHORIZED, "unauthenticated");
            let offered = schemes.contains("bearer");
            if refused == offered {
                let says = if offered { "offers" } else { "leaves off" };
                mismatches.push(format!(
                    "{method} {path}: the document {says} the bearer scheme, but a token got {}",
                    response.status
                ));
            }
        }
    }

    // Assert
    expect_that!(mismatches, is_empty());
    Ok(())
}
