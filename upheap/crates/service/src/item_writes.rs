//! What the writes to an item share: how they begin, the rows they add with their audit entries, and how they end.

use domain::audit::AuditAction;
use domain::heap::Heap;
use domain::item::{Item, Stage};
use domain::question::{Question, QuestionState};
use domain::run::{RunError, RunForbidden};
use domain::step::{Step, StepState};
use domain::turn::{TakeBackWhy, Turn};
use domain::{HeapId, ItemId, Timestamp, TurnId};
use store::{ConnectionTrait, DatabaseTransaction};

use crate::access::{authorize_heap_write, read_item};
use crate::agent_heaps::holder_takes_work_from;
use crate::audit::{describe_new_step, describe_new_turn, describe_withdrawal, diff_items};
use crate::items::{ItemView, read_item_view};
use crate::{Principal, ServiceError, Services, commit};

impl Services {
    /// Begins a write to an item: its transaction, the item, and its heap, which the caller may write to.
    pub(crate) async fn begin_item_write(
        &self,
        principal: Principal,
        item_id: ItemId,
    ) -> Result<(DatabaseTransaction, Item, Heap), ServiceError> {
        let txn = self.begin().await?;
        let item = read_item(&txn, item_id).await?;
        let heap = authorize_heap_write(&txn, principal, item.heap_id).await?;
        Ok((txn, item, heap))
    }

    /// [`Self::begin_item_write`] for a write a run may make, which hears that it is over when the heap is archived.
    pub(crate) async fn begin_item_write_in_run(
        &self,
        principal: Principal,
        item_id: ItemId,
    ) -> Result<(DatabaseTransaction, Item, Heap), ServiceError> {
        let txn = self.begin().await?;
        let item = read_item(&txn, item_id).await?;
        let heap = authorize_heap_write_in_run(&txn, principal, item.heap_id).await?;
        Ok((txn, item, heap))
    }

    /// Writes `after`, the new form of `before`, with its `item_updated` entry, if `before` is still the stored version.
    pub(crate) async fn write_item(
        &self,
        txn: &impl ConnectionTrait,
        heap: &Heap,
        principal: Principal,
        before: &Item,
        after: &Item,
        now: Timestamp,
    ) -> Result<Item, ServiceError> {
        let saved = store::items::update_item(txn, after, before.version, now)
            .await?
            .ok_or(ServiceError::written_since(before.version))?;
        let diff = diff_items(before, &saved);
        self.record_item(txn, heap, principal, AuditAction::ItemUpdated, saved.id, diff, now)
            .await?;
        Ok(saved)
    }

    /// Adds `step`, new on its item, with its `step_added` entry.
    pub(crate) async fn insert_step(
        &self,
        txn: &impl ConnectionTrait,
        heap: &Heap,
        principal: Principal,
        step: &Step,
        now: Timestamp,
    ) -> Result<(), ServiceError> {
        store::steps::insert_step(txn, step).await?;
        let diff = describe_new_step(step);
        self.record_item(txn, heap, principal, AuditAction::StepAdded, step.item_id, diff, now)
            .await
    }

    /// Opens `turn` on its item, with its `turn_opened` entry.
    pub(crate) async fn insert_turn(
        &self,
        txn: &impl ConnectionTrait,
        heap: &Heap,
        principal: Principal,
        turn: &Turn,
        now: Timestamp,
    ) -> Result<(), ServiceError> {
        store::turns::insert_turn(txn, turn).await?;
        let diff = describe_new_turn(turn);
        self.record_item(txn, heap, principal, AuditAction::TurnOpened, turn.item_id, diff, now)
            .await
    }

    /// Opens and returns the turn that follows `turn`, which has just reached its goal on `item`, when it was sent all
    /// the way. Only where the holder's agent takes work.
    pub(crate) async fn open_next_turn(
        &self,
        txn: &impl ConnectionTrait,
        heap: &Heap,
        principal: Principal,
        turn: &Turn,
        item: &Item,
        now: Timestamp,
    ) -> Result<Option<Turn>, ServiceError> {
        if !holder_takes_work_from(txn, turn.opened_by, heap.id).await? {
            return Ok(None);
        }
        let next = turn.follow_on(TurnId::from_uuid(self.new_id(now)), item, now);
        if let Some(next) = &next {
            self.insert_turn(txn, heap, principal, next, now).await?;
        }
        Ok(next)
    }

