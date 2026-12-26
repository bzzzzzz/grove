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
pub mod items;
pub mod me;
pub mod moves;
mod personal;
pub mod personal_tokens;
mod placing;
pub mod questions;
mod random;
mod run_tokens;
pub mod search;
mod splitting;
pub mod steps;
pub mod tags;
pub mod teams;
pub mod turns;
pub mod waiting;
pub mod work;

use std::sync::{Arc, Mutex};

use across_heaps::MAX_HEAPS_PER_REQUEST;
use domain::item::MAX_HEAP_OPEN_ITEMS;
use domain::{Duration, RunId, Timestamp, UserId};
use store::DatabaseConnection;
use uuid::Uuid;

pub use clock::{Clock, ManualClock, SystemClock};
pub use error::ServiceError;
pub use random::{RandomSource, ScriptedRandom, SystemRandom};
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
}

/// Deployment settings the use cases depend on.
#[derive(Clone, Debug)]
pub struct Settings {
    /// How long a web session lasts after sign-in.
    pub session_ttl: Duration,
    /// `BASE_URL`, without a trailing slash: the address links the server shows start with, such as the link to an
    /// item.
    pub base_url: String,
    /// The limits on a document's images.
    pub documents: DocumentLimits,
}

/// What a document's images may be, set by the server's settings.
#[derive(Clone, Copy, Debug)]
pub struct DocumentLimits {
    /// The most bytes an uploaded image may have.
    pub image_max_bytes: u64,
    /// The most distinct images one version of a document may reference.
    pub max_images: u32,
    /// The most images one item may store, whether a version names them or not.
    pub item_max_images: u32,
    /// The most bytes the images of one item may take together.
    pub item_images_max_bytes: u64,
}

impl Default for DocumentLimits {
    /// 5 MiB an image, 20 images a version, 100 images and 100 MiB an item.
    fn default() -> Self {
        Self {
            image_max_bytes: 5 * 1024 * 1024,
            max_images: 20,
            item_max_images: 100,
            item_images_max_bytes: 100 * 1024 * 1024,
        }
    }
}

impl Default for Settings {
    /// 30-day sessions, `http://localhost:8080` as the base URL and the default document limits.
    fn default() -> Self {
        Self {
            session_ttl: Duration::from_days(30),
            base_url: "http://localhost:8080".to_owned(),
            documents: DocumentLimits::default(),
        }
    }
}

/// The rows of a page: of closed items, of a history, or of what the person's agents did.
pub(crate) const PAGE_SIZE: u64 = 50;

/// Entry point to every use case. Cheap to clone.
#[derive(Clone)]
pub struct Services {
    db: DatabaseConnection,
    clock: Arc<dyn Clock>,
    /// Randomness for item keys.
    random: Arc<dyn RandomSource>,
    /// The most non-closed items a heap may hold.
    max_open_items: usize,
    /// The most heaps one request ranks.
    max_heaps_per_request: usize,
    /// The rows of a page: of closed items, of a history, or of what the person's agents did.
    page_size: u64,
    settings: Arc<Settings>,
    /// Counts IDs made in the same millisecond, so they still sort in the order they were made.
    id_context: Arc<Mutex<uuid::ContextV7>>,
    /// Bounds the document diffs running at once. A diff can take its whole budget, so half the cores leave the rest
    /// serving.
    diff_permits: Arc<tokio::sync::Semaphore>,
    /// The live runs' tokens: the SHA-256 of each secret, and the run it belongs to. In memory only (`run_tokens.rs`).
    run_tokens: Arc<Mutex<std::collections::HashMap<String, RunId>>>,
}

impl Services {
    pub fn new(db: DatabaseConnection, clock: Arc<dyn Clock>, settings: Settings) -> Self {
        let diff_permits = Arc::new(tokio::sync::Semaphore::new(
            (std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get) / 2).max(1),
        ));
        Self {
            db,
            clock,
            random: Arc::new(SystemRandom),
            max_open_items: MAX_HEAP_OPEN_ITEMS,
            max_heaps_per_request: MAX_HEAPS_PER_REQUEST,
            page_size: PAGE_SIZE,
            settings: Arc::new(settings),
            id_context: Arc::new(Mutex::new(uuid::ContextV7::new())),
            diff_permits,
            run_tokens: Arc::default(),
        }
    }

    /// Draws item keys from `random` in place of the system's random source.
    #[must_use]
    pub fn with_random(mut self, random: Arc<dyn RandomSource>) -> Self {
        self.random = random;
        self
    }

    /// Caps a heap at `n` non-closed items in place of [`MAX_HEAP_OPEN_ITEMS`], so the cap can be tested without
    /// making that many items.
    #[must_use]
    pub fn with_max_open_items(mut self, n: usize) -> Self {
        self.max_open_items = n;
        self
    }

    /// Caps the heaps one request ranks at `n` in place of [`MAX_HEAPS_PER_REQUEST`], so the cap can be tested without
    /// making that many heaps.
    #[must_use]
    pub fn with_max_heaps_per_request(mut self, n: usize) -> Self {
        self.max_heaps_per_request = n;
        self
    }

    /// Pages of `n` rows in place of [`PAGE_SIZE`], so paging can be tested without making that many.
    #[must_use]
    pub fn with_page_size(mut self, n: u64) -> Self {
        self.page_size = n;
        self
    }

    /// The current time from the injected clock.
    pub fn now(&self) -> Timestamp {
        self.clock.now()
    }

    /// The limits on a document's images.
    pub fn document_limits(&self) -> DocumentLimits {
        self.settings.documents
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
