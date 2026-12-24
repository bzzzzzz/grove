//! Reading the audit log: a heap's or a team's history, or one entity's, filtered by what the caller may see.
//!
//! Entries come back ready to show. Each change names the field in words and gives the values before and after as
//! text, with IDs replaced by the names those things have now (tags, options, items, users), since a diff only
//! records IDs (see `audit.rs`, which writes them). The raw diff stays on the entry for API clients that want it.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};

use domain::audit::{AuditAction, AuditField, EntityType};
use domain::due::{describe_due_date, describe_time};
use domain::heap::Heap;
use domain::item::{Due, Kind, Need, Size, Stage, StateKind};
use domain::question::QuestionKind;
use domain::step::StepState;
use domain::tag::TagColor;
use domain::team::Team;
use domain::text_diff::WordDiff;
use domain::turn::{Goal, Reach, TakeBackWhy, TurnSource};
use domain::user::ItemOpening;
use domain::{HeapId, ItemId, RunId, TeamId, Timestamp, UserId};
use jiff::tz::TimeZone;
use serde_json::Value;
use store::StoreError;
pub use store::audit::AuditCursor;
use store::audit::{AuditEntry, AuditQuery, AuditScope};
use uuid::Uuid;

use crate::access::{authorize_heap, authorize_team};
use crate::diff_budget::{DiffBudget, run_off_workers};
use crate::items::{ItemOrigin, find_viewable_item};
use crate::{Principal, ServiceError, Services};

/// The largest page of audit entries.
pub const MAX_AUDIT_PAGE: u64 = 200;

/// A page of audit entries, newest first.
#[derive(Debug)]
pub struct AuditPage {
    pub entries: Vec<AuditEntryView>,
    /// Where the next page starts; `None` on the last page.
    pub next: Option<AuditCursor>,
}

/// A page of what happened across heaps, newest first.
#[derive(Debug)]
pub struct AcrossHeapsAuditPage {
    pub rows: Vec<AcrossHeapsAuditRow>,
    /// Where the next page starts; `None` on the last page.
    pub next: Option<AuditCursor>,
}

/// An entry of the history across heaps, with the heap it was made in.
#[derive(Debug)]
pub struct AcrossHeapsAuditRow {
    pub heap: Heap,
    pub team: Team,
    pub entry: AuditEntryView,
}

/// An audit entry with what is needed to show it.
#[derive(Debug)]
pub struct AuditEntryView {
    pub id: Uuid,
    pub created_at: Timestamp,
    /// When it happened, in the caller's timezone.
    pub created_label: String,
    pub actor: UserId,
    /// The actor's display name now.
    pub actor_name: String,
    pub action: AuditAction,
    /// What was done, read after the actor's name: "edited item", "joined the team".
    pub phrase: Cow<'static, str>,
    /// Whether the entity's name goes after `phrase`. Not when the entry is about the actor themselves, as with
    /// "updated their profile".
    pub names_entity: bool,
    pub entity_type: EntityType,
    pub entity_id: Uuid,
    /// What the entity is called now: an item's title, a tag's name, a member's display name.
    pub entity_label: String,
    /// The changed fields, in the order the entity's form shows them.
    pub changes: Vec<AuditChange>,
    /// The change as recorded, with IDs rather than names (see `audit.rs`).
    pub diff: Value,
    /// The run an agent made the change in; `None` for a person's own change.
    pub run: Option<AuditRun>,
}

/// The run an audit entry was made in.
#[derive(Clone, Debug)]
pub struct AuditRun {
    pub id: RunId,
    /// The item the run worked on and where it is now; `None` when the caller can't view its heap.
    pub item: Option<ItemOrigin>,
}

/// One changed field of an audit entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditChange {
    /// The field as the diff names it: `title`, `tags`, or `parameters.<id>` for one parameter's value.
    pub field: String,
    /// The field in words: "Title", "Tags", or the parameter's name.
    pub label: String,
    /// `None` when it had no value, and for values with no short form.
    pub before: Option<String>,
    pub after: Option<String>,
    /// The edit as a word diff, for an edited text with a value before and after: an item's title and context, a
    /// step's title and context, a heap's context. `None` for any other change, and when too little stayed the same
    /// to read well as a diff.
    pub text_diff: Option<WordDiff>,
}

/// Which history to read and from where.
#[derive(Clone, Copy, Debug)]
pub struct AuditRequest {
    /// Only the history of this item, tag, heap or team, when given.
    pub entity_id: Option<Uuid>,
    pub after: Option<AuditCursor>,
    /// Clamped to 1..=[`MAX_AUDIT_PAGE`].
    pub limit: u64,
}

impl Services {
    /// What happened in `heap_id` that the caller may see: changes to items, tags and the heap.
    /// Archived heaps keep their history.
    pub async fn list_heap_audit(
        &self,
        principal: Principal,
        heap_id: HeapId,
        request: AuditRequest,
        tz: &TimeZone,
    ) -> Result<AuditPage, ServiceError> {
        let access = authorize_heap(&self.db, principal, heap_id).await?;
        let actions = AuditAction::ALL;
        // An entity's history follows it between heaps and teams (an item that moved), so it is read from every team the
        // caller belongs to; the heap's own history is the heap's.
        let teams: Vec<(TeamId, Vec<AuditAction>)>;
        let scope = match request.entity_id {
            Some(entity_id) => {
                teams = store::teams::list_teams_for_user(&self.db, principal.user_id)
                    .await?
                    .into_iter()
                    .map(|team| (team.id, actions.to_vec()))
                    .collect();
                AuditScope::Entity {
                    entity_id,
                    teams: &teams,
                }
            }
            None => AuditScope::Heap(heap_id),
        };
        let (entries, next) = self.read_page(scope, &actions, request).await?;

        let mut names = Names::default();
        self.insert_heap_entry_names(&mut names, &entries, Some((heap_id, access.heap.team_id)))
            .await?;
        self.insert_user_names(&mut names, &entries).await?;
        let runs = self.find_audit_runs(principal.user_id, &entries).await?;
        Ok(present_page_off_workers(entries, next, names, runs, tz).await)
    }

    /// Adds what entries made in heaps name: the heaps, their tags, parameters and options, and the items. `home` is
    /// the heap the history is read for, and its team, whose names are added whatever the entries are; its items are
    /// looked for first.
    async fn insert_heap_entry_names(
        &self,
        names: &mut Names,
        entries: &[AuditEntry],
        home: Option<(HeapId, TeamId)>,
    ) -> Result<(), ServiceError> {
        // An item's history follows it between heaps and teams, and so can a blocker, so what the entries name may be
        // in any heap of any team they come from: the heaps' names, their tags, parameters and options, and the items.
        // Size assumption: a team holds a handful of heaps, each with tens of tags and parameters, so all of them are
        // loaded on every read. If teams grow to many heaps, load only the heaps the page's entries name, including
        // those in `item_moved` diffs.
        let entry_teams: Vec<TeamId> = entries
            .iter()
            .map(|entry| entry.team_id)
            .chain(home.map(|(_, team)| team))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut team_heaps: Vec<HeapId> = home.iter().map(|(heap, _)| *heap).collect();
        for heap in store::heaps::list_heaps_for_teams(&self.db, &entry_teams).await? {
            names.insert(*heap.id.as_uuid(), heap.name.as_str());
            if home.is_none_or(|(home, _)| heap.id != home) {
                team_heaps.push(heap.id);
            }
        }
        for heap in &team_heaps {
            self.insert_heap_vocabulary(names, *heap).await?;
        }
        // The items the entries name, looked for in this heap and then in the others until all are found.
        let mut missing: Vec<ItemId> = collect_referenced_items(entries)
            .into_iter()
            .map(ItemId::from_uuid)
            .collect();
        for heap in team_heaps {
            if missing.is_empty() {
                break;
            }
            for item in store::items::list_item_summaries(&self.db, heap, missing.iter().copied()).await? {
                names.insert(*item.id.as_uuid(), item.title.as_str());
            }
            missing.retain(|item| names.get(*item.as_uuid()).is_none());
        }
        // An item that is in no heap of a team left it, and that team's log names it by the title it had then. A page
        // spanning teams may name an item that left any of them.
        for team in &entry_teams {
            if missing.is_empty() {
                break;
            }
            for (item, title) in store::audit::list_left_item_titles(&self.db, *team, &missing).await? {
                names.insert(*item.as_uuid(), &title);
            }
            missing.retain(|item| names.get(*item.as_uuid()).is_none());
        }
        Ok(())
    }

