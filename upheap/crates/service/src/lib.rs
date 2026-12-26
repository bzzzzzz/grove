//! Use cases for Upheap.
//!
//! Every use case takes the caller's [`Principal`], checks the permission it needs before anything else, runs
//! in one transaction, and records its audit entry in that same transaction.

mod access;
pub mod account_history;
pub mod across_heaps;
pub mod agent_heaps;
pub mod agents;
mod audit;
pub mod audit_log;
pub mod auth;
mod clock;
pub mod comments;
mod diff_budget;
pub mod document_comments;
pub mod documents;
mod error;
pub mod handles;
pub mod heaps;
mod item_writes;
pub mod items;
pub mod me;
pub mod moves;
mod personal;
pub mod personal_tokens;
mod placing;
pub mod questions;
mod random;
mod record;
pub mod search;
mod sight;
mod splitting;
pub mod steps;
pub mod suggestions;
pub mod tags;
pub mod teams;
pub mod turns;
pub mod waiting;
pub mod work;
pub mod workers;

use std::sync::{Arc, Mutex};

use domain::{Duration, RunId, Timestamp, UserId};
use store::{DatabaseConnection, DatabaseTransaction, TransactionTrait};
use uuid::Uuid;

pub use clock::{Clock, SystemClock};
pub use error::ServiceError;
pub use random::{RandomSource, SystemRandom};
pub use sight::Sees;
pub use store::StoreError;

/// The authenticated caller of a use case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Principal {
    pub user_id: UserId,
    /// The run the request is made in, when an agent makes it (the `Upheap-Run` header). Only the API sets it; a
    /// write made in a run is held to what a run may do (architecture.md, Data model, Runs).
    pub run: Option<RunId>,
    /// The run whose review the request is made in (the `Upheap-Review` header). Only the API sets it; the run stays
    /// `None`, so nothing that reads `run` changes meaning (architecture.md, Data model, Runs).
    pub review: Option<RunId>,
    /// Whose reach limits what the caller sees. Only the API sets it, from the token.
    pub sees: Sees,
}

impl Principal {
    /// `user_id` acting themselves, in no run and no review.
    pub(crate) const fn outside_run(user_id: UserId) -> Self {
        Self {
            user_id,
            run: None,
            review: None,
            sees: Sees::Everything,
        }
    }

    /// The same caller, writing in `run`.
    pub(crate) const fn in_run(self, run: RunId) -> Self {
        Self { run: Some(run), ..self }
    }
}

/// Deployment settings the use cases depend on.
#[derive(Clone, Debug)]
pub struct Settings {
    /// How long a web session lasts after sign-in.
    pub session_ttl: Duration,
    /// `BASE_URL`, without a trailing slash: the address links the server shows start with, such as the link to an
    /// item.
    pub base_url: String,
}

/// The most bytes an uploaded image may have.
pub const IMAGE_MAX_BYTES: usize = 5 * 1024 * 1024;

/// The rows of a page: of closed items, of a history, or of what the person's agents did.
pub(crate) const PAGE_SIZE: u64 = 50;

/// The rows a page's query reads: one more than it shows, which tells whether another page follows ([`cut_page`]).
pub(crate) const PAGE_QUERY: u64 = PAGE_SIZE + 1;

/// Entry point to every use case. Cheap to clone.
#[derive(Clone)]
pub struct Services {
    db: DatabaseConnection,
    clock: Arc<dyn Clock>,
    /// Randomness for item keys.
    random: Arc<dyn RandomSource>,
    settings: Arc<Settings>,
    /// Counts IDs made in the same millisecond, so they still sort in the order they were made.
    id_context: Arc<Mutex<uuid::ContextV7>>,
    /// Bounds the document diffs running at once. A diff can take its whole budget, so half the cores leave the rest
    /// serving.
    diff_permits: Arc<tokio::sync::Semaphore>,
    /// The workers that are let in and the live runs' tokens, in memory only (`workers.rs`).
    workers: Arc<workers::Workers>,
}

impl Services {
    pub fn new(
        db: DatabaseConnection,
        clock: Arc<dyn Clock>,
        random: Arc<dyn RandomSource>,
        settings: Settings,
    ) -> Self {
        let diff_permits = Arc::new(tokio::sync::Semaphore::new(
            (std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get) / 2).max(1),
        ));
        Self {
            db,
            clock,
            random,
            settings: Arc::new(settings),
            id_context: Arc::new(Mutex::new(uuid::ContextV7::new())),
            diff_permits,
            workers: Arc::default(),
        }
    }

    /// The current time from the injected clock.
    pub fn now(&self) -> Timestamp {
        self.clock.now()
    }

    /// Begins the transaction a use case runs in. Dropped without [`commit`], it writes nothing.
    async fn begin(&self) -> Result<DatabaseTransaction, ServiceError> {
        Ok(self.db.begin().await.map_err(StoreError::from)?)
    }

    /// A new UUIDv7 whose time part comes from the injected clock, so IDs sort with `created_at`. IDs made in the
    /// same millisecond by this process sort in the order they were made, so audit entries of one use case, and of
    /// writes in quick succession, read back in order.
    fn new_id(&self, now: Timestamp) -> Uuid {
        let millis = u64::try_from(now.as_millis()).unwrap_or(0);
        let ts = uuid::Timestamp::from_unix(&*self.id_context, millis / 1000, ((millis % 1000) * 1_000_000) as u32);
        Uuid::new_v7(ts)
    }
}

/// Saves what `txn` wrote.
async fn commit(txn: DatabaseTransaction) -> Result<(), ServiceError> {
    Ok(txn.commit().await.map_err(StoreError::from)?)
}

/// Cuts `rows`, read with [`PAGE_QUERY`], to a page. When another follows, says where it starts: the `cursor` of the
/// last row kept.
fn cut_page<T, C>(rows: &mut Vec<T>, cursor: impl FnOnce(&T) -> Option<C>) -> Option<C> {
    let has_more = rows.len() as u64 > PAGE_SIZE;
    rows.truncate(usize::try_from(PAGE_SIZE).unwrap_or(usize::MAX));
    rows.last().filter(|_| has_more).and_then(cursor)
}
