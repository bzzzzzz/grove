//! Comment storage: the round trip, the order and the long text.

mod common;

use anyhow::{Context as _, Result};
use common::{at, item_in_new_database};
use domain::comment::{Comment, CommentBody, CommentNumber};
use domain::{CommentId, ItemId, UserId};
use googletest::prelude::*;
use uuid::Uuid;

fn comment(item_id: ItemId, author: UserId, number: u32, body: &str) -> Result<Comment> {
    Ok(Comment::new(
        CommentId::from_uuid(Uuid::now_v7()),
        item_id,
        CommentNumber::new(number).context("positive")?,
        CommentBody::parse(body)?,
        author,
        at(0)?,
    ))
}

#[gtest]
#[tokio::test]
async fn comments_read_back_in_number_order_as_written() -> Result<()> {
    // Arrange
    let (db, item_id, author) = item_in_new_database().await?;
    let first = comment(item_id, author, 1, "Use the internal CA\nfor staging.")?;
    let second = comment(item_id, author, 2, "Done.")?;
    let third = comment(item_id, author, 3, "Production too.")?;

    // Act
    store::comments::insert_comment(&db, &third).await?;
    store::comments::insert_comment(&db, &first).await?;
    store::comments::insert_comment(&db, &second).await?;
    let listed = store::comments::list_comments(&db, item_id).await?;
    let locked = store::comments::list_comments(&db, item_id).await?;

    // Assert
    expect_that!(listed, elements_are![eq(&first), eq(&second), eq(&third)]);
    expect_that!(locked, eq(&listed));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_number_is_used_once_per_item() -> Result<()> {
    // Arrange
    let (db, item_id, author) = item_in_new_database().await?;
    store::comments::insert_comment(&db, &comment(item_id, author, 1, "One")?).await?;

    // Act
    let again = store::comments::insert_comment(&db, &comment(item_id, author, 1, "Other")?).await;

    // Assert
    expect_that!(again, err(anything()));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn twenty_thousand_four_byte_characters_fit_in_a_comment() -> Result<()> {
    // Arrange: 80,000 bytes.
    let long = "\u{1F600}".repeat(20_000);
    let (db, item_id, author) = item_in_new_database().await?;

    // Act
    store::comments::insert_comment(&db, &comment(item_id, author, 1, &long)?).await?;
    let listed = store::comments::list_comments(&db, item_id).await?;

    // Assert
    expect_that!(
        listed
            .iter()
            .map(|c| c.body.as_str().chars().count())
            .collect::<Vec<_>>(),
        elements_are![eq(&20_000)]
    );
    Ok(())
}
