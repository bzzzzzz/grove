//! What agents suggest to change in a heap's context and links: made in a run or its review, and accepted, edited or
//! dismissed by the person. It holds up neither the run nor its item, and nothing in the heap changes before they accept.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use domain::audit::{AuditAction, AuditField};
use domain::heap::{Heap, HeapLink};
use domain::run::{Run, RunError, RunForbidden};
use domain::suggestion::{
    Applied, HeapMaterial, HeapSuggestion, SuggestedContext, SuggestedLink, SuggestionEnded, SuggestionOutcome,
    SuggestionReason, diff_lines,
};
use domain::team::Team;
use domain::text::Context;
use domain::text_diff::DiffPiece;
use domain::{HeapId, SuggestionId, Version};
use serde_json::json;
use store::ConnectionTrait;

use crate::access::{authorize_heap, authorize_heap_write, read_item, read_team};
use crate::auth::sha256_hex;
use crate::error::check_version;
use crate::heaps::diff_material;
use crate::item_writes::authorize_heap_write_in_run;
use crate::items::{ItemOrigin, find_viewable_item};
use crate::teams::HeapView;
use crate::work::find_own_run;
use crate::{Principal, ServiceError, Services, commit};

/// How many of the suggestions dismissed last a heap's list has, for a later run that would make one again.
const DISMISSED_SHOWN: u64 = 5;

/// How long one comparison of two contexts may take. One that is cut short is coarser, and still right.
const DIFF_DEADLINE: Duration = Duration::from_millis(20);

/// A change to suggest.
#[derive(Debug)]
pub struct NewSuggestion {
    /// The whole new context; `None` leaves it.
    pub context: Option<Context>,
    /// Links to add, or to give a new address to by their name.
    pub links: Vec<HeapLink>,
    pub why: SuggestionReason,
}

/// A suggestion that waits for the person, as it applies to the heap now.
#[derive(Debug)]
pub struct SuggestionView {
    pub suggestion: HeapSuggestion,
    pub heap: Heap,
    pub team: Team,
    /// The item whose run suggests it, unless the caller may not see it.
    pub item: Option<ItemOrigin>,
    pub applied: Applied,
    /// The context line by line: as it is now against as it would be, or with a conflict what the run changed in the
    /// context it saw. Empty when the context stays.
    pub lines: Vec<DiffPiece>,
}

/// A heap's suggestions.
#[derive(Debug)]
pub struct HeapSuggestions {
    /// Those that wait for the person, oldest first.
    pub open: Vec<SuggestionView>,
    /// The last ones dismissed, newest first.
    pub dismissed: Vec<HeapSuggestion>,
}

impl Services {
    /// Suggests `new` for the heap, in the run or the review the caller is in. It takes the place of the one that the
    /// same run or review made for the heap and that still waits.
    ///
    /// Fails with [`RunError::NotInRun`] outside both, with [`RunForbidden::SuggestElsewhere`] for a heap that is neither
    /// the item's nor above it, and with [`ServiceError::NothingSuggested`] when the heap is so already.
    pub async fn suggest_heap_change(
        &self,
        principal: Principal,
        heap_id: HeapId,
        new: NewSuggestion,
    ) -> Result<SuggestionView, ServiceError> {
        let txn = self.begin().await?;
        let heap = authorize_heap_write_in_run(&txn, principal, heap_id).await?;
        let now = self.now();
        let run = self.check_run_suggest(&txn, principal, now).await?;
        let team_heaps = store::heaps::list_heaps_for_teams(&txn, &[heap.team_id]).await?;
        let item = read_item(&txn, run.item_id).await?;
        if !is_or_is_above(heap_id, item.heap_id, &team_heaps) {
            return Err(RunError::Forbidden(RunForbidden::SuggestElsewhere).into());
        }
        let context = match new.context.filter(|text| Some(text) != heap.context.as_ref()) {
            Some(text) => Some(SuggestedContext {
                base: self.context_seen_by(&txn, &heap, &run).await?,
                text,
            }),
            None => None,
        };
        let links: Vec<SuggestedLink> = new
            .links
            .into_iter()
            .filter(|link| !heap.links.contains(link))
            .map(|link| SuggestedLink {
                was: heap
                    .links
                    .iter()
                    .find(|held| held.name() == link.name())
                    .map(|held| held.url().to_owned()),
                link,
            })
            .collect();
        if context.is_none() && links.is_empty() {
            return Err(ServiceError::NothingSuggested);
        }
        let suggestion = HeapSuggestion {
            id: SuggestionId::from_uuid(self.new_id(now)),
            heap_id,
            run_id: run.id,
            in_review: principal.run.is_none(),
            created_by: principal.user_id,
            created_at: now,
            why: new.why,
            context,
            links,
            ended: None,
        };
        store::suggestions::put_suggestion(&txn, &suggestion).await?;
        let diff = json!({ AuditField::Reason.code(): suggestion.why.as_str() });
        self.record_heap(&txn, principal, &heap, AuditAction::HeapChangeSuggested, diff, now)
            .await?;
        let view = build_view(&txn, principal, suggestion, &heap).await?;
        commit(txn).await?;
        tracing::info!(%heap_id, run_id = %run.id, user_id = %principal.user_id, "heap change suggested");
        Ok(view)
    }

