//! When a reminder joins the list (`items.arrives_at`): the round trip, and the open counts leaving out reminders to
//! come.

use std::collections::BTreeSet;

use anyhow::{Context, Result};
use domain::handle::{Handle, ItemKey};
use domain::heap::{Heap, HeapPolicy};
use domain::item::{Due, Item, ItemPatch, Kind, Need, NewItem, StateKind, Title};
use domain::team::Team;
use domain::text::Name;
use domain::user::{DisplayName, Email, User};
use domain::validation::Field;
use domain::{HeapId, ItemId, TeamId, Timestamp, UserId, Version};
use googletest::prelude::*;
use store::DatabaseConnection;
use uuid::Uuid;

fn at(millis: i64) -> Result<Timestamp> {
    Timestamp::from_millis(millis).context("in range")
}

struct World {
    db: DatabaseConnection,
    user: UserId,
    heap: HeapId,
}

async fn world() -> Result<World> {
    let db = store::open().await?;
    let user = User {
        id: UserId::from_uuid(Uuid::now_v7()),
        username: Handle::parse("sam", Field::Username)?,
        email: Email::parse("sam@example.com")?,
        display_name: DisplayName::parse("Sam")?,
        created_at: at(0)?,
        version: Version::INITIAL,
    };
    store::users::insert_user(&db, &user).await?;
    let team = Team {
        id: TeamId::from_uuid(Uuid::now_v7()),
        slug: Handle::parse("team", Field::Slug)?,
        name: Name::parse("Team")?,
        personal_user: None,
        created_at: at(0)?,
        version: Version::INITIAL,
    };
    store::teams::insert_team(&db, &team).await?;
    let heap = Heap {
        id: HeapId::from_uuid(Uuid::now_v7()),
        team_id: team.id,
        slug: Handle::parse("heap", Field::Slug)?,
        name: Name::parse("Heap")?,
        policy: HeapPolicy::default(),
        context: None,
        links: Vec::new(),
        tag_order: Vec::new(),
        agents_prepare: false,
        origin_id: None,
        archived_at: None,
        parent_id: None,
        archived_with_id: None,
        version: Version::INITIAL,
    };
    store::heaps::insert_heap(&db, &heap, at(0)?).await?;
    Ok(World {
        db,
        user: user.id,
        heap: heap.id,
    })
}

impl World {
    /// Adds an item of `kind`; a reminder arrives at `arrives_at` and is due a day later.
    async fn add(&self, key: &str, kind: Kind, arrives_at: Option<i64>) -> Result<Item> {
        let fields = NewItem {
            kind,
            title: Title::parse("An item")?,
            description: None,
            need: Need::Expected,
            effort: None,
            impact: None,
            due: arrives_at
                .map(|millis| {
                    Ok::<_, anyhow::Error>(Due {
                        at: at(millis + 86_400_000 - 1)?,
                        firm: true,
                    })
                })
                .transpose()?,
            arrives_at: arrives_at.map(at).transpose()?,
            tags: BTreeSet::new(),
            origin: None,
            blocked_by: None,
        };
        let item = Item::new(
            ItemId::from_uuid(Uuid::now_v7()),
            self.heap,
            ItemKey::parse(key)?,
            fields,
            self.user,
            at(0)?,
        );
        store::items::insert_item(&self.db, &item).await?;
        Ok(item)
    }

    async fn count(&self, now: i64) -> Result<u32> {
        let counts = store::items::count_items_by_heap(&self.db, &[self.heap], &StateKind::OPEN, at(now)?).await?;
        Ok(counts.get(&self.heap).copied().unwrap_or(0))
    }
}

#[gtest]
#[tokio::test]
async fn a_reminders_arrival_reads_back() -> Result<()> {
    // Arrange
    let w = world().await?;
    let added = w.add("k3x9a", Kind::Reminder, Some(5_000)).await?;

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
    let reminder = w.add("k3x9a", Kind::Reminder, Some(5_000)).await?;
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
    w.add("k3x9b", Kind::Note, None).await?;
    w.add("k3x9c", Kind::Reminder, Some(5_000)).await?;
    let converted = w.add("k3x9d", Kind::Reminder, Some(9_000)).await?;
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
    let before = w.count(4_999).await?;
    let on_the_day = w.count(5_000).await?;
    let after_both = w.count(9_000).await?;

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
    w.add("k3x9b", Kind::Note, None).await?;
    w.add("k3x9c", Kind::Reminder, Some(5_000)).await?;
    let started = w.add("k3x9d", Kind::Note, None).await?;
    let blocked = w.add("k3x9e", Kind::Note, None).await?;
    let done = w.add("k3x9f", Kind::Note, None).await?;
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
    let counted = store::items::count_non_closed_items_locking(&w.db, w.heap).await?;

    // Assert
    expect_that!(counted, eq(4));
    Ok(())
}
