//! Item origins: the link to the item an item was made from, and the lookup of what was made from an item.

mod common;

use anyhow::{Context as _, Result};
use common::{at, note, world};
use domain::handle::ItemKey;
use domain::item::{Age, Item, ItemState, Kind, NewItem, NewOrigin};
use domain::{ItemId, UserId};
use googletest::prelude::*;
use store::DatabaseConnection;
use uuid::Uuid;

async fn item_in_new_database() -> Result<(DatabaseConnection, Item, UserId)> {
    let w = world().await?;
    let item = w.add("k3x9a", note("Rotate the certs")?).await?;
    Ok((w.db, item, w.user))
}

fn made_from(note: &Item, key: &str, by: UserId, ms: i64, blocked_by: Option<ItemId>) -> Result<Item> {
    let fields = NewItem {
        kind: Kind::Task,
        arrives_at: Some(at(0)?),
        origin: Some(NewOrigin {
            item_id: note.id,
            age: Age::Keep,
        }),
        blocked_by,
        ..common::note("Rotate staging")?
    };
    Ok(Item::new(
        ItemId::from_uuid(Uuid::now_v7()),
        note.heap_id,
        ItemKey::parse(key)?,
        fields,
        by,
        at(ms)?,
    ))
}

#[gtest]
#[tokio::test]
async fn items_made_from_a_note_read_back_oldest_first_with_their_origin() -> Result<()> {
    // Arrange
    let (db, note, user) = item_in_new_database().await?;
    let first = made_from(&note, "a1a1a", user, 10, None)?;
    let second = made_from(&note, "b2b2b", user, 20, Some(first.id))?;
    store::items::insert_item(&db, &first).await?;
    store::items::insert_item(&db, &second).await?;

    // Act
    let made = store::items::list_items_made_from(&db, &[note.id]).await?;
    let none_made = store::items::list_items_made_from(&db, &[first.id]).await?;

    // Assert
    expect_that!(
        made.iter().map(|item| item.id).collect::<Vec<_>>(),
        eq(&vec![first.id, second.id])
    );
    expect_that!(made[0].origin_id, some(eq(note.id)));
    expect_that!(
        made[1].state,
        eq(&ItemState::Blocked {
            by: Some(first.id),
            reason: None
        })
    );
    expect_that!(none_made, is_empty());
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_note_that_became_reads_back_as_became() -> Result<()> {
    // Arrange
    let (db, note, user) = item_in_new_database().await?;
    let closed_at = at(5)?;
    let became = note.became(user, closed_at)?.context("changed")?;

    // Act
    let saved = store::items::update_item(&db, &became, note.version, closed_at).await?;
    let read = store::items::find_item(&db, note.id).await?.context("stored")?;

    // Assert
    expect_that!(saved.is_some(), eq(true));
    expect_that!(
        read.state,
        eq(&ItemState::Became {
            closed_at,
            closed_by: Some(user)
        })
    );
    Ok(())
}
