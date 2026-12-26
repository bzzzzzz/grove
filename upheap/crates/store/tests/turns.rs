//! Turn storage: the round trip, ending a turn once, the open turns of a heap, and the heap's prepare setting.

mod common;

use anyhow::Result;
use common::{World, at, note, open_turn, world};
use domain::HeapId;
use domain::heap::Heap;
use domain::item::Item;
use domain::run::PullRequestLink;
use domain::turn::{Reach, Turn, Watch};
use googletest::prelude::*;
use uuid::Uuid;

/// A new database with an item that has an open turn.
async fn world_with_a_turn() -> Result<(World, Item, Turn)> {
    let world = world().await?;
    let item = world.add("k3x9a", note("Rotate the certs")?).await?;
    let opened = open_turn(&item, world.user, Reach::AllTheWay, None)?;
    store::turns::insert_turn(&world.db, &opened).await?;
    Ok((world, item, opened))
}

fn watch(url: PullRequestLink) -> Result<Watch> {
    Ok(Watch { url, since: at(1_000)? })
}

/// [`world_with_a_turn`], and a pull request for the turn to watch, which isn't stored yet.
async fn world_with_a_turn_to_watch() -> Result<(World, Item, Turn, Watch)> {
    let (world, item, opened) = world_with_a_turn().await?;
    let watch = watch(PullRequestLink::parse("https://github.com/acme/app/pull/12")?)?;
    Ok((world, item, opened, watch))
}

#[gtest]
#[tokio::test]
async fn an_open_turn_reads_back_as_written() -> Result<()> {
    // Arrange
    let world = world().await?;
    let item = world.add("k3x9a", note("Rotate the certs")?).await?;
    let opened = open_turn(&item, world.user, Reach::AllTheWay, Some("Use the new CA.\nPlease."))?;

    // Act
    store::turns::insert_turn(&world.db, &opened).await?;
    let found = store::turns::find_open_turn(&world.db, item.id).await?;
    let locked = store::turns::find_open_turn(&world.db, item.id).await?;
    let listed = store::turns::list_open_turns(&world.db, &[item.id]).await?;

    // Assert
    expect_that!(found, some(eq(&opened)));
    expect_that!(locked, some(eq(&opened)));
    expect_that!(listed.get(&item.id), some(eq(&opened)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_watch_is_set_and_cleared_on_an_open_turn_only() -> Result<()> {
    // Arrange
    let (world, item, opened, watch) = world_with_a_turn_to_watch().await?;

    // Act
    let set = store::turns::set_turn_watch(&world.db, opened.id, Some(&watch)).await?;
    let watched = store::turns::find_open_turn(&world.db, item.id).await?;
    let cleared = store::turns::set_turn_watch(&world.db, opened.id, None).await?;
    let unwatched = store::turns::find_open_turn(&world.db, item.id).await?;
    store::turns::end_turn(&world.db, &opened.take_back(world.user, at(1_000)?)).await?;
    let after_end = store::turns::set_turn_watch(&world.db, opened.id, Some(&watch)).await?;

    // Assert
    expect_that!(set, eq(true));
    expect_that!(watched.map(|turn| turn.watch), some(some(eq(&watch))));
    expect_that!(cleared, eq(true));
    expect_that!(unwatched, some(eq(&opened)));
    expect_that!(after_end, eq(false));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_watch_stored_with_an_at_sign_in_its_authority_still_reads() -> Result<()> {
    // Arrange: an address the parse now refuses, as rows written before the rule may hold.
    let (world, item, opened) = world_with_a_turn().await?;
    let watch = watch(PullRequestLink::from_stored(
        "https://github.com@evil.example/acme/app/pull/12",
    )?)?;
    store::turns::set_turn_watch(&world.db, opened.id, Some(&watch)).await?;

    // Act
    let watched = store::turns::find_open_turn(&world.db, item.id).await?;

    // Assert
    expect_that!(watched.map(|turn| turn.watch), some(some(eq(&watch))));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_turn_that_ends_while_watching_keeps_no_watch() -> Result<()> {
    // Arrange
    let (world, _, opened, watch) = world_with_a_turn_to_watch().await?;
    store::turns::set_turn_watch(&world.db, opened.id, Some(&watch)).await?;

    // Act
    store::turns::end_turn(&world.db, &opened.take_back(world.user, at(1_000)?)).await?;
    let ended = store::turns::find_turn(&world.db, opened.id).await?;

    // Assert
    expect_that!(ended.map(|turn| turn.watch), some(none()));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_turn_ends_once_and_is_then_not_open_but_stays() -> Result<()> {
    // Arrange
    let (world, item, opened) = world_with_a_turn().await?;
    let ended = opened.take_back(world.user, at(1_000)?);

    // Act
    let first = store::turns::end_turn(&world.db, &ended).await?;
    let second = store::turns::end_turn(&world.db, &ended).await?;
    let found = store::turns::find_open_turn(&world.db, item.id).await?;
    let listed = store::turns::list_open_turns(&world.db, &[item.id]).await?;

    // Assert
    expect_that!(first, eq(true));
    expect_that!(second, eq(false));
    expect_that!(found, none());
    expect_that!(listed, is_empty());
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_open_turns_of_a_heap_are_listed_and_ended_ones_are_not() -> Result<()> {
    // Arrange
    let world = world().await?;
    let first = world.add("k3x9a", note("Rotate the certs")?).await?;
    let second = world.add("m4y8b", note("Rotate the certs")?).await?;
    let third = world.add("p5z7c", note("Rotate the certs")?).await?;
    let open = open_turn(&first, world.user, Reach::AllTheWay, None)?;
    let other = open_turn(&second, world.user, Reach::AllTheWay, Some("A line"))?;
    let past = open_turn(&third, world.user, Reach::AllTheWay, None)?;
    for turn in [&open, &other, &past] {
        store::turns::insert_turn(&world.db, turn).await?;
    }
    store::turns::end_turn(&world.db, &past.take_back(world.user, at(1_000)?)).await?;

    // Act
    let in_heap = store::turns::list_open_turns_in_heap(&world.db, world.heap.id).await?;
    let elsewhere = store::turns::list_open_turns_in_heap(&world.db, HeapId::from_uuid(Uuid::now_v7())).await?;

    // Assert
    expect_that!(in_heap.len(), eq(2));
    expect_that!(in_heap, contains(eq(&open)));
    expect_that!(in_heap, contains(eq(&other)));
    expect_that!(elsewhere, is_empty());
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_prepare_setting_round_trips_through_insert_and_update() -> Result<()> {
    // Arrange
    let world = world().await?;
    let on = Heap {
        agents_prepare: true,
        origin_id: None,
        ..world.heap.clone()
    };

    // Act
    let before = store::heaps::find_heap(&world.db, world.heap.id).await?;
    let saved = store::heaps::update_heap(&world.db, &on, world.heap.version).await?;
    let after = store::heaps::find_heap(&world.db, world.heap.id).await?;

    // Assert
    expect_that!(before.map(|heap| heap.agents_prepare), some(eq(false)));
    expect_that!(saved.map(|heap| heap.agents_prepare), some(eq(true)));
    expect_that!(after.map(|heap| heap.agents_prepare), some(eq(true)));
    Ok(())
}
