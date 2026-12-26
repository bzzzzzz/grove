use domain::comment::CommentError;
use domain::heap::{Heap, HeapParentError, MAX_TEAM_HEAPS};
use domain::item::ItemError;
use domain::item::MAX_HEAP_OPEN_ITEMS;
use domain::question::QuestionError;
use domain::ranking::PlaceError;
use domain::run::{NotReached, RunError};
use domain::step::StepError;
use domain::team::TeamError;
use domain::turn::TurnError;
use domain::{Duration, HeapId, ItemId, TagId, ValidationError, Version};
use store::StoreError;

use crate::tags::MergeReach;

/// Why a use case failed. `api` maps each variant to an HTTP status and a stable code.
#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error("invalid input")]
    Invalid(#[from] ValidationError),
    /// The resource doesn't exist, or it isn't in a team of the caller.
    #[error("not found")]
    NotFound,
    #[error("not signed in")]
    Unauthenticated,
    /// A personal token that was revoked.
    #[error("the token was revoked")]
    TokenRevoked,
    /// A personal token whose time passed.
    #[error("the token has expired")]
    TokenExpired,
    /// Too many diffs are running; try again.
    #[error("the server is busy; try again shortly")]
    Busy { retry_after: Duration },
    /// Another user or team has the username or team slug, or another heap of the team has the heap slug. `hint` is
    /// a free one to offer instead, when the use case looked for one.
    #[error("this slug is taken")]
    HandleTaken,
    #[error("heap {heap_id} is archived")]
    HeapArchived { heap_id: HeapId },
    /// A send, or a request for changes, in a heap the sender's agent doesn't take work from.
    #[error("your agent doesn't take work from heap {heap_id}")]
    HeapNotAgents { heap_id: HeapId },
    /// The heap asked to be a parent can't be one.
    #[error(transparent)]
    HeapParent(#[from] HeapParentError),
    /// Publishing a document on an item that has the most documents it may.
    #[error("an item can have at most {} documents", domain::document::MAX_DOCUMENTS)]
    TooManyDocuments,
    /// Publishing a version of a document that has the most versions it may.
    #[error("a document can have at most {} versions", domain::document::MAX_VERSIONS)]
    TooManyVersions,
    /// Uploading a new image to an item that stores the most images it may.
    #[error("an item can hold at most {max} images")]
    TooManyItemImages { max: u32 },
    /// Uploading a new image that would take an item's images past the most bytes they may take together.
    #[error("an item's images can take at most {max_bytes} bytes together")]
    ItemImagesTooLarge { max_bytes: u64 },
    /// Making a personal token for a user who has the most live ones they may.
    #[error("you have {max} live personal tokens, the most you can have; revoke one first")]
    TooManyPersonalTokens { max: u64 },
    /// Naming a new agent (or bringing a removed one back) for a user who has the most live agents they may.
    #[error("you have {max} agents, the most you can have; remove one first")]
    TooManyAgents { max: usize },
    /// Making a heap in a team that has the most heaps it may.
    #[error("a team may have at most {} heaps", MAX_TEAM_HEAPS)]
    TooManyHeaps,
    /// Adding, reopening or moving an item into a heap that has the most non-closed items it may.
    #[error(
        "a heap may hold at most {} items that aren't closed; close some first",
        MAX_HEAP_OPEN_ITEMS
    )]
    HeapFull,
    /// Archiving a heap without the request saying its active descendants go with it; `heaps` are those, in the
    /// order of the walk below the heap.
    #[error("This heap has heaps under it; archive them with it or move them first")]
    HeapHasDescendants { heaps: Vec<Heap> },
    /// Renaming or archiving a team's root heap, which follows the team.
    #[error(
        "The team's root heap follows the team: it can't be renamed or archived on its own; rename the team instead"
    )]
    RootHeapFixed,
    /// Suggesting a change to a heap that has it already.
    #[error("the heap's context and links already say that")]
    NothingSuggested,
    /// Answering a suggested change that was accepted, dismissed or replaced.
    #[error("This suggestion was already answered.")]
    SuggestionEnded,
    /// Accepting a suggested change as it is after the person changed the same part of the heap.
    #[error("The same part of the heap has changed since. Edit the suggestion, then accept it.")]
    SuggestionConflict,
    /// Unarchiving a heap whose parent is still archived.
    #[error("The heap this one is under is archived; unarchive that one first")]
    HeapParentArchived,
    #[error("this changed since you loaded it (version {} expected, {} current)", expected.get(), current.get())]
    VersionConflict { expected: Version, current: Version },
    #[error(transparent)]
    Item(#[from] ItemError),
    /// An item can't be placed where it was asked to.
    #[error(transparent)]
    Place(#[from] PlaceError),
    #[error(transparent)]
    Step(#[from] StepError),
    #[error(transparent)]
    Question(#[from] QuestionError),
    #[error(transparent)]
    Comment(#[from] CommentError),
    #[error(transparent)]
    Turn(#[from] TurnError),
    /// A run that can't take the write, or a write a run is refused.
    #[error(transparent)]
    Run(#[from] RunError),
    /// A watch fired after its turn ended or its watch was cleared.
    #[error("This watch is over.")]
    WatchOver,
    /// `work reached` on an item that is not at the turn's goal.
    #[error(transparent)]
    NotReached(#[from] NotReached),
    /// A tag ID in the request doesn't name a tag of the item's heap.
    #[error("tag {tag_id} is not a tag of this heap")]
    TagNotInHeap { tag_id: TagId },
    /// A tag ID in the request doesn't name a tag in use of the request's team.
    #[error("tag {tag_id} is not a tag of this team")]
    TagNotInTeam { tag_id: TagId },
    /// The blocker in the request isn't an item of the blocked item's heap.
    #[error("item {item_id} is not an item of this heap")]
    BlockerNotInHeap { item_id: ItemId },
    /// The item to make a new one from isn't an item of the heap the new one is made in.
    #[error("item {item_id} is not an item of this heap")]
    OriginNotInHeap { item_id: ItemId },
    /// The task a note is made a step of isn't a task of the note's heap, or isn't there for the caller.
    #[error("item {item_id} is not an item of this heap")]
    StepTaskNotInHeap { item_id: ItemId },
    /// Only a note is split.
    #[error("item {item_id} is not a note, so nothing is made from it")]
    OriginNotANote { item_id: ItemId },
    /// Nothing is made from an item that is done, won't do or became.
    #[error("item {item_id} is closed, so nothing can be made from it")]
    OriginClosed { item_id: ItemId },
    /// A note can become other items only once something was made from it.
    #[error("nothing was made from item {item_id}")]
    NothingMade { item_id: ItemId },
    #[error("item {item_id} is closed, so nothing can wait for it")]
    BlockerClosed { item_id: ItemId },
    /// The blocker already waits, directly or through others, for the item being blocked.
    #[error("item {item_id} already waits for this item, so it can't block it")]
    BlockingCycle { item_id: ItemId },
    /// The heap an item is moved to doesn't exist, or is in a team the caller isn't in. One error for both, so a
    /// stranger learns nothing about other teams' heaps.
    #[error("there is no heap {heap_id} to move the item to")]
    MoveTargetNotFound { heap_id: HeapId },
    /// A note that open heaps were made from can't leave its team, since a run's `became` defines the tasks in those
    /// heaps.
    #[error("item {item_id} has heaps made from it, so it can't move to another team")]
    NoteHasHeaps { item_id: ItemId },
    #[error(transparent)]
    Team(#[from] TeamError),
    #[error("a tag called {name:?} already exists here")]
    TagNameTaken { name: String },
    /// The name is a team tag of the heap's team; `name` is the team tag's, as stored.
    #[error("{name:?} is a team tag; use it instead")]
    TeamTagNameTaken { name: String },
    /// A team tag write that would merge heap tags was not confirmed with the token of their current reach.
    #[error(
        "{name:?} merges {} into the team tag",
        heap_tags(reach.entries.len())
    )]
    TagMergeUnconfirmed { name: String, reach: MergeReach },
    /// The random source failed, so no item key could be made.
    #[error("random source failed: {0}")]
    RandomSource(String),
    #[error("a blocking task failed: {0}")]
    BlockingTask(String),
    #[error("storage failed")]
    Store(#[from] StoreError),
}

impl ServiceError {
    /// The conflict of a write that found its row no longer at version `expected`, read in the same use case.
    pub(crate) const fn written_since(expected: Version) -> Self {
        Self::VersionConflict {
            expected,
            current: expected.next(),
        }
    }
}

/// Refuses a write by somebody who last saw another version than the `current` one.
pub(crate) fn check_version(current: Version, expected: Version) -> Result<(), ServiceError> {
    if current == expected {
        Ok(())
    } else {
        Err(ServiceError::VersionConflict { expected, current })
    }
}

/// A duplicate-key failure on a write that sets a handle means another row has it.
pub(crate) fn handle_taken_on_duplicate(err: StoreError) -> ServiceError {
    match err {
        StoreError::Duplicate(_) => ServiceError::HandleTaken,
        other => ServiceError::Store(other),
    }
}

/// "1 heap tag", "3 heap tags".
fn heap_tags(count: usize) -> String {
    match count {
        1 => "1 heap tag".to_owned(),
        n => format!("{n} heap tags"),
    }
}
