//! Tag use cases: listing, creating and editing a heap's tags and a team's tags. Tags are never deleted.
//!
//! A heap's tags are its own and its team's.
//!
//! Making a team tag, or renaming one, into a name that heap tags of the team have merges them into it, once the
//! caller has confirmed the reach: the heap tags it takes in, and how many items carry each.

use std::collections::{BTreeMap, BTreeSet};

use domain::audit::{AuditAction, AuditField, EntityType};
use domain::heap::Heap;
use domain::permission::{
    TagAction, TagListAction, allowed_tag_actions, allowed_tag_list_actions, allowed_team_tag_actions,
    allowed_team_tag_list_actions,
};
use domain::tag::{NewTag, Tag, TagName, TagOwner, TagPatch, merged_tag_order, pick_color, reach_text};
use domain::{HeapId, ItemId, TagId, TeamId, Timestamp, Version};
use store::audit::NewAuditEntry;
use store::{ConnectionTrait, StoreError};

use crate::access::{authorize_heap, authorize_heap_write, authorize_team, authorize_team_write};
use crate::audit::{describe_new_tag, diff_tags};
use crate::auth::sha256_hex;
use crate::error::check_version;
use crate::{Principal, ServiceError, Services, commit};

/// A tag with what the caller may do with it.
#[derive(Debug)]
pub struct TagView {
    pub tag: Tag,
    pub allowed_actions: Vec<TagAction>,
}

/// The tags of a heap, by name: its own, and its team's apart.
#[derive(Debug)]
pub struct TagList {
    pub heap: Heap,
    pub tags: Vec<TagView>,
    pub team_tags: Vec<TagView>,
    pub allowed_actions: Vec<TagListAction>,
}

/// Every tag of a team (not of its heaps), by name.
#[derive(Debug)]
pub struct TeamTagList {
    pub tags: Vec<TagView>,
    pub allowed_actions: Vec<TagListAction>,
}

/// The heap tags in use that a team tag's name would merge, and what they hold: what the caller confirms before a merge
/// (architecture.md, API §9).
#[derive(Clone, Debug)]
pub struct MergeReach {
    /// Names this reach: a client that confirms with it has seen exactly these heap tags and counts.
    pub token: String,
    /// By heap name, then heap ID.
    pub entries: Vec<ReachEntry>,
}

/// One heap tag in a [`MergeReach`].
#[derive(Clone, Debug)]
pub struct ReachEntry {
    pub heap: Heap,
    pub tag: Tag,
    /// Items with an active link to the tag, whatever their state.
    pub items: u32,
}

impl Services {
    pub async fn list_tags(&self, principal: Principal, heap_id: HeapId) -> Result<TagList, ServiceError> {
        let heap = authorize_heap(&self.db, principal, heap_id).await?;
        let (tags, team_tags) = store::tags::list_tags(&self.db, heap_id)
            .await?
            .into_iter()
            .map(|tag| {
                // A team's tag is edited on the team's path, even from an archived heap's list.
                let allowed_actions = match tag.owner {
                    TagOwner::Heap(_) => allowed_tag_actions(&heap),
                    TagOwner::Team(_) => allowed_team_tag_actions(),
                };
                TagView { tag, allowed_actions }
            })
            .partition(|view| matches!(view.tag.owner, TagOwner::Heap(_)));
        Ok(TagList {
            allowed_actions: allowed_tag_list_actions(&heap),
            heap,
            tags,
            team_tags,
        })
    }

    /// Adds a tag to the heap. Fails with [`ServiceError::TagNameTaken`] if the heap has one with that name,
    /// ignoring case, and with [`ServiceError::TeamTagNameTaken`] if its team has.
    pub async fn create_tag(
        &self,
        principal: Principal,
        heap_id: HeapId,
        fields: NewTag,
    ) -> Result<TagView, ServiceError> {
        let txn = self.begin().await?;
        let heap = authorize_heap_write(&txn, principal, heap_id).await?;
        ensure_name_free(&txn, &heap, &fields.name, None).await?;

        let tag = self
            .add_tag(&txn, principal, heap.team_id, TagOwner::Heap(heap_id), fields)
            .await?;
        commit(txn).await?;

        tracing::info!(%heap_id, tag_id = %tag.id, user_id = %principal.user_id, "tag created");
        Ok(TagView {
            allowed_actions: allowed_tag_actions(&heap),
            tag,
        })
    }

