//! Persistence for Upheap.
//!
//! Repository functions take any connection or transaction (`&impl ConnectionTrait`), so the service layer
//! decides transaction boundaries. Rows are converted to domain types here, and rows that break a domain rule
//! are rejected as [`StoreError::CorruptRow`] rather than passed on.

pub mod agent_heaps;
pub mod agents;
pub mod audit;
mod codes;
pub mod comments;
pub mod documents;
mod entities;
mod error;
pub mod heap_priorities;
pub mod heaps;
pub mod items;
pub mod parameters;
pub mod personal_tokens;
pub mod questions;
pub mod runs;
pub mod sessions;
pub mod steps;
pub mod tags;
pub mod teams;
pub mod turns;
pub mod users;

use std::time::Duration;

use sea_orm::{ConnectOptions, Database};
pub use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, DbErr, Statement, TransactionTrait,
};

pub use error::{StoreError, database_error_kind};

/// The tables and indexes of a new database.
const SCHEMA: &str = include_str!("schema.sql");

/// Opens a new, empty database, which is in memory and gone with the process. It's a named database in shared-cache
/// mode, which lives while any connection to it is open. The pool may close its connection (sqlx does when a request
/// is cancelled mid-query) and open another, so a second connection that's never used holds the database open for
/// the rest of the process. The pool keeps to one connection, as shared-cache connections lock each other's tables.
pub async fn open() -> Result<DatabaseConnection, StoreError> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut options = ConnectOptions::new(format!(
        "sqlite:file:upheap-memory-{}-{n}?mode=memory&cache=shared",
        std::process::id()
    ));
    options
        .sqlx_logging(false)
        .connect_timeout(Duration::from_secs(10))
        .acquire_timeout(Duration::from_secs(10))
        .min_connections(1)
        .max_connections(1);

    let mut anchor = options.clone();
    anchor.idle_timeout(None).max_lifetime(None);
    Box::leak(Box::new(Database::connect(anchor).await?));

    let db = Database::connect(options).await?;
    db.execute_unprepared(SCHEMA).await?;
    Ok(db)
}

/// Checks that the database answers.
pub async fn ping(db: &DatabaseConnection) -> Result<(), StoreError> {
    db.ping().await.map_err(StoreError::from)
}