    /// What happened in the active heaps the caller may view, of all their teams or of `team` alone, newest first:
    /// in each heap what [`Self::list_heap_audit`] shows. Each entry comes
    /// with its heap and team. `request.entity_id` is not read: one entity's history is its heap's to give. The
    /// caller must be in `team`: resolve it with [`resolve_team`](Self::resolve_team) first.
    ///
    /// Size assumption: as for a heap's history, the names of every heap of the teams on the page are loaded on
    /// each read, here over all the caller's teams.
    pub async fn list_audit_across_heaps(
        &self,
        principal: Principal,
        team: Option<TeamId>,
        request: AuditRequest,
        tz: &TimeZone,
    ) -> Result<AcrossHeapsAuditPage, ServiceError> {
        let mut viewable = self.list_viewable_heaps(principal).await?;
        if let Some(team) = team {
            viewable.retain(|viewable| viewable.team.id == team);
        }
        let any = AuditAction::ALL;
        let groups: Vec<(Vec<HeapId>, Vec<AuditAction>)> =
            vec![(viewable.iter().map(|heap| heap.heap.id).collect(), any.to_vec())];
        let request = AuditRequest {
            entity_id: None,
            ..request
        };
        let (entries, next) = self.read_page(AuditScope::Heaps(&groups), &any, request).await?;

        let mut names = Names::default();
        self.insert_heap_entry_names(&mut names, &entries, None).await?;
        self.insert_user_names(&mut names, &entries).await?;
        let runs = self.find_audit_runs(principal.user_id, &entries).await?;
        // The scope reads entries of these heaps only, so each has its heap among them.
        let places: Vec<Option<(Heap, Team)>> = entries
            .iter()
            .map(|entry| {
                viewable
                    .iter()
                    .find(|viewable| Some(viewable.heap.id) == entry.heap_id)
                    .map(|viewable| (viewable.heap.clone(), viewable.team.clone()))
            })
            .collect();
        let page = present_page_off_workers(entries, next, names, runs, tz).await;
        Ok(AcrossHeapsAuditPage {
            rows: page
                .entries
                .into_iter()
                .zip(places)
                .filter_map(|(entry, place)| {
                    let (heap, team) = place?;
                    Some(AcrossHeapsAuditRow { heap, team, entry })
                })
                .collect(),
            next: page.next,
        })
    }

    /// The runs `entries` were made in, with the item each worked on where `viewer` may view its heap.
    /// Size assumption: a page of up to 200 entries names a handful of runs and items, so each is read on its own. If
    /// pages ever name many, batch the item and heap lookups.
    async fn find_audit_runs(
        &self,
        viewer: UserId,
        entries: &[AuditEntry],
    ) -> Result<HashMap<RunId, AuditRun>, ServiceError> {
        let mut runs = HashMap::new();
        let mut items: HashMap<ItemId, Option<ItemOrigin>> = HashMap::new();
        for run_id in entries.iter().filter_map(|entry| entry.run_id) {
            if runs.contains_key(&run_id) {
                continue;
            }
            // The foreign key from the entry to its run rules out a missing one.
            let Some(run) = store::runs::find_run(&self.db, run_id).await? else {
                return Err(StoreError::corrupt("runs", &run_id.to_string(), "an audit entry's run is missing").into());
            };
            let item = match items.get(&run.item_id) {
                Some(item) => item.clone(),
                None => {
                    let item = find_viewable_item(&self.db, viewer, run.item_id).await?;
                    items.insert(run.item_id, item.clone());
                    item
                }
            };
            runs.insert(run_id, AuditRun { id: run_id, item });
        }
        Ok(runs)
    }

    /// Adds the names of the tags of `heap_id`.
    async fn insert_heap_vocabulary(&self, names: &mut Names, heap_id: HeapId) -> Result<(), ServiceError> {
        for tag in store::tags::list_tags_for_history(&self.db, heap_id).await? {
            names.insert(*tag.id.as_uuid(), tag.name.as_str());
        }
        Ok(())
    }

    /// What happened to `team_id` itself that the caller may see: its name, display names, and its
    /// heaps being created, renamed, archived and given a new context. What happens inside a heap is in
    /// [`Self::list_heap_audit`].
    pub async fn list_team_audit(
        &self,
        principal: Principal,
        team_id: TeamId,
        request: AuditRequest,
        tz: &TimeZone,
    ) -> Result<AuditPage, ServiceError> {
        authorize_team(&self.db, principal, team_id).await?;
        let (entries, next) = self
            .read_page(AuditScope::Team(team_id), &AuditAction::ALL, request)
            .await?;

        let mut names = Names::default();
        if let Some(team) = store::teams::find_team(&self.db, team_id).await? {
            names.insert(*team.id.as_uuid(), team.name.as_str());
        }
        // A priority, default heap or agent heap change sits in the person's personal team but names a heap of any of
        // their teams. Only the heaps of teams they're in now are named; the rest read as unknown.
        let teams = if entries.iter().any(|entry| {
            matches!(
                entry.action,
                AuditAction::HeapPriorityChanged
                    | AuditAction::DefaultHeapChanged
                    | AuditAction::AgentHeapAdded
                    | AuditAction::AgentHeapRemoved
                    | AuditAction::AgentRemoved
            )
        }) {
            store::teams::list_teams_for_user(&self.db, principal.user_id)
                .await?
                .into_iter()
                .map(|team| team.id)
                .collect()
        } else {
            vec![team_id]
        };
        for heap in store::heaps::list_heaps_for_teams(&self.db, &teams).await? {
            names.insert(*heap.id.as_uuid(), heap.name.as_str());
        }
        for tag in store::tags::list_team_tags(&self.db, team_id).await? {
            names.insert(*tag.id.as_uuid(), tag.name.as_str());
        }
        self.insert_user_names(&mut names, &entries).await?;
        let runs = self.find_audit_runs(principal.user_id, &entries).await?;
        Ok(present_page_off_workers(entries, next, names, runs, tz).await)
    }

    pub(crate) async fn read_page(
        &self,
        scope: AuditScope<'_>,
        actions: &[AuditAction],
        request: AuditRequest,
    ) -> Result<(Vec<AuditEntry>, Option<AuditCursor>), ServiceError> {
        let limit = request.limit.clamp(1, MAX_AUDIT_PAGE);
        // One extra row tells whether another page follows.
        let query = AuditQuery {
            scope,
            entity_id: request.entity_id,
            actions,
            after: request.after,
            limit: limit + 1,
        };
        let mut entries = store::audit::list_audit_entries(&self.db, query).await?;
        let has_more = entries.len() as u64 > limit;
        entries.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
        let next = entries.last().filter(|_| has_more).map(|last| AuditCursor {
            created_at: last.created_at,
            id: last.id,
        });
        Ok((entries, next))
    }

