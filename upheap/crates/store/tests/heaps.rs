//! Heap storage rules the service's own checks would otherwise hide.

mod common;

use anyhow::{Context, Result};
use common::{insert_heap, insert_team, new_heap};
use domain::heap::{Heap, HeapPolicy};
use domain::text::Context as HeapContext;
use domain::weight::Weight;
use domain::{TagId, Version};
use googletest::prelude::*;
use store::{ConnectionTrait, DatabaseConnection, StoreError};
use uuid::Uuid;

/// A new database with one heap in it, which `change` made from a plain one.
async fn stored(change: impl FnOnce(&mut Heap) -> Result<()>) -> Result<(DatabaseConnection, Heap)> {
    let db = store::open().await?;
    let team = insert_team(&db, "team").await?;
    let mut heap = new_heap(team, "heap")?;
    change(&mut heap)?;
    let heap = insert_heap(&db, heap).await?;
    Ok((db, heap))
}

/// Sets a column of the heap's row as `set` says in SQL, past the checks of the store, and checks that the heap then
/// reads as a corrupt row.
async fn expect_corrupt_after(db: &DatabaseConnection, heap: &Heap, set: &str) -> Result<()> {
    let id = heap.id.as_uuid().hyphenated();
    db.execute_unprepared(&format!("UPDATE heaps SET {set} WHERE id = '{id}'"))
        .await?;
    let corrupt = store::heaps::find_heap(db, heap.id).await;
    expect_that!(corrupt, err(matches_pattern!(StoreError::CorruptRow { .. })), "{set}");
    Ok(())
}

#[gtest]
#[tokio::test]
async fn weights_round_trip_and_a_stored_weight_over_100_is_a_corrupt_row() -> Result<()> {
    // Arrange
    let (db, heap) = stored(|heap| {
        heap.policy = HeapPolicy {
            need_weight: Weight::parse(100)?,
            age_weight: Weight::parse(0)?,
            tags_weight: Weight::parse(40)?,
            ..HeapPolicy::default()
        };
        heap.tag_order = vec![TagId::from_uuid(Uuid::now_v7()), TagId::from_uuid(Uuid::now_v7())];
        Ok(())
    })
    .await?;

    // Act
    let read = store::heaps::find_heap(&db, heap.id).await?;
    expect_corrupt_after(&db, &heap, "need_weight = 101").await?;

    // Assert
    expect_that!(read, some(eq(&heap)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_empty_tag_order_is_stored_as_null_and_a_malformed_one_is_a_corrupt_row() -> Result<()> {
    // Arrange
    let (db, heap) = stored(|heap| {
        heap.tag_order = vec![TagId::from_uuid(Uuid::now_v7())];
        Ok(())
    })
    .await?;
    let cleared = Heap {
        tag_order: Vec::new(),
        ..heap.clone()
    };

    // Act
    let saved = store::heaps::update_heap(&db, &cleared, Version::INITIAL).await?;
    let read = store::heaps::find_heap(&db, heap.id).await?;
    let stored_null = db
        .query_one_raw(store::Statement::from_string(
            db.get_database_backend(),
            format!(
                "SELECT COUNT(*) AS n FROM heaps WHERE id = '{}' AND tag_order IS NULL",
                heap.id.as_uuid().hyphenated()
            ),
        ))
        .await?
        .context("a row")?
        .try_get::<i64>("", "n")?;
    expect_corrupt_after(&db, &heap, "tag_order = 'not json'").await?;

    // Assert
    expect_that!(saved.map(|h| h.tag_order), some(is_empty()));
    expect_that!(read.map(|h| h.tag_order), some(is_empty()));
    expect_that!(stored_null, eq(1));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_context_round_trips_through_insert_and_update() -> Result<()> {
    // Arrange
    let (db, heap) = stored(|heap| {
        heap.context = HeapContext::parse("Line one\n\tline two")?;
        Ok(())
    })
    .await?;

    // Act
    let inserted = store::heaps::find_heap(&db, heap.id).await?;
    let cleared = Heap {
        context: None,
        ..heap.clone()
    };
    let saved = store::heaps::update_heap(&db, &cleared, heap.version).await?;
    let after_clear = store::heaps::find_heap(&db, heap.id).await?;

    // Assert
    expect_that!(inserted, some(eq(&heap)));
    expect_that!(saved.map(|h| h.context), some(none()));
    expect_that!(after_clear.map(|h| h.context), some(none()));
    Ok(())
}