    /// The heap's suggestions that wait, and the last ones dismissed.
    pub async fn list_heap_suggestions(
        &self,
        principal: Principal,
        heap_id: HeapId,
    ) -> Result<HeapSuggestions, ServiceError> {
        let heap = authorize_heap(&self.db, principal, heap_id).await?;
        Ok(HeapSuggestions {
            open: self.open_suggestions(principal, std::slice::from_ref(&heap)).await?,
            dismissed: store::suggestions::list_dismissed_suggestions(&self.db, heap_id, DISMISSED_SHOWN).await?,
        })
    }

    /// The suggestions for any of `heaps`, which the caller may view, that wait for the person, oldest first.
    pub(crate) async fn open_suggestions(
        &self,
        principal: Principal,
        heaps: &[Heap],
    ) -> Result<Vec<SuggestionView>, ServiceError> {
        let by_id: HashMap<HeapId, &Heap> = heaps.iter().map(|heap| (heap.id, heap)).collect();
        let ids: Vec<HeapId> = heaps.iter().map(|heap| heap.id).collect();
        let mut views = Vec::new();
        for suggestion in store::suggestions::list_open_suggestions(&self.db, &ids).await? {
            if let Some(heap) = by_id.get(&suggestion.heap_id) {
                views.push(build_view(&self.db, principal, suggestion, heap).await?);
            }
        }
        Ok(views)
    }

    /// Makes the suggested change, merged with what the heap has become since, or `edited`, what the person made of it
    /// looking at the heap's version given with it.
    ///
    /// Fails with [`ServiceError::SuggestionEnded`] for one that was answered, and without `edited` with
    /// [`ServiceError::SuggestionConflict`] when the same part of the heap has changed since.
    pub async fn accept_suggestion(
        &self,
        principal: Principal,
        heap_id: HeapId,
        id: SuggestionId,
        edited: Option<(HeapMaterial, Version)>,
    ) -> Result<HeapView, ServiceError> {
        let txn = self.begin().await?;
        let heap = authorize_heap_write(&txn, principal, heap_id).await?;
        let suggestion = find_open(&txn, heap_id, id).await?;
        let to = match edited {
            Some((to, expected)) => {
                check_version(heap.version, expected)?;
                to
            }
            None => {
                let applied = suggestion.apply(&material(&heap), Some(Instant::now() + DIFF_DEADLINE));
                if applied.conflict {
                    return Err(ServiceError::SuggestionConflict);
                }
                applied.to
            }
        };
        let now = self.now();
        let ended = SuggestionEnded {
            at: now,
            outcome: SuggestionOutcome::Accepted,
            because: None,
        };
        end(&txn, id, &ended).await?;
        let diff = diff_material(&heap, &to);
        if !diff.is_empty() {
            let changed = Heap {
                context: to.context,
                links: to.links,
                ..heap.clone()
            };
            let action = AuditAction::HeapContextUpdated;
            self.write_heap(&txn, principal, &changed, heap.version, action, diff.into(), now)
                .await?;
        }
        commit(txn).await?;
        tracing::info!(%heap_id, suggestion_id = %id, user_id = %principal.user_id, "heap suggestion accepted");
        self.load_heap(principal, heap_id).await
    }

    /// Turns the suggestion down, and keeps why for the runs to come.
    ///
    /// Fails with [`ServiceError::SuggestionEnded`] for one that was answered.
    pub async fn dismiss_suggestion(
        &self,
        principal: Principal,
        heap_id: HeapId,
        id: SuggestionId,
        because: Option<SuggestionReason>,
    ) -> Result<(), ServiceError> {
        let txn = self.begin().await?;
        let heap = authorize_heap_write(&txn, principal, heap_id).await?;
        find_open(&txn, heap_id, id).await?;
        let now = self.now();
        let diff = json!({ AuditField::Reason.code(): because.as_ref().map(SuggestionReason::as_str) });
        let ended = SuggestionEnded {
            at: now,
            outcome: SuggestionOutcome::Dismissed,
            because,
        };
        end(&txn, id, &ended).await?;
        let action = AuditAction::HeapSuggestionDismissed;
        self.record_heap(&txn, principal, &heap, action, diff, now).await?;
        commit(txn).await?;
        tracing::info!(%heap_id, suggestion_id = %id, user_id = %principal.user_id, "heap suggestion dismissed");
        Ok(())
    }