    /// Adds the display names of the actors, and of the users entries are about.
    async fn insert_user_names(&self, names: &mut Names, entries: &[AuditEntry]) -> Result<(), ServiceError> {
        let ids: BTreeSet<UserId> = entries
            .iter()
            .map(|entry| entry.actor)
            .chain(collect_entity_ids(entries, EntityType::User).map(UserId::from_uuid))
            .collect();
        let ids: Vec<UserId> = ids.into_iter().collect();
        for user in store::users::list_users(&self.db, &ids).await? {
            names.insert(*user.id.as_uuid(), user.display_name.as_str());
        }
        Ok(())
    }
}

/// What things are called now, by ID. IDs are UUIDs, unique across every kind of entity, so one map holds them all.
#[derive(Default)]
struct Names(HashMap<Uuid, String>);

impl Names {
    fn insert(&mut self, id: Uuid, name: &str) {
        self.0.insert(id, name.to_owned());
    }

    fn get(&self, id: Uuid) -> Option<&str> {
        self.0.get(&id).map(String::as_str)
    }

    /// The name of the thing a diff value refers to, or `fallback` when the value isn't an ID of a known thing.
    fn of_value(&self, value: &Value, fallback: &str) -> String {
        value
            .as_str()
            .and_then(|raw| Uuid::parse_str(raw).ok())
            .and_then(|id| self.get(id))
            .unwrap_or(fallback)
            .to_owned()
    }
}

fn collect_entity_ids(entries: &[AuditEntry], entity_type: EntityType) -> impl Iterator<Item = Uuid> + '_ {
    entries
        .iter()
        .filter(move |entry| entry.entity_type == entity_type)
        .map(|entry| entry.entity_id)
}

/// The items entries are about, and the blockers their diffs name: the one picked, and the one whose closing as done
/// freed the item.
fn collect_referenced_items(entries: &[AuditEntry]) -> BTreeSet<Uuid> {
    let blockers = entries
        .iter()
        .filter(|entry| entry.entity_type == EntityType::Item)
        .flat_map(|entry| {
            [
                entry.diff.get(AuditField::BlockedBy.code()),
                entry.diff.get(AuditField::Origin.code()),
                entry.diff.get(AuditField::BlockerDone.code()),
            ]
        })
        .flatten()
        .flat_map(|value| [value.get("before"), value.get("after"), Some(value)])
        .flatten()
        .filter_map(|value| value.as_str().and_then(|raw| Uuid::parse_str(raw).ok()));
    collect_entity_ids(entries, EntityType::Item).chain(blockers).collect()
}

/// [`present_page`] off the async workers, since its word diffs may take up to a read's diff budget.
async fn present_page_off_workers(
    entries: Vec<AuditEntry>,
    next: Option<AuditCursor>,
    names: Names,
    runs: HashMap<RunId, AuditRun>,
    tz: &TimeZone,
) -> AuditPage {
    let tz = tz.clone();
    run_off_workers(move || present_page(entries, next, &names, &runs, &tz)).await
}

fn present_page(
    entries: Vec<AuditEntry>,
    next: Option<AuditCursor>,
    names: &Names,
    runs: &HashMap<RunId, AuditRun>,
    tz: &TimeZone,
) -> AuditPage {
    let budget = DiffBudget::start();
    let entries = entries
        .into_iter()
        .map(|entry| {
            let about_actor = entry.entity_id == *entry.actor.as_uuid();
            let (phrase, names_entity) = describe_phrase(entry.action, entry.entity_type, about_actor, &entry.diff);
            let actor = entry.actor;
            AuditEntryView {
                id: entry.id,
                created_at: entry.created_at,
                created_label: describe_time(entry.created_at, tz),
                actor,
                actor_name: names.get(*actor.as_uuid()).unwrap_or("Unknown user").to_owned(),
                action: entry.action,
                phrase,
                names_entity,
                entity_type: entry.entity_type,
                entity_id: entry.entity_id,
                entity_label: names.get(entry.entity_id).unwrap_or("Unknown").to_owned(),
                changes: describe_changes(&entry, names, tz, &budget),
                diff: entry.diff,
                run: entry.run_id.and_then(|id| runs.get(&id).cloned()),
            }
        })
        .collect();
    AuditPage { entries, next }
}

/// [`describe_action`], with what the entry's diff says worded in.
fn describe_phrase(
    action: AuditAction,
    entity_type: EntityType,
    about_actor: bool,
    diff: &Value,
) -> (Cow<'static, str>, bool) {
    let (phrase, names_entity) = describe_action(action, about_actor);
    // A merge writes one entry on the team tag and one on each item it changed.
    if action == AuditAction::TagMerged && entity_type == EntityType::Item {
        return (Cow::Borrowed("merged a tag on"), names_entity);
    }
    if action == AuditAction::ItemMoved {
        // A move across teams records one side of the heap change only (architecture.md, Audit log).
        let heap = diff.get(AuditField::Heap.code());
        let side = |name: &str| heap.and_then(|heap| heap.get(name)).is_some_and(Value::is_null);
        if side("after") {
            return (Cow::Borrowed("moved item to another team"), names_entity);
        }
        if side("before") {
            return (Cow::Borrowed("moved item here from another team"), names_entity);
        }
    }
    if action == AuditAction::ItemPlaced {
        let after = diff
            .get(AuditField::Placement.code())
            .and_then(|placement| placement.get("after"))
            .and_then(Value::as_str);
        return match after {
            Some("up") => (Cow::Borrowed("moved up item"), names_entity),
            Some("down") => (Cow::Borrowed("moved down item"), names_entity),
            _ => (Cow::Borrowed("reset the list place of item"), names_entity),
        };
    }
    if let Some(agent) = diff.get(AuditField::Agent.code()).and_then(Value::as_str) {
        let phrase = match action {
            AuditAction::AgentHeapAdded => Some(format!("added a heap to the heaps of their agent {agent}")),
            AuditAction::AgentHeapRemoved => Some(format!("took a heap out of the heaps of their agent {agent}")),
            AuditAction::AgentRemoved => Some(format!("removed their agent {agent}")),
            _ => None,
        };
        if let Some(phrase) = phrase {
            return (Cow::Owned(phrase), names_entity);
        }
    }
    (Cow::Borrowed(phrase), names_entity)
}

