//! Lists read no descriptions: an open item with a description comes back from the heap's list without it, and a
//! single read still has it.

mod common;

use anyhow::Result;
use common::{note, world};
use domain::item::{Description, Item, NewItem, StateKind};
use googletest::prelude::*;
use store::DatabaseConnection;

async fn item_in_new_database() -> Result<(DatabaseConnection, Item)> {
    let w = world().await?;
    let fields = NewItem {
        description: Description::parse("A long explanation")?,
        ..note("Rotate the certs")?
    };
    let item = w.add("k3x9a", fields).await?;
    Ok((w.db, item))
}

#[gtest]
#[tokio::test]
async fn a_list_carries_no_description_and_a_single_read_does() -> Result<()> {
    // Arrange
    let (db, item) = item_in_new_database().await?;

    // Act
    let listed = store::items::list_items_in_states(&db, item.heap_id, &[StateKind::Open]).await?;
    let found = store::items::find_item(&db, item.id).await?;

    // Assert
    expect_that!(listed.len(), eq(1));
    expect_that!(listed[0].id, eq(item.id));
    expect_that!(listed[0].description, none());
    expect_that!(found.and_then(|found| found.description), some(anything()));
    Ok(())
}