    /// Withdraws the open `question`, with its `question_withdrawn` entry.
    pub(crate) async fn withdraw_question(
        &self,
        txn: &impl ConnectionTrait,
        heap: &Heap,
        principal: Principal,
        question: &Question,
        why: TakeBackWhy,
        now: Timestamp,
    ) -> Result<(), ServiceError> {
        let withdrawn = question.withdraw(principal.user_id, now);
        store::questions::update_question(txn, &withdrawn, question.version)
            .await?
            .ok_or(ServiceError::written_since(question.version))?;
        let diff = describe_withdrawal(question, why);
        self.record_item(
            txn,
            heap,
            principal,
            AuditAction::QuestionWithdrawn,
            question.item_id,
            diff,
            now,
        )
        .await
    }
}

/// Ends a write to `item`: saves it, and returns the item as the caller sees it, read in the write's transaction.
pub(crate) async fn commit_item_view(
    txn: DatabaseTransaction,
    heap: &Heap,
    principal: Principal,
    item: Item,
    now: Timestamp,
) -> Result<ItemView, ServiceError> {
    let view = read_item_view(&txn, heap, principal, item, now).await?;
    commit(txn).await?;
    Ok(view)
}

/// `item` moved to the stage `after`, written when it isn't there already.
pub(crate) async fn move_to_stage(
    txn: &impl ConnectionTrait,
    item: Item,
    after: Stage,
    now: Timestamp,
) -> Result<Item, ServiceError> {
    if item.stage == after {
        return Ok(item);
    }
    let expected = item.version;
    store::items::update_item(txn, &Item { stage: after, ..item }, expected, now)
        .await?
        .ok_or(ServiceError::written_since(expected))
}

/// How many questions of the item are open.
pub(crate) async fn count_open_questions(db: &impl ConnectionTrait, item_id: ItemId) -> Result<usize, ServiceError> {
    let questions = store::questions::list_questions(db, item_id).await?;
    Ok(questions
        .iter()
        .filter(|question| question.state() == QuestionState::Open)
        .count())
}

/// How many steps the item has, those dropped left out.
pub(crate) async fn count_live_steps(db: &impl ConnectionTrait, item_id: ItemId) -> Result<usize, ServiceError> {
    let steps = store::steps::list_steps(db, item_id).await?;
    Ok(steps.iter().filter(|step| step.state != StepState::Dropped).count())
}

/// [`authorize_heap_write`] for a write a run may make. When the heap of the run's own item was archived, its turn was
/// taken back, so the run is over. Another archived heap is just archived.
pub(crate) async fn authorize_heap_write_in_run(
    db: &impl ConnectionTrait,
    principal: Principal,
    heap_id: HeapId,
) -> Result<Heap, ServiceError> {
    let error = match authorize_heap_write(db, principal, heap_id).await {
        Err(error @ ServiceError::HeapArchived { .. }) => error,
        other => return other,
    };
    if let Some(run_id) = principal.run
        && let Some(run) = store::runs::find_run(db, run_id).await?
        && read_item(db, run.item_id).await?.heap_id == heap_id
    {
        return Err(RunError::Over.into());
    }
    Err(error)
}

/// Refuses a write that is the person's alone when it is made in a run.
pub(crate) fn refuse_run(principal: Principal) -> Result<(), ServiceError> {
    if principal.run.is_some() {
        return Err(RunError::Forbidden(RunForbidden::Person).into());
    }
    Ok(())
}

/// Commits `txn` when the request is made in a run, so what the run's check wrote (that it was heard) is kept by a
/// write that changed nothing. Other requests that change nothing leave their transaction to roll back.
pub(crate) async fn commit_if_in_run(
    txn: store::DatabaseTransaction,
    principal: Principal,
) -> Result<(), ServiceError> {
    if principal.run.is_some() {
        commit(txn).await?;
    }
    Ok(())
}