    /// The run that the caller suggests in, live, or ended with its review going on.
    async fn check_run_suggest(
        &self,
        txn: &impl ConnectionTrait,
        principal: Principal,
        now: domain::Timestamp,
    ) -> Result<Run, ServiceError> {
        let run_id = principal.run.or(principal.review).ok_or(RunError::NotInRun)?;
        let (run, _) = find_own_run(txn, principal, run_id).await?;
        if principal.run.is_some() {
            self.ensure_live(txn, &run, now).await?;
            store::runs::touch_run(txn, run.id, now).await?;
        } else {
            run.check_review_grant(now)?;
        }
        Ok(run)
    }

    /// The heap's context as the run was given it when it started: what is there now, or what a change since found
    /// there. `None` when neither is known to be it, as after a change made in the graph's files: the suggestion then
    /// conflicts with the context there is, so nothing the person wrote is taken away unseen.
    async fn context_seen_by(
        &self,
        db: &impl ConnectionTrait,
        heap: &Heap,
        run: &Run,
    ) -> Result<Option<Context>, ServiceError> {
        let Some(saw) = self.context_hash_of_run(run.id, heap.id) else {
            return Ok(None);
        };
        if hash_context(heap.context.as_ref()) == saw {
            return Ok(heap.context.clone());
        }
        for diff in store::audit::list_heap_context_changes(db, heap.id, run.started_at).await? {
            let Some(before) = diff
                .get(AuditField::Context.code())
                .and_then(|change| change.get("before"))
            else {
                continue;
            };
            let before = Context::parse(before.as_str().unwrap_or_default())?;
            if hash_context(before.as_ref()) == saw {
                return Ok(before);
            }
        }
        Ok(None)
    }
}

fn hash_context(context: Option<&Context>) -> String {
    sha256_hex(context.map_or("", Context::as_str))
}

/// The hashes of the contexts that a run on an item of `heap` is given: the heap's own and those above it.
pub(crate) async fn contexts_above(
    db: &impl ConnectionTrait,
    heap: &Heap,
) -> Result<HashMap<HeapId, String>, ServiceError> {
    let team_heaps = store::heaps::list_heaps_for_teams(db, &[heap.team_id]).await?;
    Ok(team_heaps
        .iter()
        .filter(|one| is_or_is_above(one.id, heap.id, &team_heaps))
        .map(|one| (one.id, hash_context(one.context.as_ref())))
        .collect())
}

/// Whether the heap `id` is `from` or one of the heaps above that.
fn is_or_is_above(id: HeapId, from: HeapId, team_heaps: &[Heap]) -> bool {
    let parents: HashMap<HeapId, Option<HeapId>> = team_heaps.iter().map(|heap| (heap.id, heap.parent_id)).collect();
    let mut seen = HashSet::new();
    let mut at = Some(from);
    while let Some(current) = at.filter(|current| seen.insert(*current)) {
        if current == id {
            return true;
        }
        at = parents.get(&current).copied().flatten();
    }
    false
}

fn material(heap: &Heap) -> HeapMaterial {
    HeapMaterial {
        context: heap.context.clone(),
        links: heap.links.clone(),
    }
}

async fn build_view(
    db: &impl ConnectionTrait,
    principal: Principal,
    suggestion: HeapSuggestion,
    heap: &Heap,
) -> Result<SuggestionView, ServiceError> {
    let deadline = || Some(Instant::now() + DIFF_DEADLINE);
    let applied = suggestion.apply(&material(heap), deadline());
    let text = |context: Option<&Context>| context.map_or("", Context::as_str).to_owned();
    let lines = match &suggestion.context {
        None => Vec::new(),
        Some(suggested) => {
            let before = if applied.conflict {
                &suggested.base
            } else {
                &heap.context
            };
            diff_lines(&text(before.as_ref()), &text(applied.to.context.as_ref()), deadline())
        }
    };
    let item = match store::runs::find_run(db, suggestion.run_id).await? {
        Some(run) => find_viewable_item(db, principal, run.item_id).await?,
        None => None,
    };
    Ok(SuggestionView {
        team: read_team(db, heap.team_id).await?,
        heap: heap.clone(),
        suggestion,
        item,
        applied,
        lines,
    })
}

async fn find_open(
    db: &impl ConnectionTrait,
    heap_id: HeapId,
    id: SuggestionId,
) -> Result<HeapSuggestion, ServiceError> {
    let suggestion = store::suggestions::find_suggestion(db, id)
        .await?
        .filter(|suggestion| suggestion.heap_id == heap_id)
        .ok_or(ServiceError::NotFound)?;
    if suggestion.ended.is_some() {
        return Err(ServiceError::SuggestionEnded);
    }
    Ok(suggestion)
}

async fn end(db: &impl ConnectionTrait, id: SuggestionId, ended: &SuggestionEnded) -> Result<(), ServiceError> {
    if store::suggestions::end_suggestion(db, id, ended).await? {
        Ok(())
    } else {
        Err(ServiceError::SuggestionEnded)
    }
}
