//! After each test that used the server, its database is written to a graph and rebuilt from it, and the two are
//! compared: a column the mirror misses would read back empty, and fails the test that wrote it.

use std::path::PathBuf;

use anyhow::{Context, Result, ensure};
use graph::{Grove, import, read, rows, write};
use sea_orm::sqlx::sqlite::SqlitePoolOptions;
use sea_orm::{DatabaseConnection, SqlxSqliteConnector};

/// `grove`, at `$GROVE_BIN` or where `cargo build -p grove` at the repository root puts it.
fn grove_binary() -> Result<PathBuf> {
    let binary = std::env::var_os("GROVE_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/debug/grove"));
    ensure!(
        binary.exists(),
        "build grove first: cargo build -p grove at the repository root ({} isn't there)",
        binary.display()
    );
    Ok(binary)
}

/// A connection to the same in-memory database as `db`, through a pool of its own. `db`'s pool belongs to the test's
/// runtime, which is waiting for this check, and a connection it gave back last is only returned to it by a task that
/// runtime hasn't run yet, so asking `db` for one can time out.
async fn reconnect(db: &DatabaseConnection) -> Result<DatabaseConnection> {
    let options = db.get_sqlite_connection_pool().connect_options().as_ref().clone();
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;
    Ok(SqlxSqliteConnector::from_sqlx_sqlite_pool(pool))
}

/// Runs the check for `db`, which is SQLite: a server database (`TEST_DATABASE_URL`) isn't mirrored.
pub async fn check(db: &DatabaseConnection) -> Result<()> {
    let db = &reconnect(db).await?;
    let folder = tempfile::tempdir()?;
    let grove = Grove::init(grove_binary()?, folder.path())?;
    write(&grove, db, &read(&grove)?)
        .await
        .context("writing the database to a graph")?;

    let rebuilt = store::testing::fresh_database().await?;
    import(&grove, &rebuilt)
        .await
        .context("rebuilding the database from the graph")?;
    let (before, after) = (rows(db).await?, rows(&rebuilt).await?);
    for (table, rows) in &before {
        ensure!(
            after.get(table) == Some(rows),
            "the table {table} differs after the round trip through a graph:\n  before ({} rows): {}\n  after ({} rows): {}",
            rows.len(),
            serde_json::to_string(&first_difference(rows, after.get(table)))?,
            after.get(table).map_or(0, Vec::len),
            serde_json::to_string(&first_difference(after.get(table).unwrap_or(&Vec::new()), Some(rows)))?,
        );
    }

    let problems = grove.check()?["problems"].clone();
    ensure!(
        problems.as_array().is_some_and(Vec::is_empty),
        "grove check finds problems in the graph: {problems}"
    );
    let again = write(&grove, db, &read(&grove)?).await?;
    ensure!(again == 0, "writing the same database again made {again} edits");
    Ok(())
}

/// The first of `rows` that `other` doesn't hold.
fn first_difference<'a>(rows: &'a [graph::Row], other: Option<&Vec<graph::Row>>) -> Option<&'a graph::Row> {
    rows.iter().find(|row| other.is_none_or(|other| !other.contains(row)))
}