    /// Renames a tag or changes its description or colour, if it is still at version `expected`.
    ///
    /// A patch that changes nothing succeeds and returns the tag unchanged, without an audit entry. A tag of another
    /// heap than `heap_id`, such as a team's tag, is [`ServiceError::NotFound`].
    pub async fn update_tag(
        &self,
        principal: Principal,
        heap_id: HeapId,
        tag_id: TagId,
        patch: TagPatch,
        expected: Version,
    ) -> Result<TagView, ServiceError> {
        let txn = self.begin().await?;
        let heap = authorize_heap_write(&txn, principal, heap_id).await?;
        let current = read_tag_of(&txn, TagOwner::Heap(heap_id), tag_id).await?;
        check_version(current.version, expected)?;

        let allowed_actions = allowed_tag_actions(&heap);
        let Some(edited) = current.apply_patch(&patch) else {
            return Ok(TagView {
                tag: current,
                allowed_actions,
            });
        };
        ensure_name_free(&txn, &heap, &edited.name, Some(tag_id)).await?;
        let saved = self
            .save_tag(&txn, principal, heap.team_id, &current, &edited, self.now())
            .await?;
        commit(txn).await?;

        tracing::info!(%heap_id, tag_id = %saved.id, user_id = %principal.user_id, version = saved.version.get(), "tag updated");
        Ok(TagView {
            tag: saved,
            allowed_actions,
        })
    }

    /// The team's tags, by name.
    pub async fn list_team_tags(&self, principal: Principal, team_id: TeamId) -> Result<TeamTagList, ServiceError> {
        authorize_team(&self.db, principal, team_id).await?;
        let tags = store::tags::list_team_tags(&self.db, team_id)
            .await?
            .into_iter()
            .map(|tag| TagView {
                tag,
                allowed_actions: allowed_team_tag_actions(),
            })
            .collect();
        Ok(TeamTagList {
            tags,
            allowed_actions: allowed_team_tag_list_actions(),
        })
    }

    /// Adds a tag to the team, so every heap of the team has it. Fails with [`ServiceError::TagNameTaken`] if the
    /// team has a tag with that name, ignoring case.
    ///
    /// Heap tags of the team's heaps (archived ones included) with that name are merged into it. That needs
    /// `confirm`, the token of their reach; without it, or with a stale one, the write fails with
    /// [`ServiceError::TagMergeUnconfirmed`] and the current reach. A name no heap tag has needs none.
    pub async fn create_team_tag(
        &self,
        principal: Principal,
        team_id: TeamId,
        fields: NewTag,
        confirm: Option<&str>,
    ) -> Result<TagView, ServiceError> {
        let txn = self.begin().await?;
        let heaps = authorize_team_write(&txn, principal, team_id).await?;
        ensure_team_tag_name_free(&txn, team_id, &fields.name, None).await?;
        let reach = reach_of(&txn, &heaps, &fields.name).await?;
        ensure_confirmed(&fields.name, &reach, confirm)?;

        let tag = self
            .add_tag(&txn, principal, team_id, TagOwner::Team(team_id), fields)
            .await?;
        let merged = reach.entries.len();
        self.merge_heap_tags(&txn, principal, team_id, &tag, reach.entries, &heaps, tag.created_at)
            .await?;
        commit(txn).await?;

        tracing::info!(%team_id, tag_id = %tag.id, user_id = %principal.user_id, merged, "team tag created");
        Ok(TagView {
            allowed_actions: allowed_team_tag_actions(),
            tag,
        })
    }

