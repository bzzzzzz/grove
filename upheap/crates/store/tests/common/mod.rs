//! What the store's tests start from: a new database with a person, a team, a heap and items in it.

#![allow(dead_code)] // Each test file uses a part of it.

use std::collections::BTreeSet;

use anyhow::{Context, Result};
use domain::handle::{Handle, ItemKey};
use domain::heap::{Heap, HeapPolicy};
use domain::item::{Item, Kind, Need, NewItem, Title};
use domain::question::{NewQuestion, Question, QuestionKind, QuestionNumber, QuestionText, ReviewInput};
use domain::team::Team;
use domain::text::Name;
use domain::turn::{Reach, Turn, TurnLine, TurnSource, goal_for};
use domain::user::{DisplayName, Email, User};
use domain::validation::Field;
use domain::{HeapId, ItemId, QuestionId, TeamId, Timestamp, TurnId, UserId, Version};
use store::DatabaseConnection;
use uuid::Uuid;

pub fn at(millis: i64) -> Result<Timestamp> {
    Timestamp::from_millis(millis).context("in range")
}

pub struct World {
    pub db: DatabaseConnection,
    pub user: UserId,
    pub heap: Heap,
}

/// A new database with a person, a team and a heap, made at [`at`]`(0)`.
pub async fn world() -> Result<World> {
    let db = store::open().await?;
    let user = insert_user(&db).await?;
    let team = insert_team(&db, "team").await?;
    let heap = insert_heap(&db, new_heap(team, "heap")?).await?;
    Ok(World { db, user, heap })
}

/// A new database with a note. Returns the note and its author.
pub async fn item_in_new_database() -> Result<(DatabaseConnection, ItemId, UserId)> {
    let w = world().await?;
    let item = w.add("k3x9a", note("Rotate the certs")?).await?;
    Ok((w.db, item.id, w.user))
}

pub async fn insert_user(db: &DatabaseConnection) -> Result<UserId> {
    let user = User {
        id: UserId::from_uuid(Uuid::now_v7()),
        username: Handle::parse("sam", Field::Username)?,
        email: Email::parse("sam@example.com")?,
        display_name: DisplayName::parse("Sam")?,
        created_at: at(0)?,
        version: Version::INITIAL,
    };
    store::users::insert_user(db, &user).await?;
    Ok(user.id)
}

pub async fn insert_team(db: &DatabaseConnection, slug: &str) -> Result<TeamId> {
    let team = Team {
        id: TeamId::from_uuid(Uuid::now_v7()),
        slug: Handle::parse(slug, Field::Slug)?,
        name: Name::parse(slug)?,
        personal_user: None,
        created_at: at(0)?,
        version: Version::INITIAL,
    };
    store::teams::insert_team(db, &team).await?;
    Ok(team.id)
}

/// A heap that isn't in the database yet.
pub fn new_heap(team_id: TeamId, slug: &str) -> Result<Heap> {
    Ok(Heap {
        id: HeapId::from_uuid(Uuid::now_v7()),
        team_id,
        slug: Handle::parse(slug, Field::Slug)?,
        name: Name::parse(slug)?,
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
    })
}

pub async fn insert_heap(db: &DatabaseConnection, heap: Heap) -> Result<Heap> {
    store::heaps::insert_heap(db, &heap, at(0)?).await?;
    Ok(heap)
}

/// The fields of a note with a title alone.
pub fn note(title: &str) -> Result<NewItem> {
    Ok(NewItem {
        kind: Kind::Note,
        title: Title::parse(title)?,
        description: None,
        need: Need::Expected,
        effort: None,
        impact: None,
        due: None,
        arrives_at: None,
        tags: BTreeSet::new(),
        origin: None,
        blocked_by: None,
    })
}

impl World {
    /// An item of `fields` in the heap, which isn't in the database yet.
    pub fn new_item(&self, key: &str, fields: NewItem) -> Result<Item> {
        Ok(Item::new(
            ItemId::from_uuid(Uuid::now_v7()),
            self.heap.id,
            ItemKey::parse(key)?,
            fields,
            self.user,
            at(0)?,
        ))
    }

    /// Adds an item of `fields` to the heap.
    pub async fn add(&self, key: &str, fields: NewItem) -> Result<Item> {
        let item = self.new_item(key, fields)?;
        store::items::insert_item(&self.db, &item).await?;
        Ok(item)
    }
}

/// A turn on `item` that isn't in the database yet.
pub fn open_turn(item: &Item, user: UserId, reach: Reach, line: Option<&str>) -> Result<Turn> {
    Ok(Turn::open(
        TurnId::from_uuid(Uuid::now_v7()),
        item,
        reach,
        goal_for(item),
        line.map(TurnLine::parse).transpose()?.flatten(),
        TurnSource::GoAhead,
        user,
        at(1_000)?,
    ))
}

/// The fields of a question with a text alone, and `review` when it asks for one.
pub fn question_fields(kind: QuestionKind, text: &str, review: ReviewInput<'_>) -> Result<NewQuestion> {
    let text = QuestionText::parse(text)?;
    Ok(NewQuestion::new(kind, text, None, &[], false, None, review)?)
}

/// Question `number` on the item, which isn't in the database yet.
pub fn new_question(item_id: ItemId, asker: UserId, number: u32, fields: NewQuestion) -> Result<Question> {
    Ok(Question::new(
        QuestionId::from_uuid(Uuid::now_v7()),
        item_id,
        QuestionNumber::new(number).context("positive")?,
        fields,
        asker,
        at(0)?,
    ))
}