/// What `action` says, read after the actor's name, and whether the entity's name follows it. `about_actor` is
/// whether the entry is about the actor themselves, such as joining a team on creating it.
pub(crate) const fn describe_action(action: AuditAction, about_actor: bool) -> (&'static str, bool) {
    match (action, about_actor) {
        (AuditAction::UserRegistered, _) => ("signed up", false),
        (AuditAction::UserUpdated, true) => ("updated their profile", false),
        (AuditAction::UserUpdated, false) => ("updated the profile of", true),
        (AuditAction::TeamCreated, _) => ("created team", true),
        (AuditAction::TeamUpdated, _) => ("renamed team", true),
        (AuditAction::HeapCreated, _) => ("created heap", true),
        (AuditAction::HeapUpdated, _) => ("changed heap", true),
        (AuditAction::HeapContextUpdated, _) => ("changed the context of heap", true),
        (AuditAction::HeapArchived, _) => ("archived heap", true),
        (AuditAction::HeapUnarchived, _) => ("unarchived heap", true),
        (AuditAction::HeapParentChanged, _) => ("moved heap", true),
        (AuditAction::ItemCreated, _) => ("added item", true),
        (AuditAction::ItemUpdated, _) => ("edited item", true),
        (AuditAction::ItemMoved, _) => ("moved item", true),
        // `describe_phrase` says which way it was moved.
        (AuditAction::ItemPlaced, _) => ("reset the list place of item", true),
        (AuditAction::StepAdded, _) => ("added a step to", true),
        (AuditAction::StepUpdated, _) => ("changed a step of", true),
        (AuditAction::QuestionAsked, _) => ("asked a question on", true),
        (AuditAction::QuestionAnswered, _) => ("answered a question on", true),
        (AuditAction::ReplyChanged, _) => ("changed the reply to a question on", true),
        (AuditAction::QuestionWithdrawn, _) => ("withdrew a question on", true),
        (AuditAction::CommentAdded, _) => ("commented on", true),
        (AuditAction::DocumentPublished, _) => ("published a document on", true),
        (AuditAction::DocumentCommentAdded, _) => ("commented on a document on", true),
        (AuditAction::TurnOpened, _) => ("opened a turn on", true),
        (AuditAction::TurnTakenBack, _) => ("took back a turn on", true),
        (AuditAction::TurnReached, _) => ("reached the goal of a turn on", true),
        (AuditAction::TurnHandedBack, _) => ("handed back a turn on", true),
        (AuditAction::TurnWatching, _) => ("started watching a pull request on", true),
        (AuditAction::TurnRetried, _) => ("let agents try again on", true),
        (AuditAction::TurnRedone, _) => ("asked for changes on", true),
        (AuditAction::TagCreated, _) => ("created tag", true),
        (AuditAction::TagUpdated, _) => ("edited tag", true),
        (AuditAction::TagMerged, _) => ("merged tags into", true),
        (AuditAction::HeapPriorityChanged, _) => ("changed their priority for a heap", false),
        (AuditAction::DefaultHeapChanged, _) => ("changed their default heap", false),
        (AuditAction::ItemOpeningChanged, _) => ("changed how items open", false),
        (AuditAction::AgentHeapAdded, _) => ("added a heap to their agent's heaps", false),
        (AuditAction::AgentHeapRemoved, _) => ("took a heap out of their agent's heaps", false),
        (AuditAction::AgentRemoved, _) => ("removed one of their agents", false),
    }
}

/// How an action's diff is shaped (see `audit.rs`).
enum DiffShape {
    /// `{"field": value}`: the values something was created with.
    Created,
    /// `{"field": value}`: the values something had when it ended, such as an agent's heap.
    Ended,
    /// `{"field": {"before": …, "after": …}}`, plus fields that only describe the change, such as
    /// `items_switched`.
    Changed,
}

const fn classify_diff(action: AuditAction) -> DiffShape {
    match action {
        AuditAction::UserRegistered
        | AuditAction::TeamCreated
        | AuditAction::HeapCreated
        | AuditAction::ItemCreated
        | AuditAction::StepAdded
        | AuditAction::QuestionAsked
        | AuditAction::QuestionAnswered
        | AuditAction::QuestionWithdrawn
        | AuditAction::CommentAdded
        | AuditAction::DocumentPublished
        | AuditAction::DocumentCommentAdded
        | AuditAction::TurnOpened
        | AuditAction::TurnTakenBack
        | AuditAction::TurnHandedBack
        | AuditAction::TurnWatching
        | AuditAction::TurnRetried
        | AuditAction::TagCreated => DiffShape::Created,
        AuditAction::AgentRemoved => DiffShape::Ended,
        AuditAction::UserUpdated
        | AuditAction::TeamUpdated
        | AuditAction::HeapUpdated
        | AuditAction::HeapContextUpdated
        | AuditAction::HeapArchived
        | AuditAction::HeapUnarchived
        | AuditAction::HeapParentChanged
        | AuditAction::HeapPriorityChanged
        | AuditAction::DefaultHeapChanged
        | AuditAction::ItemOpeningChanged
        | AuditAction::AgentHeapAdded
        | AuditAction::AgentHeapRemoved
        | AuditAction::ItemUpdated
        | AuditAction::ItemMoved
        | AuditAction::ItemPlaced
        | AuditAction::TurnReached
        | AuditAction::TurnRedone
        | AuditAction::ReplyChanged
        | AuditAction::StepUpdated
        | AuditAction::TagUpdated
        | AuditAction::TagMerged => DiffShape::Changed,
    }
}

/// A diff value as the values before and after it, by the shape of the action's diff.
fn changed_values<'a>(shape: &DiffShape, value: &'a Value) -> (&'a Value, &'a Value) {
    match shape {
        DiffShape::Created => (&Value::Null, value),
        DiffShape::Ended => (value, &Value::Null),
        DiffShape::Changed => match (value.get("before"), value.get("after")) {
            (Some(before), Some(after)) => (before, after),
            _ => (&Value::Null, value),
        },
    }
}

fn describe_changes(entry: &AuditEntry, names: &Names, tz: &TimeZone, budget: &DiffBudget) -> Vec<AuditChange> {
    let Value::Object(fields) = &entry.diff else {
        return Vec::new();
    };
    // Declared fields in the order forms show them, then the ones no version declared, by name.
    let mut fields: Vec<(Option<AuditField>, &String, &Value)> = fields
        .iter()
        .map(|(key, value)| (AuditField::from_code(key), key, value))
        .collect();
    fields.sort_by_key(|(field, key, _)| (field.is_none(), field.map(|field| field as usize), key.as_str()));

    let shape = classify_diff(entry.action);
    let mut changes = Vec::new();
    for (field, key, value) in fields {
        let reading = field.map_or(
            Reading::Shown {
                form: Form::Plain,
                diffed: false,
            },
            |field| reading(field, entry.entity_type),
        );
        let (form, diffed) = match reading {
            Reading::Unshown => continue,
            Reading::Shown { form, diffed } => (form, diffed),
        };
        let (before, after) = changed_values(&shape, value);
        if has_no_value(before) && has_no_value(after) {
            continue;
        }
        let before = describe_value(form, before, names, tz);
        let after = describe_value(form, after, names, tz);
        let text_diff = match (&shape, &before, &after) {
            (DiffShape::Changed, Some(before), Some(after)) if diffed => budget.diff(before, after),
            _ => None,
        };
        let change = AuditChange {
            field: key.clone(),
            label: field
                .map_or(key.as_str(), |field| describe_field(field, entry.entity_type))
                .to_owned(),
            before,
            after,
            text_diff,
        };
        // A created value with no short form would only say "changed".
        if matches!(shape, DiffShape::Created) && change.after.is_none() {
            continue;
        }
        changes.push(change);
    }
    changes
}

fn has_no_value(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(values) => values.is_empty(),
        Value::Object(fields) => fields.is_empty(),
        Value::Bool(_) | Value::Number(_) => false,
    }
}

