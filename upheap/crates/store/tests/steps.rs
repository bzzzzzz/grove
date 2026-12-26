//! Step storage: the round trip, the version check and making room for a step inserted in the middle.

mod common;

use anyhow::{Context, Result};
use common::{at, item_in_new_database};
use domain::item::Title;
use domain::step::{NewStep, Step, StepNumber, StepPatch, StepPlacement, StepProgress, StepState};
use domain::text::Context as StepContext;
use domain::{ItemId, StepId, UserId, Version};
use googletest::prelude::*;
use store::DatabaseConnection;
use uuid::Uuid;

fn step(item_id: ItemId, author: UserId, number: u32, position: u32, title: &str) -> Result<Step> {
    let fields = NewStep {
        title: Title::parse(title)?,
        context: None,
        after: None,
    };
    let placement = StepPlacement {
        number: StepNumber::new(number).context("positive")?,
        position,
    };
    Ok(Step::new(
        StepId::from_uuid(Uuid::now_v7()),
        item_id,
        placement,
        fields,
        author,
        None,
        at(0)?,
    ))
}

#[gtest]
#[tokio::test]
async fn steps_read_back_in_position_order_as_written() -> Result<()> {
    // Arrange
    let (db, item_id, author) = item_in_new_database().await?;
    let mut second = step(item_id, author, 2, 1, "Run in staging")?;
    second.context = StepContext::parse("Use the blue stack")?;

    // Act
    store::steps::insert_step(&db, &second).await?;
    store::steps::insert_step(&db, &step(item_id, author, 1, 0, "Inventory the certs")?).await?;
    let listed = store::steps::list_steps(&db, item_id).await?;

    // Assert
    expect_that!(
        listed.iter().map(|s| s.number.get()).collect::<Vec<_>>(),
        elements_are![eq(&1), eq(&2)]
    );
    expect_that!(listed[1], eq(&second));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn progress_counts_ticked_of_open_and_ticked_steps_per_item() -> Result<()> {
    // Arrange
    let (db, item_id, author) = item_in_new_database().await?;
    for (number, state) in [
        (1, StepState::Ticked),
        (2, StepState::Open),
        (3, StepState::Ticked),
        (4, StepState::Dropped),
    ] {
        let mut row = step(item_id, author, number, number - 1, "A step")?;
        row.state = state;
        store::steps::insert_step(&db, &row).await?;
    }
    let other = ItemId::from_uuid(Uuid::now_v7());

    // Act
    let progress = store::steps::count_step_progress(&db, &[item_id, other]).await?;

    // Assert
    expect_that!(progress.get(&item_id), some(eq(&StepProgress { ticked: 2, total: 3 })));
    expect_that!(progress, len(eq(1)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn an_update_needs_the_stored_version() -> Result<()> {
    // Arrange
    let (db, item_id, author) = item_in_new_database().await?;
    let first = step(item_id, author, 1, 0, "Inventory the certs")?;
    store::steps::insert_step(&db, &first).await?;
    let ticked = first
        .apply_patch(&StepPatch {
            state: Some(StepState::Ticked),
            ..StepPatch::default()
        })
        .context("changed")?;

    // Act
    let stale = store::steps::update_step(&db, &ticked, Version::new(7)).await?;
    let saved = store::steps::update_step(&db, &ticked, first.version).await?;

    // Assert
    expect_that!(stale, none());
    expect_that!(
        saved.map(|s| (s.state, s.version)),
        some(eq((StepState::Ticked, Version::new(2))))
    );
    let stored = store::steps::list_steps(&db, item_id).await?;
    expect_that!(stored[0].state, eq(StepState::Ticked));
    expect_that!(stored[0].version, eq(Version::new(2)));
    Ok(())
}

/// A new database with an item that has the step "One".
async fn item_with_a_step() -> Result<(DatabaseConnection, ItemId, UserId)> {
    let (db, item_id, author) = item_in_new_database().await?;
    store::steps::insert_step(&db, &step(item_id, author, 1, 0, "One")?).await?;
    Ok((db, item_id, author))
}

#[gtest]
#[tokio::test]
async fn shifting_makes_room_after_a_position() -> Result<()> {
    // Arrange
    let (db, item_id, author) = item_with_a_step().await?;
    store::steps::insert_step(&db, &step(item_id, author, 2, 1, "Two")?).await?;

    // Act
    store::steps::shift_positions_after(&db, item_id, 0).await?;
    store::steps::insert_step(&db, &step(item_id, author, 3, 1, "Three")?).await?;
    let listed = store::steps::list_steps(&db, item_id).await?;

    // Assert
    expect_that!(
        listed.iter().map(|s| (s.number.get(), s.position)).collect::<Vec<_>>(),
        elements_are![eq(&(1, 0)), eq(&(3, 1)), eq(&(2, 2))]
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_number_is_unique_within_its_item() -> Result<()> {
    // Arrange
    let (db, item_id, author) = item_with_a_step().await?;

    // Act
    let again = store::steps::insert_step(&db, &step(item_id, author, 1, 1, "Again")?).await;

    // Assert
    expect_that!(again, err(anything()));
    Ok(())
}
