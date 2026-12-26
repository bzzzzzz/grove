//! When a reminder joins the list (`items.arrives_at`): the round trip, and the open counts leaving out reminders to
//! come.

mod common;

use anyhow::{Context, Result};
use common::{World, at, note, world};
use domain::item::{Due, Item, ItemPatch, Kind, NewItem, StateKind};
use googletest::prelude::*;

/// Adds an item of `kind`; a reminder arrives at `arrives_at` and is due a day later.
async fn add(w: &World, key: &str, kind: Kind, arrives_at: Option<i64>) -> Result<Item> {
    let due = match arrives_at {
        Some(millis) => Some(Due {
            at: at(millis + 86_400_000 - 1)?,
            firm: true,
        }),
        None => None,
    };
    let fields = NewItem {
        kind,
        due,
        arrives_at: arrives_at.map(at).transpose()?,
        ..note("An item")?
    };
    w.add(key, fields).await
}

async fn count(w: &World, now: i64) -> Result<u32> {
    let counts = store::items::count_items_by_heap(&w.db, &[w.heap.id], &StateKind::OPEN, at(now)?).await?;
    Ok(counts.get(&w.heap.id).copied().unwrap_or(0))
}

#[gtest]
#[tokio::test]
async fn a_reminders_arrival_reads_back() -> Result<()> {
    // Arrange
    let w = world().await?;
    let added = add(&w, "k3x9a", Kind::Reminder, Some(5_000)).await?;

    // Act
    let read = store::items::find_item(&w.db, added.id).await?.context("item")?;

    // Assert
    expect_that!(read.kind, eq(Kind::Reminder));
    expect_that!(read.arrives_at, some(eq(at(5_000)?)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_task_that_was_a_reminder_keeps_the_arrival_it_was_given() -> Result<()> {
    // Arrange
    let w = world().await?;
    let reminder = add(&w, "k3x9a", Kind::Reminder, Some(5_000)).await?;
    let task = reminder
        .apply_patch(
            &ItemPatch {
                kind: Some(Kind::Task),
                ..ItemPatch::default()
            },
            w.user,
            at(1)?,
        )?
        .context("changed")?;

    // Act
    store::items::update_item(&w.db, &task, reminder.version, at(1)?)
        .await?
        .context("saved")?;
    let read = store::items::find_item(&w.db, reminder.id).await?.context("item")?;

    // Assert
    expect_that!(read.kind, eq(Kind::Task));
    expect_that!(read.arrives_at, some(eq(at(1)?)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_reminder_to_come_is_not_counted_and_one_that_arrived_is() -> Result<()> {
    // Arrange: a note, a reminder for later, and a task that was a reminder for later (a task counts at once).
    let w = world().await?;
    add(&w, "k3x9b", Kind::Note, None).await?;
    add(&w, "k3x9c", Kind::Reminder, Some(5_000)).await?;
    let converted = add(&w, "k3x9d", Kind::Reminder, Some(9_000)).await?;
    let task = converted
        .apply_patch(
            &ItemPatch {
                kind: Some(Kind::Task),
                ..ItemPatch::default()
            },
            w.user,
            at(1)?,
        )?
        .context("changed")?;
    store::items::update_item(&w.db, &task, converted.version, at(1)?)
        .await?
        .context("saved")?;

    // Act
    let before = count(&w, 4_999).await?;
    let on_the_day = count(&w, 5_000).await?;
    let after_both = count(&w, 9_000).await?;

    // Assert
    expect_that!(before, eq(2));
    expect_that!(on_the_day, eq(3));
    expect_that!(after_both, eq(3));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn non_closed_items_are_counted_with_reminders_to_come_and_without_closed_ones() -> Result<()> {
    // Arrange
    let w = world().await?;
    add(&w, "k3x9b", Kind::Note, None).await?;
    add(&w, "k3x9c", Kind::Reminder, Some(5_000)).await?;
    let started = add(&w, "k3x9d", Kind::Note, None).await?;
    let blocked = add(&w, "k3x9e", Kind::Note, None).await?;
    let done = add(&w, "k3x9f", Kind::Note, None).await?;
    for (item, state) in [
        (&started, StateKind::InProgress),
        (&blocked, StateKind::Blocked),
        (&done, StateKind::Done),
    ] {
        let patch = ItemPatch {
            state: Some(state),
            ..ItemPatch::default()
        };
        let changed = item.apply_patch(&patch, w.user, at(1)?)?.context("changed")?;
        store::items::update_item(&w.db, &changed, item.version, at(1)?)
            .await?
            .context("saved")?;
    }

    // Act
    let counted = store::items::count_non_closed_items(&w.db, w.heap.id).await?;

    // Assert
    expect_that!(counted, eq(4));
    Ok(())
}