/// A field's label. An item's description is its context to people; a tag's stays a description.
const fn describe_field(field: AuditField, entity_type: EntityType) -> &'static str {
    match field {
        AuditField::Step | AuditField::QuestionStep => "Step",
        AuditField::StepTitle => "Step title",
        AuditField::StepContext => "Step context",
        AuditField::StepState => "Step state",
        AuditField::StepPlace => "Step place",
        AuditField::Placement => "Place in the list",
        AuditField::Question => "Question",
        AuditField::QuestionKind | AuditField::Kind => "Kind",
        AuditField::QuestionText => "Question text",
        AuditField::QuestionDetails => "Details",
        AuditField::QuestionChoices => "Choices",
        AuditField::QuestionMany => "Pick any",
        AuditField::QuestionLink => "Link",
        AuditField::QuestionPiece => "Piece",
        AuditField::QuestionRound => "Round",
        AuditField::Comment | AuditField::ReplyComment => "Comment",
        AuditField::CommentText => "Comment text",
        AuditField::Document => "Document",
        AuditField::DocumentVersion => "Version",
        AuditField::Reply => "Reply",
        AuditField::Reach => "Reach",
        AuditField::Goal => "Goal",
        AuditField::Line => "Line",
        AuditField::Source => "Source",
        AuditField::Why => "Why",
        AuditField::How => "How",
        AuditField::Reason => "Reason",
        AuditField::BlockerDone => "Blocker done",
        AuditField::AgentsPrepare => "Agents prepare new notes",
        AuditField::Title => "Title",
        AuditField::Heap => "Heap",
        // Never shown (see `reading`).
        AuditField::ItemTitle => field.code(),
        AuditField::Key => "Key",
        AuditField::Stage => "Stage",
        AuditField::Name => "Name",
        AuditField::DisplayName => "Display name",
        AuditField::Description if matches!(entity_type, EntityType::Item) => "Context",
        AuditField::Description => "Description",
        AuditField::Color => "Colour",
        AuditField::Context => "Context",
        AuditField::Links => "Links",
        AuditField::State => "State",
        AuditField::BlockedBy => "Blocked by",
        AuditField::Origin => "Made from",
        AuditField::BlockedReason => "Blocked because",
        AuditField::Need => "Need",
        AuditField::Effort => "Effort",
        AuditField::Impact => "Impact",
        AuditField::Due => "Due",
        AuditField::Tags => "Tags",
        AuditField::Weight => "Weight",
        AuditField::NeedWeight => "Need weight",
        AuditField::AgeWeight => "Age weight",
        AuditField::DeadlineWeight => "Deadline weight",
        AuditField::ValueWeight => "Value per effort weight",
        AuditField::TagsWeight => "Tags weight",
        AuditField::TagOrder => "Tag order",
        AuditField::Slug => "Link name",
        AuditField::Username => "Username",
        AuditField::Priority => "Priority",
        AuditField::HeapId => "Heap",
        AuditField::Email => "Email",
        AuditField::Url => "Pull request",
        AuditField::Parent => "Under heap",
        AuditField::ArchivedWith => "Archived with",
        AuditField::Merged => "Merged",
        // Never shown as one change of their own (see `reading`).
        AuditField::ArchivedAt => field.code(),
        // Never shown as a change (see `reading`): the phrase names the agent.
        AuditField::Agent => "Agent",
        AuditField::ItemOpening => "Open items",
    }
}

/// How a field's value reads in the log.
enum Reading {
    /// Left out: the action already says it, as with `archived_at` for an archiving.
    Unshown,
    /// One change, its values read as `form`; with a word diff when `diffed` and it was edited.
    Shown { form: Form, diffed: bool },
}