    /// Renames a team's tag or changes its description or colour, if it is still at version `expected`.
    ///
    /// A patch that changes nothing succeeds and returns the tag unchanged, without an audit entry. A tag that
    /// isn't a tag of `team_id` is [`ServiceError::NotFound`]. A rename to another name than the tag's own, ignoring
    /// case, merges the heap tags that name has, and needs `confirm` as [`Self::create_team_tag`] does.
    pub async fn update_team_tag(
        &self,
        principal: Principal,
        team_id: TeamId,
        tag_id: TagId,
        patch: TagPatch,
        expected: Version,
        confirm: Option<&str>,
    ) -> Result<TagView, ServiceError> {
        let txn = self.begin().await?;
        let heaps = authorize_team_write(&txn, principal, team_id).await?;
        let current = read_tag_of(&txn, TagOwner::Team(team_id), tag_id).await?;
        check_version(current.version, expected)?;

        let allowed_actions = allowed_team_tag_actions();
        let Some(edited) = current.apply_patch(&patch) else {
            return Ok(TagView {
                tag: current,
                allowed_actions,
            });
        };
        ensure_team_tag_name_free(&txn, team_id, &edited.name, Some(tag_id)).await?;
        let reach = if edited.name.to_key() == current.name.to_key() {
            MergeReach {
                token: String::new(),
                entries: Vec::new(),
            }
        } else {
            reach_of(&txn, &heaps, &edited.name).await?
        };
        ensure_confirmed(&edited.name, &reach, confirm)?;
        let now = self.now();
        let saved = self.save_tag(&txn, principal, team_id, &current, &edited, now).await?;
        let merged = reach.entries.len();
        self.merge_heap_tags(&txn, principal, team_id, &saved, reach.entries, &heaps, now)
            .await?;
        commit(txn).await?;

        tracing::info!(%team_id, tag_id = %saved.id, user_id = %principal.user_id, version = saved.version.get(), merged, "team tag updated");
        Ok(TagView {
            tag: saved,
            allowed_actions,
        })
    }

    /// Adds a tag of `owner`, which is in `team_id`, with a colour picked for it when the caller gave none.
    async fn add_tag(
        &self,
        txn: &impl ConnectionTrait,
        principal: Principal,
        team_id: TeamId,
        owner: TagOwner,
        fields: NewTag,
    ) -> Result<Tag, ServiceError> {
        let color = match fields.color {
            Some(color) => color,
            None => {
                let others = match owner {
                    TagOwner::Heap(heap_id) => store::tags::list_tags(txn, heap_id).await?,
                    TagOwner::Team(team_id) => store::tags::list_team_tags(txn, team_id).await?,
                };
                pick_color(others.iter().map(|tag| tag.color))
            }
        };
        let now = self.now();
        let tag = Tag::new(TagId::from_uuid(self.new_id(now)), owner, fields, color, now);
        store::tags::insert_tag(txn, &tag)
            .await
            .map_err(|e| name_taken_on_duplicate(e, &tag))?;
        let diff = describe_new_tag(&tag);
        self.record_tag(txn, team_id, principal, AuditAction::TagCreated, &tag, diff, now)
            .await?;
        Ok(tag)
    }

    /// Writes `edited`, the new form of `current`, if `current` is still the stored version.
    async fn save_tag(
        &self,
        txn: &impl ConnectionTrait,
        principal: Principal,
        team_id: TeamId,
        current: &Tag,
        edited: &Tag,
        now: Timestamp,
    ) -> Result<Tag, ServiceError> {
        let saved = store::tags::update_tag(txn, edited, current.version)
            .await
            .map_err(|e| name_taken_on_duplicate(e, edited))?
            .ok_or(ServiceError::written_since(current.version))?;
        let diff = diff_tags(current, &saved);
        self.record_tag(txn, team_id, principal, AuditAction::TagUpdated, &saved, diff, now)
            .await?;
        Ok(saved)
    }

