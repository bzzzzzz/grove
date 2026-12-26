//! Tag storage rules that the service's own checks would otherwise hide.

mod common;

use anyhow::Result;
use common::{World, at, world};
use domain::tag::{NewTag, Tag, TagColor, TagName, TagOwner};
use domain::{HeapId, TagId};
use googletest::prelude::*;
use store::StoreError;
use uuid::Uuid;

fn tag(heap_id: HeapId, name: &str) -> Result<Tag> {
    let fields = NewTag {
        name: TagName::parse(name)?,
        description: None,
        color: None,
    };
    Ok(Tag::new(
        TagId::from_uuid(Uuid::now_v7()),
        TagOwner::Heap(heap_id),
        fields,
        TagColor::Blue,
        at(0)?,
    ))
}

/// Two requests can both pass the service's name check; the unique index must stop the second one in a way the
/// service recognises, so the caller gets `tag_name_taken` rather than a 500.
#[gtest]
#[tokio::test]
async fn a_second_tag_with_the_same_key_is_a_duplicate() -> Result<()> {
    // Arrange
    let World { db, heap, .. } = world().await?;
    store::tags::insert_tag(&db, &tag(heap.id, "Infra")?).await?;

    // Act
    let second = store::tags::insert_tag(&db, &tag(heap.id, "infra")?).await;

    // Assert
    expect_that!(second, err(matches_pattern!(StoreError::Duplicate(_))));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn names_differing_only_in_accents_are_different_tags() -> Result<()> {
    // Arrange
    let World { db, heap, .. } = world().await?;
    store::tags::insert_tag(&db, &tag(heap.id, "resume")?).await?;

    // Act
    let accented = store::tags::insert_tag(&db, &tag(heap.id, "Résumé")?).await;
    let found = store::tags::find_tag_by_name(&db, heap.id, &TagName::parse("RÉSUMÉ")?).await?;

    // Assert
    expect_that!(accented, ok(anything()));
    expect_that!(found.map(|t| t.name), some(eq(&TagName::parse("Résumé")?)));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_tags_colour_is_stored_and_changed() -> Result<()> {
    // Arrange
    let World { db, heap, .. } = world().await?;
    let tag = tag(heap.id, "Infra")?;
    store::tags::insert_tag(&db, &tag).await?;

    // Act
    let recoloured = Tag {
        color: TagColor::Rose,
        ..tag.clone()
    };
    store::tags::update_tag(&db, &recoloured, tag.version).await?;
    let found = store::tags::find_tag(&db, tag.id).await?;

    // Assert
    expect_that!(found.map(|t| t.color), some(eq(TagColor::Rose)));
    Ok(())
}