/// How a value reads as text.
#[derive(Clone, Copy)]
enum Form {
    /// A string as it is, a number, yes or no, or other JSON as JSON.
    Plain,
    /// The label of a coded value, or none for a code no version wrote.
    Coded(fn(&str) -> Option<&'static str>),
    /// A step's place: the number of the step it follows, or 0 for first.
    Place,
    /// A step, named by its title (its number is in the diff for API clients).
    Step,
    /// A question or comment, by its number after a prefix: `q2`, `c3`.
    Numbered(char),
    /// A heap recorded as `{"id", "name"}`: its name as it was then.
    HeapByName,
    /// A list of strings, joined.
    Joined,
    /// A recorded due date.
    Due,
    /// The name of the thing an ID refers to now, or the fallback.
    Named(&'static str),
    /// Tag IDs, as tag names.
    Tags,
    /// Heap tags merged into a team tag: each heap's tag as it wrote it, and its items.
    MergedTags,
}

/// How `field`'s value reads in the log. The texts people edit, an item's title and context, a step's, and a heap's
/// context, show an edit as a word diff; other text, such as a tag's name, shows in full.
fn reading(field: AuditField, entity_type: EntityType) -> Reading {
    let shown = |form| Reading::Shown { form, diffed: false };
    let coded = |label| shown(Form::Coded(label));
    match field {
        AuditField::ArchivedAt => Reading::Unshown,
        // The agent an own-heap entry or a removal is about; `describe_phrase` names it.
        AuditField::Agent => Reading::Unshown,
        // A heap priority or default heap change, the only entries about a user with a name, records the heap's for
        // account history; its `heap_id` already names the heap here.
        AuditField::Name if entity_type == EntityType::User => Reading::Unshown,
        // The name the log of the team an item left keeps for it; the phrase and the heap say the rest.
        AuditField::ItemTitle => Reading::Unshown,
        // The phrase says which way the item was placed.
        AuditField::Placement => Reading::Unshown,
        AuditField::Kind => coded(|code| Kind::from_code(code).map(Kind::label)),
        AuditField::Stage => coded(|code| Stage::from_code(code).map(Stage::label)),
        AuditField::State => coded(|code| StateKind::from_code(code).map(StateKind::label)),
        AuditField::StepState => coded(|code| StepState::from_code(code).map(StepState::label)),
        AuditField::Reach => coded(|code| Reach::from_code(code).map(Reach::label)),
        AuditField::Goal => coded(|code| Goal::from_code(code).map(Goal::label)),
        AuditField::Source => coded(|code| TurnSource::from_code(code).map(TurnSource::label)),
        AuditField::Why => coded(|code| TakeBackWhy::from_code(code).map(TakeBackWhy::label)),
        AuditField::How => coded(describe_how),
        AuditField::QuestionKind => coded(|code| QuestionKind::from_code(code).map(QuestionKind::label)),
        AuditField::Need => coded(|code| Need::from_code(code).map(Need::label)),
        AuditField::Effort | AuditField::Impact => coded(|code| Size::from_code(code).map(Size::label)),
        AuditField::Color => coded(|code| TagColor::from_code(code).map(TagColor::label)),
        AuditField::ItemOpening => coded(|code| ItemOpening::from_code(code).map(ItemOpening::label)),
        AuditField::StepPlace => shown(Form::Place),
        AuditField::Step => shown(Form::Step),
        AuditField::Question => shown(Form::Numbered('q')),
        AuditField::Comment => shown(Form::Numbered('c')),
        AuditField::Document => shown(Form::Numbered('d')),
        AuditField::QuestionChoices | AuditField::Links => shown(Form::Joined),
        AuditField::Due => shown(Form::Due),
        AuditField::BlockedBy | AuditField::Origin | AuditField::BlockerDone => shown(Form::Named("Unknown item")),
        AuditField::Heap | AuditField::HeapId => shown(Form::Named("Unknown heap")),
        AuditField::Tags | AuditField::TagOrder => shown(Form::Tags),
        // Only on a `TagMerged` entry: what the merge took in.
        AuditField::Merged => shown(Form::MergedTags),
        AuditField::Parent | AuditField::ArchivedWith => shown(Form::HeapByName),
        AuditField::Title | AuditField::Description | AuditField::StepTitle | AuditField::StepContext => {
            Reading::Shown {
                form: Form::Plain,
                diffed: entity_type == EntityType::Item,
            }
        }
        AuditField::Context => Reading::Shown {
            form: Form::Plain,
            diffed: entity_type == EntityType::Heap,
        },
        AuditField::QuestionText
        | AuditField::QuestionDetails
        | AuditField::QuestionMany
        | AuditField::QuestionStep
        | AuditField::QuestionLink
        | AuditField::QuestionPiece
        | AuditField::QuestionRound
        | AuditField::CommentText
        | AuditField::DocumentVersion
        | AuditField::Reply
        | AuditField::ReplyComment
        | AuditField::Line
        | AuditField::Reason
        | AuditField::Key
        | AuditField::Name
        | AuditField::DisplayName
        | AuditField::BlockedReason
        | AuditField::Weight
        | AuditField::NeedWeight
        | AuditField::AgeWeight
        | AuditField::DeadlineWeight
        | AuditField::ValueWeight
        | AuditField::TagsWeight
        | AuditField::AgentsPrepare
        | AuditField::Priority
        | AuditField::Slug
        | AuditField::Username
        | AuditField::Email
        | AuditField::Url => shown(Form::Plain),
    }
}

/// A diff value as text, or `None` when there was no value or it has no short form.
fn describe_value(form: Form, value: &Value, names: &Names, tz: &TimeZone) -> Option<String> {
    if value.is_null() {
        return None;
    }
    let text = match form {
        Form::Plain => match value {
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            Value::Bool(true) => "yes".to_owned(),
            Value::Bool(false) => "no".to_owned(),
            other => other.to_string(),
        },
        Form::Coded(label) => label(value.as_str()?)?.to_owned(),
        Form::Place => match value.as_u64()? {
            0 => "first".to_owned(),
            number => format!("after step {number}"),
        },
        Form::Step => value.get("title")?.as_str()?.to_owned(),
        Form::HeapByName => value.get("name")?.as_str()?.to_owned(),
        Form::Numbered(prefix) => format!("{prefix}{}", value.as_u64()?),
        Form::Joined => join(value.as_array()?.iter().filter_map(Value::as_str).map(str::to_owned))?,
        Form::Due => describe_recorded_due(value, tz)?,
        Form::Named(fallback) => names.of_value(value, fallback),
        Form::Tags => join(value.as_array()?.iter().map(|tag| names.of_value(tag, "Unknown tag")))?,
        Form::MergedTags => join(value.as_array()?.iter().map(|merged| {
            let heap = names.of_value(&merged["heap"], "Unknown heap");
            let name = merged["name"].as_str().unwrap_or_default();
            let items = merged["items"].as_u64().unwrap_or_default();
            format!("{heap}'s \u{201c}{name}\u{201d} ({})", count_items(items as usize))
        }))?,
    };
    Some(text)
}

fn count_items(count: usize) -> String {
    match count {
        1 => "1 item".to_owned(),
        n => format!("{n} items"),
    }
}

fn join(values: impl Iterator<Item = String>) -> Option<String> {
    let values: Vec<String> = values.collect();
    (!values.is_empty()).then(|| values.join(", "))
}

fn describe_recorded_due(value: &Value, tz: &TimeZone) -> Option<String> {
    let at = Timestamp::from_millis(value.get("at")?.as_i64()?)?;
    let firm = value.get("firm")?.as_bool()?;
    Some(describe_due_date(Due { at, firm }, tz))
}

/// How a turn came to be reached without a run saying so, as the entry's `how` records it.
fn describe_how(code: &str) -> Option<&'static str> {
    match code {
        "stage_set" => Some("Stage set by hand"),
        "already_met" => Some("Already at the goal"),
        "became" => Some("Defined when its note became"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use domain::text_diff::{DiffPiece, DiffPieceKind};
    use googletest::prelude::*;
    use serde_json::json;

    use super::*;
    use crate::diff_budget::READ_DIFF_BUDGET;
    use crate::diff_budget::costly::{SLACK, random_words, reordered_pair};

    fn piece(kind: DiffPieceKind, text: &str) -> DiffPiece {
        DiffPiece {
            kind,
            text: text.to_owned(),
        }
    }

    fn entry(action: AuditAction, entity_type: EntityType, diff: Value) -> AuditEntry {
        AuditEntry {
            id: Uuid::from_u128(1),
            team_id: TeamId::from_uuid(Uuid::from_u128(2)),
            heap_id: None,
            actor: UserId::from_uuid(Uuid::from_u128(3)),
            action,
            entity_type,
            entity_id: Uuid::from_u128(4),
            diff,
            run_id: None,
            created_at: Timestamp::EPOCH,
        }
    }

    /// The changes of one entry, with a page's budget for its word diffs.
    fn describe_changes(entry: &AuditEntry, names: &Names, tz: &TimeZone) -> Vec<AuditChange> {
        super::describe_changes(entry, names, tz, &DiffBudget::start())
    }

    fn change(field: &str, label: &str, before: Option<&str>, after: Option<&str>) -> AuditChange {
        AuditChange {
            field: field.to_owned(),
            label: label.to_owned(),
            before: before.map(str::to_owned),
            after: after.map(str::to_owned),
            text_diff: None,
        }
    }

    #[gtest]
    fn an_item_edit_reads_in_form_order_with_names_for_ids() {
        let tag = Uuid::from_u128(10);
        let mut names = Names::default();
        names.insert(tag, "backend");
        let diff = json!({
            "tags": { "before": [], "after": [tag.to_string()] },
            "state": { "before": "open", "after": "in_progress" },
            "title": { "before": "Old", "after": "New" },
        });

        let changes = describe_changes(
            &entry(AuditAction::ItemUpdated, EntityType::Item, diff),
            &names,
            &TimeZone::UTC,
        );

        expect_that!(
            changes,
            elements_are![
                eq(&change("title", "Title", Some("Old"), Some("New"))),
                eq(&change("state", "State", Some("Open"), Some("In progress"))),
                eq(&change("tags", "Tags", None, Some("backend"))),
            ]
        );
    }

    #[gtest]
    fn a_creation_lists_the_values_it_set_and_skips_empty_ones() {
        let diff = json!({
            "title": "Write docs", "description": null, "tags": [],
            "effort": "m", "due": { "at": 1_798_891_200_000_i64, "firm": false },
        });

        let changes = describe_changes(
            &entry(AuditAction::ItemCreated, EntityType::Item, diff),
            &Names::default(),
            &TimeZone::UTC,
        );

        expect_that!(
            changes,
            elements_are![
                eq(&change("title", "Title", None, Some("Write docs"))),
                eq(&change("effort", "Effort", None, Some("M"))),
                eq(&change("due", "Due", None, Some("around 2 Jan 2027"))),
            ]
        );
    }

    #[gtest]
    fn archiving_shows_no_timestamp() {
        let archived = describe_changes(
            &entry(
                AuditAction::HeapArchived,
                EntityType::Heap,
                json!({ "archived_at": { "before": null, "after": 5 } }),
            ),
            &Names::default(),
            &TimeZone::UTC,
        );

        expect_that!(archived, is_empty());
    }

    #[gtest]
    fn a_parent_change_and_an_archive_with_another_heap_name_the_heaps() {
        let names = Names::default();
        let moved_under = describe_changes(
            &entry(
                AuditAction::HeapParentChanged,
                EntityType::Heap,
                json!({ "parent": { "before": null, "after": { "id": "a", "name": "Home" } } }),
            ),
            &names,
            &TimeZone::UTC,
        );
        let moved_out = describe_changes(
            &entry(
                AuditAction::HeapParentChanged,
                EntityType::Heap,
                json!({ "parent": { "before": { "id": "a", "name": "Home" }, "after": null } }),
            ),
            &names,
            &TimeZone::UTC,
        );
        let archived = describe_changes(
            &entry(
                AuditAction::HeapArchived,
                EntityType::Heap,
                json!({
                    "archived_at": { "before": null, "after": 5 },
                    "archived_with": { "id": "a", "name": "Home" },
                }),
            ),
            &names,
            &TimeZone::UTC,
        );

        expect_that!(
            moved_under,
            elements_are![eq(&change("parent", "Under heap", None, Some("Home")))]
        );
        expect_that!(
            moved_out,
            elements_are![eq(&change("parent", "Under heap", Some("Home"), None))]
        );
        expect_that!(
            archived,
            elements_are![eq(&change("archived_with", "Archived with", None, Some("Home")))]
        );
    }

    #[gtest]
    fn a_weights_save_labels_the_heap_weights_that_changed() {
        let diff = json!({
            "value_weight": { "before": 10, "after": 0 },
            "need_weight": { "before": 10, "after": 30 },
        });

        let changes = describe_changes(
            &entry(AuditAction::HeapUpdated, EntityType::Heap, diff),
            &Names::default(),
            &TimeZone::UTC,
        );

        expect_that!(
            changes,
            elements_are![
                eq(&change("need_weight", "Need weight", Some("10"), Some("30"))),
                eq(&change(
                    "value_weight",
                    "Value per effort weight",
                    Some("10"),
                    Some("0")
                )),
            ]
        );
    }

    #[gtest]
    fn an_entry_about_the_actor_does_not_name_them_again() {
        expect_that!(
            describe_action(AuditAction::UserUpdated, true),
            eq(("updated their profile", false))
        );
    }

    #[gtest]
    fn removing_an_agent_has_a_static_phrase() {
        expect_that!(
            describe_action(AuditAction::AgentRemoved, false),
            eq(("removed one of their agents", false))
        );
    }

    #[gtest]
    fn a_step_added_shows_its_title_and_context() {
        let diff = json!({ "step": { "number": 3, "title": "Run in staging" }, "step_context": "Use the blue stack" });

        let changes = describe_changes(
            &entry(AuditAction::StepAdded, EntityType::Item, diff),
            &Names::default(),
            &TimeZone::UTC,
        );

        expect_that!(
            changes,
            elements_are![
                eq(&change("step", "Step", None, Some("Run in staging"))),
                eq(&change(
                    "step_context",
                    "Step context",
                    None,
                    Some("Use the blue stack")
                )),
            ]
        );
        expect_that!(
            describe_action(AuditAction::StepAdded, false),
            eq(("added a step to", true))
        );
    }

    #[gtest]
    fn a_step_change_names_the_step_first_then_what_changed() {
        let diff = json!({
            "step_state": { "before": "open", "after": "ticked" },
            "step_title": { "before": "Run in staging", "after": "Run in prod" },
            "step": { "number": 3, "title": "Run in prod" },
            "step_context": { "before": "old", "after": null },
        });

        let changes = describe_changes(
            &entry(AuditAction::StepUpdated, EntityType::Item, diff),
            &Names::default(),
            &TimeZone::UTC,
        );

        expect_that!(
            changes,
            elements_are![
                eq(&change("step", "Step", None, Some("Run in prod"))),
                eq(&AuditChange {
                    text_diff: Some(WordDiff {
                        pieces: vec![
                            piece(DiffPieceKind::Same, "Run in "),
                            piece(DiffPieceKind::Removed, "staging"),
                            piece(DiffPieceKind::Added, "prod"),
                        ],
                        spacing_only: false,
                    }),
                    ..change("step_title", "Step title", Some("Run in staging"), Some("Run in prod"))
                }),
                eq(&change("step_context", "Step context", Some("old"), None)),
                eq(&change("step_state", "Step state", Some("Open"), Some("Ticked"))),
            ]
        );
        expect_that!(
            describe_action(AuditAction::StepUpdated, false),
            eq(("changed a step of", true))
        );
    }

    #[gtest]
    fn a_moved_step_shows_the_step_it_now_follows() {
        let diff = json!({
            "step": { "number": 3, "title": "Run in prod" },
            "step_place": { "before": 2, "after": 0 },
        });

        let changes = describe_changes(
            &entry(AuditAction::StepUpdated, EntityType::Item, diff),
            &Names::default(),
            &TimeZone::UTC,
        );

        expect_that!(
            changes,
            elements_are![
                eq(&change("step", "Step", None, Some("Run in prod"))),
                eq(&change("step_place", "Step place", Some("after step 2"), Some("first"))),
            ]
        );
    }

    #[gtest]
    fn an_edited_context_comes_with_a_word_diff() {
        let diff = json!({
            "description": { "before": "Ship it on Friday.\nTell the team.", "after": "Ship it on Monday.\nTell the team." },
            "title": { "before": "Launch", "after": "Launch day" },
        });

        let changes = describe_changes(
            &entry(AuditAction::ItemUpdated, EntityType::Item, diff),
            &Names::default(),
            &TimeZone::UTC,
        );

        expect_that!(
            changes,
            elements_are![
                field!(
                    AuditChange.text_diff,
                    some(field!(
                        WordDiff.pieces,
                        elements_are![
                            eq(&piece(DiffPieceKind::Same, "Launch")),
                            eq(&piece(DiffPieceKind::Added, " day")),
                        ]
                    ))
                ),
                field!(
                    AuditChange.text_diff,
                    some(field!(
                        WordDiff.pieces,
                        elements_are![
                            eq(&piece(DiffPieceKind::Same, "Ship it on ")),
                            eq(&piece(DiffPieceKind::Removed, "Friday.")),
                            eq(&piece(DiffPieceKind::Added, "Monday.")),
                            eq(&piece(DiffPieceKind::Same, "\nTell the team.")),
                        ]
                    ))
                ),
            ]
        );
    }

    #[gtest]
    fn a_heaps_edited_context_comes_with_a_word_diff() {
        let diff =
            json!({ "context": { "before": "Planning for the web app", "after": "Planning for the whole web app" } });

        let changes = describe_changes(
            &entry(AuditAction::HeapContextUpdated, EntityType::Heap, diff),
            &Names::default(),
            &TimeZone::UTC,
        );

        expect_that!(
            changes,
            elements_are![field!(
                AuditChange.text_diff,
                some(field!(
                    WordDiff.pieces,
                    contains(eq(&piece(DiffPieceKind::Added, "whole ")))
                ))
            )]
        );
    }

    #[gtest]
    fn a_heaps_links_read_as_the_joined_strings() {
        let diff = json!({ "links": {
            "before": [],
            "after": ["Repo <https://github.com/x/y>", "Docs <https://docs.example.com>"],
        } });

        let changes = describe_changes(
            &entry(AuditAction::HeapContextUpdated, EntityType::Heap, diff),
            &Names::default(),
            &TimeZone::UTC,
        );

        expect_that!(
            changes,
            elements_are![all!(
                field!(AuditChange.label, eq("Links")),
                field!(AuditChange.before, none()),
                field!(
                    AuditChange.after,
                    some(eq("Repo <https://github.com/x/y>, Docs <https://docs.example.com>"))
                )
            )]
        );
    }

    #[gtest]
    fn a_change_that_cant_be_diffed_shows_in_full() {
        let item_edit = json!({
            // Set from nothing, cleared to nothing, and rewritten: nothing to diff, or too little kept.
            "description": { "before": null, "after": "A new context" },
            "step_context": { "before": "Old notes here", "after": null },
            "title": { "before": "Fix the login page", "after": "Write the release notes" },
            "state": { "before": "open", "after": "in_progress" },
        });
        let tag_edit = json!({ "name": { "before": "back end work", "after": "back end" } });
        let item_created = json!({ "title": "Fix the login page" });

        let changes: Vec<AuditChange> = [
            entry(AuditAction::ItemUpdated, EntityType::Item, item_edit),
            entry(AuditAction::TagUpdated, EntityType::Tag, tag_edit),
            entry(AuditAction::ItemCreated, EntityType::Item, item_created),
        ]
        .iter()
        .flat_map(|entry| describe_changes(entry, &Names::default(), &TimeZone::UTC))
        .collect();

        expect_that!(changes, len(eq(6)));
        expect_that!(changes, each(field!(AuditChange.text_diff, none())));
    }

    #[gtest]
    fn a_tag_merge_shows_the_heap_tags_it_took_in() {
        let launch = Uuid::from_u128(20);
        let mut names = Names::default();
        names.insert(launch, "Launch");
        let merged = json!({ "merged": [
            { "heap": launch.to_string(), "tag": Uuid::from_u128(21).to_string(), "name": "billing", "description": null, "items": 1 },
            { "heap": Uuid::from_u128(22).to_string(), "tag": Uuid::from_u128(23).to_string(), "name": "Billing", "description": null, "items": 3 },
        ] });

        let changes = describe_changes(
            &entry(AuditAction::TagMerged, EntityType::Tag, merged),
            &names,
            &TimeZone::UTC,
        );

        expect_that!(
            changes,
            elements_are![eq(&change(
                "merged",
                "Merged",
                None,
                Some("Launch's \u{201c}billing\u{201d} (1 item), Unknown heap's \u{201c}Billing\u{201d} (3 items)")
            ))]
        );
    }

    #[gtest]
    fn a_new_team_or_heap_and_a_rename_show_the_link_name() {
        let created = describe_changes(
            &entry(
                AuditAction::TeamCreated,
                EntityType::Team,
                json!({ "name": "Ops", "slug": "ops" }),
            ),
            &Names::default(),
            &TimeZone::UTC,
        );
        let renamed = describe_changes(
            &entry(
                AuditAction::HeapUpdated,
                EntityType::Heap,
                json!({ "slug": { "before": "ops", "after": "infra" } }),
            ),
            &Names::default(),
            &TimeZone::UTC,
        );

        expect_that!(created, contains(eq(&change("slug", "Link name", None, Some("ops")))));
        expect_that!(
            renamed,
            elements_are![eq(&change("slug", "Link name", Some("ops"), Some("infra")))]
        );
    }

    #[gtest]
    fn a_sign_up_shows_the_username() {
        let changes = describe_changes(
            &entry(
                AuditAction::UserRegistered,
                EntityType::User,
                json!({ "username": "ada" }),
            ),
            &Names::default(),
            &TimeZone::UTC,
        );

        expect_that!(
            changes,
            elements_are![eq(&change("username", "Username", None, Some("ada")))]
        );
    }

    #[gtest]
    fn a_priority_change_names_the_heap_and_shows_the_priority_before_and_after() {
        let heap = Uuid::from_u128(20);
        let mut names = Names::default();
        names.insert(heap, "Launch");
        // The heap's name as recorded stays out: `heap_id` names the heap once.
        let diff = json!({ "heap_id": heap.to_string(), "name": "Launch", "priority": { "before": 1, "after": 7 } });

        let named = describe_changes(
            &entry(AuditAction::HeapPriorityChanged, EntityType::User, diff.clone()),
            &names,
            &TimeZone::UTC,
        );
        let unknown = describe_changes(
            &entry(AuditAction::HeapPriorityChanged, EntityType::User, diff),
            &Names::default(),
            &TimeZone::UTC,
        );

        expect_that!(
            named,
            unordered_elements_are![
                eq(&change("heap_id", "Heap", None, Some("Launch"))),
                eq(&change("priority", "Priority", Some("1"), Some("7"))),
            ]
        );
        expect_that!(
            unknown,
            contains(eq(&change("heap_id", "Heap", None, Some("Unknown heap"))))
        );
    }

    #[gtest]
    fn a_default_heap_change_names_the_heap_before_and_after() {
        let (old, new) = (Uuid::from_u128(20), Uuid::from_u128(21));
        let mut names = Names::default();
        names.insert(old, "Launch");
        names.insert(new, "Garden");
        let diff = json!({ "heap_id": { "before": old.to_string(), "after": new.to_string() } });

        let changes = describe_changes(
            &entry(AuditAction::DefaultHeapChanged, EntityType::User, diff),
            &names,
            &TimeZone::UTC,
        );

        expect_that!(
            changes,
            elements_are![eq(&change("heap_id", "Heap", Some("Launch"), Some("Garden")))]
        );
    }

    #[gtest]
    fn an_item_opening_change_names_the_way_before_and_after() {
        let diff = json!({ "item_opening": { "before": "pane", "after": "full_screen" } });

        let changes = describe_changes(
            &entry(AuditAction::ItemOpeningChanged, EntityType::User, diff),
            &Names::default(),
            &TimeZone::UTC,
        );

        expect_that!(
            changes,
            elements_are![eq(&change(
                "item_opening",
                "Open items",
                Some("Beside the list"),
                Some("Full screen")
            ))]
        );
    }

    #[gtest]
    fn an_agent_heap_added_names_the_heap() {
        let heap = Uuid::from_u128(22);
        let mut names = Names::default();
        names.insert(heap, "Launch");
        let diff = json!({ "heap_id": { "before": null, "after": heap.to_string() } });

        let changes = describe_changes(
            &entry(AuditAction::AgentHeapAdded, EntityType::User, diff),
            &names,
            &TimeZone::UTC,
        );

        expect_that!(
            changes,
            elements_are![eq(&change("heap_id", "Heap", None, Some("Launch")))]
        );
    }

    #[gtest]
    fn an_own_heap_entry_names_the_heap_and_the_agent_in_its_phrase_not_as_a_change() {
        let heap = Uuid::from_u128(22);
        let mut names = Names::default();
        names.insert(heap, "Launch");
        let added = json!({ "heap_id": { "before": null, "after": heap.to_string() }, "agent": "laptop" });
        let removed = json!({ "heap_id": { "before": heap.to_string(), "after": null }, "agent": "laptop" });

        let changes = |action, diff: &Value| {
            describe_changes(&entry(action, EntityType::User, diff.clone()), &names, &TimeZone::UTC)
        };
        expect_that!(
            changes(AuditAction::AgentHeapAdded, &added),
            elements_are![eq(&change("heap_id", "Heap", None, Some("Launch")))]
        );
        expect_that!(
            changes(AuditAction::AgentHeapRemoved, &removed),
            elements_are![eq(&change("heap_id", "Heap", Some("Launch"), None))]
        );
        let phrase = |action, diff: &Value| describe_phrase(action, EntityType::User, true, diff).0;
        expect_that!(
            phrase(AuditAction::AgentHeapAdded, &added),
            eq("added a heap to the heaps of their agent laptop")
        );
        expect_that!(
            phrase(AuditAction::AgentHeapRemoved, &removed),
            eq("took a heap out of the heaps of their agent laptop")
        );
    }

    #[gtest]
    fn a_page_of_costly_edits_gives_up_its_diffs_within_the_budget() {
        // 10,000 one-letter words, the most a description holds, and the same words in reverse order: every word is
        // shared, so the count lets it through, and a full diff takes about a second.
        let (before, after) = reordered_pair(&random_words(10_000), 10_000);
        let edit = entry(
            AuditAction::ItemUpdated,
            EntityType::Item,
            json!({ "description": { "before": before, "after": after } }),
        );
        let entries = vec![edit; usize::try_from(MAX_AUDIT_PAGE).unwrap_or(0)];
        let started = Instant::now();

        let page = present_page(entries, None, &Names::default(), &HashMap::new(), &TimeZone::UTC);

        // The budget, and time to read the texts and present the page around it (see SLACK).
        expect_that!(started.elapsed(), lt(READ_DIFF_BUDGET + SLACK));
        expect_that!(
            page.entries,
            each(field!(
                AuditEntryView.changes,
                elements_are![field!(AuditChange.text_diff, none())]
            ))
        );
    }
}