    /// Merges the heap tags of `reach` into the team tag `team_tag`, at `now`, by the caller.
    ///
    /// Each item that carries one of them, open or closed, gets the team tag in their place, and so do the heaps' tag
    /// orders (the team tag takes the highest position among them). The heap tags are marked merged. The team tag's
    /// entry lists them; each item's entry says its tag change, so the item's history shows who merged and when.
    /// Orders follow the merge and get no entries.
    ///
    /// Size assumption: a merge does a handful of queries per item it reaches. That is fine for merges of up to a few
    /// hundred items; there is no limit.
    #[allow(clippy::too_many_arguments)] // The merge's inputs, all read by the callers under the locks.
    async fn merge_heap_tags(
        &self,
        txn: &impl ConnectionTrait,
        principal: Principal,
        team_id: TeamId,
        team_tag: &Tag,
        reach: Vec<ReachEntry>,
        heaps: &[Heap],
        now: Timestamp,
    ) -> Result<(), ServiceError> {
        if reach.is_empty() {
            return Ok(());
        }
        let merged: BTreeSet<TagId> = reach.iter().map(|entry| entry.tag.id).collect();
        let merged_ids: Vec<TagId> = merged.iter().copied().collect();
        let team_tag_id = team_tag.id;
        // The set arithmetic of every place a tag is named: take the merged tags out, put the team tag in.
        let replaced = |tags: &BTreeSet<TagId>| -> Option<BTreeSet<TagId>> {
            (!tags.is_disjoint(&merged)).then(|| {
                let mut tags: BTreeSet<TagId> = tags.difference(&merged).copied().collect();
                tags.insert(team_tag_id);
                tags
            })
        };

        let item_ids: BTreeSet<ItemId> = store::items::list_active_tag_links(txn, &merged_ids)
            .await?
            .into_iter()
            .map(|(item, _)| item)
            .collect();
        for item_id in item_ids {
            let item = store::items::find_item(txn, item_id).await?.ok_or_else(|| {
                StoreError::corrupt("items", &item_id.to_string(), "an item with a tag link is missing")
            })?;
            let Some(tags) = replaced(&item.tags) else {
                continue;
            };
            let edited = domain::item::Item {
                tags: tags.clone(),
                ..item.clone()
            };
            store::items::update_item(txn, &edited, item.version, now)
                .await?
                .ok_or_else(|| row_changed("items", &item_id.to_string()))?;
            let ids = |tags: &BTreeSet<TagId>| tags.iter().map(ToString::to_string).collect::<Vec<_>>();
            let diff = serde_json::json!({
                AuditField::Tags.code(): { "before": ids(&item.tags), "after": ids(&tags) },
            });
            let entity = (EntityType::Item, *item.id.as_uuid());
            let entry = NewAuditEntry {
                heap_id: Some(item.heap_id),
                ..self.new_entry(team_id, principal.user_id, AuditAction::TagMerged, entity, diff, now)
            };
            store::audit::insert_audit_entry(txn, &entry).await?;
        }

        // A heap tag is named only in its own heap's tag order.
        let reached: BTreeSet<HeapId> = reach.iter().map(|entry| entry.heap.id).collect();
        for heap in heaps.iter().filter(|heap| reached.contains(&heap.id)) {
            if let Some(tag_order) = merged_tag_order(&heap.tag_order, team_tag_id, &merged) {
                let edited = Heap {
                    tag_order,
                    ..heap.clone()
                };
                store::heaps::update_heap(txn, &edited, heap.version)
                    .await?
                    .ok_or_else(|| row_changed("heaps", &heap.id.to_string()))?;
            }
        }

        store::tags::mark_merged(txn, &merged_ids, team_tag_id).await?;
        let listed: Vec<serde_json::Value> = reach
            .iter()
            .map(|entry| {
                serde_json::json!({
                    "heap": entry.heap.id.to_string(),
                    "tag": entry.tag.id.to_string(),
                    "name": entry.tag.name.as_str(),
                    "description": entry.tag.description.as_ref().map(|d| d.as_str()),
                    "items": entry.items,
                })
            })
            .collect();
        self.record_tag(
            txn,
            team_id,
            principal,
            AuditAction::TagMerged,
            team_tag,
            serde_json::json!({ AuditField::Merged.code(): listed }),
            now,
        )
        .await?;
        Ok(())
    }
}

/// A row changed under the merge, which its transaction rules out.
fn row_changed(table: &'static str, id: &str) -> ServiceError {
    StoreError::corrupt(table, id, "a row changed during a merge").into()
}

/// The heap tags in use of `heaps` that `name` would merge, with their item counts, and the token that names them.
/// Empty when no heap tag has the name.
async fn reach_of(db: &impl ConnectionTrait, heaps: &[Heap], name: &TagName) -> Result<MergeReach, ServiceError> {
    let heap_ids: Vec<HeapId> = heaps.iter().map(|heap| heap.id).collect();
    let tags = store::tags::list_heap_tags_named(db, &heap_ids, name).await?;
    let tag_ids: Vec<TagId> = tags.iter().map(|tag| tag.id).collect();
    let mut counts: BTreeMap<TagId, u32> = BTreeMap::new();
    for (_, tag) in store::items::list_active_tag_links(db, &tag_ids).await? {
        *counts.entry(tag).or_default() += 1;
    }
    let mut entries = Vec::with_capacity(tags.len());
    for tag in tags {
        // The query names heap tags of `heaps` only.
        let heap = match tag.owner {
            TagOwner::Heap(heap_id) => heaps.iter().find(|heap| heap.id == heap_id),
            TagOwner::Team(_) => None,
        }
        .ok_or_else(|| StoreError::corrupt("tags", &tag.id.to_string(), "a heap tag of no heap asked for"))?;
        entries.push(ReachEntry {
            items: counts.get(&tag.id).copied().unwrap_or(0),
            heap: heap.clone(),
            tag,
        });
    }
    entries.sort_by(|a, b| (a.heap.name.as_str(), a.heap.id).cmp(&(b.heap.name.as_str(), b.heap.id)));
    let text = reach_text(entries.iter().map(|entry| (entry.tag.id, entry.items)));
    // The first 8 bytes of the SHA-256: 16 hex digits, enough to tell one reach from another.
    let token = sha256_hex(&text).chars().take(16).collect();
    Ok(MergeReach { token, entries })
}

/// Refuses a write that would merge heap tags unless `confirm` is the token of exactly this reach. An empty reach
/// merges nothing, so it needs none.
fn ensure_confirmed(name: &TagName, reach: &MergeReach, confirm: Option<&str>) -> Result<(), ServiceError> {
    if reach.entries.is_empty() || confirm == Some(reach.token.as_str()) {
        return Ok(());
    }
    Err(ServiceError::TagMergeUnconfirmed {
        name: name.as_str().to_owned(),
        reach: reach.clone(),
    })
}

/// The tag `tag_id`, when it is one of `owner`'s.
async fn read_tag_of(db: &impl ConnectionTrait, owner: TagOwner, tag_id: TagId) -> Result<Tag, ServiceError> {
    store::tags::find_tag(db, tag_id)
        .await?
        .filter(|tag| tag.owner == owner)
        .ok_or(ServiceError::NotFound)
}

/// Refuses a name another tag of the heap already has, or a tag of the heap's team has. `except` is the tag being
/// renamed.
///
/// The unique index backs this up when two requests race; see [`name_taken_on_duplicate`].
async fn ensure_name_free(
    db: &impl ConnectionTrait,
    heap: &Heap,
    name: &TagName,
    except: Option<TagId>,
) -> Result<(), ServiceError> {
    let existing = store::tags::find_tag_by_name(db, heap.id, name).await?;
    ensure_no_other(existing.as_ref(), name, except)?;
    match store::tags::find_team_tag_by_name(db, heap.team_id, name).await? {
        Some(team_tag) => Err(ServiceError::TeamTagNameTaken {
            name: team_tag.name.as_str().to_owned(),
        }),
        None => Ok(()),
    }
}

/// Refuses a name another team tag has. `except` is the tag being renamed. Heap tags with the name are not a reason to
/// refuse: the write merges them.
async fn ensure_team_tag_name_free(
    db: &impl ConnectionTrait,
    team_id: TeamId,
    name: &TagName,
    except: Option<TagId>,
) -> Result<(), ServiceError> {
    let existing = store::tags::find_team_tag_by_name(db, team_id, name).await?;
    ensure_no_other(existing.as_ref(), name, except)
}

/// Refuses `name` when `existing`, the tag that has it, is another one than the tag being renamed, `except`.
fn ensure_no_other(existing: Option<&Tag>, name: &TagName, except: Option<TagId>) -> Result<(), ServiceError> {
    if existing.is_some_and(|other| Some(other.id) != except) {
        return Err(ServiceError::TagNameTaken {
            name: name.as_str().to_owned(),
        });
    }
    Ok(())
}

/// A duplicate-key failure on a tag write means another request took the name first.
fn name_taken_on_duplicate(err: StoreError, tag: &Tag) -> ServiceError {
    match err {
        StoreError::Duplicate(_) => ServiceError::TagNameTaken {
            name: tag.name.as_str().to_owned(),
        },
        other => ServiceError::Store(other),
    }
}
