//! What a client may offer on an item, a heap, a team and the rest, as code: the same answer the service enforces.
//! There is one person, so what is refused is only what the state forbids (an archived heap, a closed item, an item an
//! agent's run holds).

use crate::Timestamp;
use crate::heap::Heap;
use crate::item::{Item, Kind, Stage};
use crate::question::QuestionState;
use crate::team::Team;
use crate::turn::{Turn, check_redo};

/// An action a client may offer on an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemAction {
    /// Change the title, description, need, effort, impact, due time or tags.
    Edit,
    /// Move to another heap, of any team the caller may edit items in.
    Move,
    /// Move between non-closed states, or close.
    ChangeState,
    /// Move a closed item back to open.
    Reopen,
    /// Make a note or a reminder a task.
    MakeTask,
    /// Close an open note as become, once items were made from it. Offered on any open note: whether something was
    /// made is the endpoint's check.
    Became,
    /// Add a step to a task.
    AddStep,
    /// Ask a question or make a request on an open item.
    AskQuestion,
    /// Add a comment, on an open or a closed item.
    Comment,
    /// Send an open item that no agent has to an agent.
    SendToAgent,
    /// Take an open item back from the agent that has it.
    TakeBack,
    /// Let the agents try again at an item whose turn is stuck.
    Retry,
    /// Ask for changes to an item whose latest turn reached a stable state short of done.
    RedoTurn,
}

/// Whether the reader may ask for changes to `item` in `heap`, whose latest turn is `latest`: the heap is active and [`check_redo`] passes.
fn can_redo_turn(item: &Item, heap: &Heap, latest: Option<&Turn>) -> bool {
    !heap.is_archived() && check_redo(item, latest).is_ok()
}

/// An item's open turn, as the reader sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenTurn {
    /// The turn has made no progress for too long.
    pub stuck: bool,
    /// Someone other than the reader opened it, so the item is the opener's until the turn ends and the reader may
    /// only take it back.
    pub held_by_another: bool,
}

/// Whether `open_turn` is held by someone other than the reader.
fn is_held_by_another(open_turn: Option<OpenTurn>) -> bool {
    open_turn.is_some_and(|turn| turn.held_by_another)
}

/// What the owner can do with `item` in `heap` at `now`, given its `open_turn`. Empty for archived heaps. On an open item
/// held by another, only taking it back.
pub fn allowed_item_actions(item: &Item, heap: &Heap, open_turn: Option<OpenTurn>, now: Timestamp) -> Vec<ItemAction> {
    if heap.is_archived() {
        return Vec::new();
    }
    if !item.is_closed() {
        if is_held_by_another(open_turn) {
            return vec![ItemAction::TakeBack];
        }
        let mut actions = vec![ItemAction::Edit, ItemAction::Move, ItemAction::ChangeState];
        match item.kind {
            Kind::Note => actions.extend([ItemAction::MakeTask, ItemAction::Became]),
            Kind::Reminder => actions.push(ItemAction::MakeTask),
            Kind::Task => actions.push(ItemAction::AddStep),
        }
        actions.push(ItemAction::AskQuestion);
        actions.push(ItemAction::Comment);
        if open_turn.is_some_and(|turn| turn.stuck) {
            actions.push(ItemAction::Retry);
        }
        if open_turn.is_some() {
            actions.push(ItemAction::TakeBack);
        } else if item.kind != Kind::Reminder {
            actions.push(ItemAction::SendToAgent);
        }
        return actions;
    }
    if item.can_reopen(now) {
        return vec![ItemAction::Reopen, ItemAction::Comment];
    }
    vec![ItemAction::Comment]
}

/// The stages that may be set on `item` in `heap` now: none while the heap is archived or another holds the item.
fn allowed_stage_choices(item: &Item, heap: &Heap, open_turn: Option<OpenTurn>) -> Vec<Stage> {
    if heap.is_archived() || is_held_by_another(open_turn) {
        return Vec::new();
    }
    item.stage_choices()
}

/// An action a client may offer on a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepAction {
    /// Change the step's title, context or state.
    Edit,
}

/// What the owner can do with the steps of `item` in `heap`: edit them while the item is open, the heap is active and no
/// one else holds the item. The same for every step of the item.
fn allowed_step_actions(item: &Item, heap: &Heap, open_turn: Option<OpenTurn>) -> Vec<StepAction> {
    if item.is_closed() || !can_edit_heap_content(heap) || is_held_by_another(open_turn) {
        return Vec::new();
    }
    vec![StepAction::Edit]
}

/// What a caller may do with one item: its actions, the stages they may set, and what they may do with its steps.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemAllowance {
    /// See [`allowed_item_actions`], then [`ItemAction::RedoTurn`] when no turn is open and the latest one can be
    /// redone (see [`check_redo`]) by someone who may edit items in an active heap.
    pub actions: Vec<ItemAction>,
    /// The stages they may set now, in table order: none unless they may edit items in an active heap.
    pub stage_choices: Vec<Stage>,
    /// What they may do with each step, the same for all of them: edit while the item is open and the heap active.
    pub step_actions: Vec<StepAction>,
}

/// What the owner may do with `item` in `heap` at `now`, given its `open_turn` and its `latest` turn. `latest` is read only
/// where asking for changes is offered: a list passes `None`, since it would need the latest turn of every row, and so
/// offers no [`ItemAction::RedoTurn`].
pub fn item_allowance(
    item: &Item,
    heap: &Heap,
    open_turn: Option<OpenTurn>,
    latest: Option<&Turn>,
    now: Timestamp,
) -> ItemAllowance {
    let mut actions = allowed_item_actions(item, heap, open_turn, now);
    // Changes can be asked only of an item with no turn open.
    if open_turn.is_none() && can_redo_turn(item, heap, latest) {
        actions.push(ItemAction::RedoTurn);
    }
    ItemAllowance {
        actions,
        stage_choices: allowed_stage_choices(item, heap, open_turn),
        step_actions: allowed_step_actions(item, heap, open_turn),
    }
}

/// An action a client may offer on a question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuestionAction {
    /// Reply to it.
    Reply,
}

/// What the owner can do with a question of `item` in `heap`: reply to it while it is open or answered (an answered one
/// has its reply changed), the item is open, no one else holds it (`held_by_another`) and the heap is active. A
/// question of a closed item reads only until the item is reopened.
pub fn allowed_question_actions(
    item: &Item,
    heap: &Heap,
    state: QuestionState,
    held_by_another: bool,
) -> Vec<QuestionAction> {
    if item.is_closed() || state == QuestionState::Withdrawn || held_by_another || !can_edit_heap_content(heap) {
        return Vec::new();
    }
    vec![QuestionAction::Reply]
}

/// An action a client may offer on a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagAction {
    /// Rename it or change its description.
    Edit,
}

/// An action a client may offer on a heap's tag list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagListAction {
    /// Add a tag.
    Create,
}

/// What the owner can do with any tag of `heap`. Empty for archived heaps.
pub fn allowed_tag_actions(heap: &Heap) -> Vec<TagAction> {
    if !can_edit_heap_content(heap) {
        return Vec::new();
    }
    vec![TagAction::Edit]
}

/// What the owner can do with the tag list of `heap`. Empty for archived heaps.
pub fn allowed_tag_list_actions(heap: &Heap) -> Vec<TagListAction> {
    if !can_edit_heap_content(heap) {
        return Vec::new();
    }
    vec![TagListAction::Create]
}

/// What the owner can do with a team's tag. Team tags are written whatever state the team's heaps are in.
pub fn allowed_team_tag_actions() -> Vec<TagAction> {
    vec![TagAction::Edit]
}

/// What the owner can do with a team's tag list.
pub fn allowed_team_tag_list_actions() -> Vec<TagListAction> {
    vec![TagListAction::Create]
}

/// Tags are edited like items. Nothing in an archived heap changes.
const fn can_edit_heap_content(heap: &Heap) -> bool {
    !heap.is_archived()
}

/// An action a client may offer on a team.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeamAction {
    /// Change the team's name. Not offered on a personal team, which is always shown by its owner's name.
    Rename,
    /// Change the team's slug. Not offered on a personal team.
    ChangeSlug,
    /// Add a heap to the team.
    CreateHeap,
}

/// What can be done with `team`.
pub fn allowed_team_actions(team: &Team) -> Vec<TeamAction> {
    let mut actions = Vec::new();
    if !team.is_personal() {
        actions.extend([TeamAction::Rename, TeamAction::ChangeSlug]);
    }
    actions.push(TeamAction::CreateHeap);
    actions
}

/// An action a client may offer on a heap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeapAction {
    /// Change the heap's name or slug. Not offered while it is archived.
    Rename,
    /// Make the heap read-only.
    Archive,
    /// Make an archived heap writable again.
    Unarchive,
    /// Write the heap's context, which every agent run in the heap reads as its instructions. Not offered while it is
    /// archived.
    EditContext,
    /// Change the heap's links, which every agent run in the heap gets with the context. Not offered while it is
    /// archived.
    EditLinks,
    /// Change the heap's ranking weights. Not offered while it is archived.
    EditWeights,
    /// Set whether agents prepare the items added to the heap. Not offered while it is archived.
    SetAgentsPrepare,
    /// Set the caller's own priority for the heap, archived or not: it is the caller's setting, not the heap's data.
    SetPriority,
    /// Read the heap's own history: created, renamed, archived.
    ViewHistory,
}

/// What the owner can do with `heap`. An archived heap allows only unarchiving, setting the priority and reading its
/// history. The team's root heap can't be renamed or archived.
pub fn allowed_heap_actions(heap: &Heap) -> Vec<HeapAction> {
    if heap.is_archived() {
        return vec![HeapAction::Unarchive, HeapAction::SetPriority, HeapAction::ViewHistory];
    }
    // The root follows the team: renaming the team renames it, and it is never archived.
    let mut actions = if heap.is_root() {
        Vec::new()
    } else {
        vec![HeapAction::Rename, HeapAction::Archive]
    };
    actions.push(HeapAction::EditLinks);
    actions.push(HeapAction::EditContext);
    actions.push(HeapAction::EditWeights);
    actions.push(HeapAction::SetAgentsPrepare);
    actions.push(HeapAction::SetPriority);
    actions.push(HeapAction::ViewHistory);
    actions
}

#[cfg(test)]
mod tests {
    use googletest::prelude::*;
    use uuid::Uuid;

    use super::*;
    use crate::TeamId;
    use crate::UserId;
    use crate::Version;
    use crate::handle::Handle;
    use crate::text::Name;
    use crate::validation::Field;

    fn team(personal_user: Option<UserId>) -> Team {
        Team {
            id: TeamId::from_uuid(Uuid::from_u128(1)),
            slug: Handle::parse("ops", Field::Slug).expect("valid"),
            name: Name::parse("Ops").expect("valid"),
            personal_user,
            created_at: Timestamp::EPOCH,
            version: Version::INITIAL,
        }
    }

    fn heap(archived: bool) -> Heap {
        Heap {
            id: crate::HeapId::from_uuid(Uuid::from_u128(2)),
            team_id: TeamId::from_uuid(Uuid::from_u128(1)),
            slug: Handle::parse("ops", Field::Slug).expect("valid"),
            name: Name::parse("Ops").expect("valid"),
            policy: crate::heap::HeapPolicy::default(),
            context: None,
            links: Vec::new(),
            tag_order: Vec::new(),
            agents_prepare: false,
            origin_id: None,
            archived_at: archived.then_some(Timestamp::EPOCH),
            parent_id: Some(crate::HeapId::from_uuid(Uuid::from_u128(9))),
            archived_with_id: None,
            version: Version::INITIAL,
        }
    }

    fn root_heap() -> Heap {
        Heap {
            parent_id: None,
            ..heap(false)
        }
    }

    #[gtest]
    fn weights_the_context_and_links_are_edited_on_an_active_heap_only() {
        expect_that!(
            allowed_heap_actions(&heap(false)),
            elements_are![
                eq(&HeapAction::Rename),
                eq(&HeapAction::Archive),
                eq(&HeapAction::EditLinks),
                eq(&HeapAction::EditContext),
                eq(&HeapAction::EditWeights),
                eq(&HeapAction::SetAgentsPrepare),
                eq(&HeapAction::SetPriority),
                eq(&HeapAction::ViewHistory)
            ]
        );
        expect_that!(
            allowed_heap_actions(&heap(true)),
            elements_are![
                eq(&HeapAction::Unarchive),
                eq(&HeapAction::SetPriority),
                eq(&HeapAction::ViewHistory)
            ]
        );
    }

    #[gtest]
    fn the_root_heap_is_neither_renamed_nor_archived() {
        expect_that!(
            allowed_heap_actions(&root_heap()),
            elements_are![
                eq(&HeapAction::EditLinks),
                eq(&HeapAction::EditContext),
                eq(&HeapAction::EditWeights),
                eq(&HeapAction::SetAgentsPrepare),
                eq(&HeapAction::SetPriority),
                eq(&HeapAction::ViewHistory)
            ]
        );
    }

    #[gtest]
    fn the_priority_is_set_on_an_active_or_archived_heap() {
        for archived in [false, true] {
            expect_that!(
                allowed_heap_actions(&heap(archived)),
                contains(eq(&HeapAction::SetPriority))
            );
        }
    }

    #[gtest]
    fn a_shared_team_is_renamed_and_a_personal_one_is_not() {
        expect_that!(
            allowed_team_actions(&team(None)),
            elements_are![
                eq(&TeamAction::Rename),
                eq(&TeamAction::ChangeSlug),
                eq(&TeamAction::CreateHeap)
            ]
        );
        expect_that!(
            allowed_team_actions(&team(Some(UserId::from_uuid(Uuid::from_u128(10))))),
            elements_are![eq(&TeamAction::CreateHeap)]
        );
    }

    /// An open turn the reader opened, or none.
    fn own_turn(open: bool, stuck: bool) -> Option<OpenTurn> {
        open.then_some(OpenTurn {
            stuck,
            held_by_another: false,
        })
    }

    fn item(kind: Kind, closed: bool) -> Item {
        use crate::item::{ItemState, NewItem, Title};
        use std::collections::BTreeSet;

        let fields = NewItem {
            kind: Kind::Note,
            title: Title::parse("Rotate the certs").expect("valid"),
            description: None,
            need: crate::item::Need::Expected,
            effort: None,
            impact: None,
            due: None,
            arrives_at: None,
            tags: BTreeSet::new(),
            origin: None,
            blocked_by: None,
        };
        let mut item = Item::new(
            crate::ItemId::from_uuid(Uuid::from_u128(3)),
            crate::HeapId::from_uuid(Uuid::from_u128(2)),
            crate::handle::ItemKey::parse("k3x9a").expect("valid"),
            fields,
            UserId::from_uuid(Uuid::from_u128(10)),
            Timestamp::EPOCH,
        );
        item.kind = kind;
        if closed {
            item.state = ItemState::Done {
                closed_at: Timestamp::EPOCH,
                closed_by: None,
            };
        }
        item
    }

    #[gtest]
    fn a_reminder_can_be_made_a_task_but_not_sent_to_an_agent_or_given_steps() {
        let now = Timestamp::EPOCH;
        let allowed = allowed_item_actions(&item(Kind::Reminder, false), &heap(false), None, now);

        expect_that!(allowed.contains(&ItemAction::MakeTask), eq(true));
        expect_that!(allowed.contains(&ItemAction::SendToAgent), eq(false));
        expect_that!(allowed.contains(&ItemAction::AddStep), eq(false));
        expect_that!(allowed.contains(&ItemAction::Edit), eq(true));
    }

    #[gtest]
    fn an_open_item_can_be_moved_by_someone_who_can_edit_in_an_active_heap() {
        let now = Timestamp::EPOCH;
        let has_move =
            |item: &Item, heap: &Heap| allowed_item_actions(item, heap, None, now).contains(&ItemAction::Move);

        expect_that!(has_move(&item(Kind::Note, false), &heap(false)), eq(true));
        expect_that!(has_move(&item(Kind::Task, false), &heap(false)), eq(true));
        expect_that!(has_move(&item(Kind::Note, true), &heap(false)), eq(false));
        expect_that!(has_move(&item(Kind::Note, false), &heap(true)), eq(false));
    }

    #[gtest]
    fn only_an_open_note_can_be_made_a_task_by_someone_who_can_edit() {
        let now = Timestamp::EPOCH;
        let has_make_task =
            |item: &Item, heap: &Heap| allowed_item_actions(item, heap, None, now).contains(&ItemAction::MakeTask);

        expect_that!(has_make_task(&item(Kind::Note, false), &heap(false)), eq(true));
        expect_that!(has_make_task(&item(Kind::Task, false), &heap(false)), eq(false));
        expect_that!(has_make_task(&item(Kind::Note, true), &heap(false)), eq(false));
        expect_that!(has_make_task(&item(Kind::Note, false), &heap(true)), eq(false));
    }

    #[gtest]
    fn steps_are_added_to_an_open_task_and_edited_while_the_item_is_open() {
        let now = Timestamp::EPOCH;
        let has_add_step =
            |item: &Item, heap: &Heap| allowed_item_actions(item, heap, None, now).contains(&ItemAction::AddStep);

        expect_that!(has_add_step(&item(Kind::Task, false), &heap(false)), eq(true));
        expect_that!(has_add_step(&item(Kind::Note, false), &heap(false)), eq(false));
        expect_that!(has_add_step(&item(Kind::Task, true), &heap(false)), eq(false));
        expect_that!(has_add_step(&item(Kind::Task, false), &heap(true)), eq(false));

        expect_that!(
            allowed_step_actions(&item(Kind::Task, false), &heap(false), None),
            elements_are![eq(&StepAction::Edit)]
        );
        expect_that!(
            allowed_step_actions(&item(Kind::Task, true), &heap(false), None),
            is_empty()
        );
        expect_that!(
            allowed_step_actions(&item(Kind::Task, false), &heap(true), None),
            is_empty()
        );
    }

    #[gtest]
    fn an_open_item_is_sent_without_a_turn_and_taken_back_with_one() {
        let now = Timestamp::EPOCH;
        let actions = |item: &Item, heap: &Heap, has_turn: bool| {
            let actions = allowed_item_actions(item, heap, own_turn(has_turn, false), now);
            (
                actions.contains(&ItemAction::SendToAgent),
                actions.contains(&ItemAction::TakeBack),
            )
        };

        expect_that!(
            actions(&item(Kind::Note, false), &heap(false), false),
            eq((true, false))
        );
        expect_that!(actions(&item(Kind::Task, false), &heap(false), true), eq((false, true)));
        expect_that!(
            actions(&item(Kind::Task, true), &heap(false), false),
            eq((false, false))
        );
        expect_that!(actions(&item(Kind::Task, true), &heap(false), true), eq((false, false)));
        expect_that!(
            actions(&item(Kind::Task, false), &heap(true), false),
            eq((false, false))
        );
        expect_that!(actions(&item(Kind::Task, false), &heap(true), true), eq((false, false)));
    }

    #[gtest]
    fn a_blocked_item_is_offered_to_an_agent() {
        use crate::item::ItemState;
        let now = Timestamp::EPOCH;
        let mut task = item(Kind::Task, false);
        let sendable = |item: &Item, has_turn: bool| {
            let actions = allowed_item_actions(item, &heap(false), own_turn(has_turn, false), now);
            (
                actions.contains(&ItemAction::SendToAgent),
                actions.contains(&ItemAction::TakeBack),
            )
        };

        expect_that!(sendable(&task, false), eq((true, false)));
        task.state = ItemState::Blocked { by: None, reason: None };
        expect_that!(sendable(&task, false), eq((true, false)));
    }

    #[gtest]
    fn retry_is_offered_on_a_stuck_turn_and_not_in_an_archived_heap() {
        let now = Timestamp::EPOCH;
        let task = item(Kind::Task, false);

        let stuck = allowed_item_actions(&task, &heap(false), own_turn(true, true), now);
        expect_that!(stuck, contains(eq(&ItemAction::Retry)));
        expect_that!(stuck, contains(eq(&ItemAction::TakeBack)));

        let running = allowed_item_actions(&task, &heap(false), own_turn(true, false), now);
        expect_that!(running, not(contains(eq(&ItemAction::Retry))));
        let archived = allowed_item_actions(&task, &heap(true), own_turn(true, true), now);
        expect_that!(archived, is_empty());
    }

    #[gtest]
    fn agents_prepare_is_set_on_an_active_heap_only() {
        expect_that!(
            allowed_heap_actions(&heap(false)),
            contains(eq(&HeapAction::SetAgentsPrepare))
        );
        expect_that!(
            allowed_heap_actions(&heap(true)),
            not(contains(eq(&HeapAction::SetAgentsPrepare)))
        );
    }

    #[gtest]
    fn a_question_is_asked_on_an_open_item_and_replied_to_while_open() {
        let now = Timestamp::EPOCH;
        let can_ask =
            |item: &Item, heap: &Heap| allowed_item_actions(item, heap, None, now).contains(&ItemAction::AskQuestion);

        expect_that!(can_ask(&item(Kind::Note, false), &heap(false)), eq(true));
        expect_that!(can_ask(&item(Kind::Task, false), &heap(false)), eq(true));
        expect_that!(can_ask(&item(Kind::Task, true), &heap(false)), eq(false));
        expect_that!(can_ask(&item(Kind::Task, false), &heap(true)), eq(false));

        let reply = |item: &Item, heap: &Heap, state| allowed_question_actions(item, heap, state, false);
        expect_that!(
            reply(&item(Kind::Task, false), &heap(false), QuestionState::Open),
            elements_are![eq(&QuestionAction::Reply)]
        );
        expect_that!(
            reply(&item(Kind::Task, false), &heap(false), QuestionState::Answered),
            elements_are![eq(&QuestionAction::Reply)]
        );
        expect_that!(
            reply(&item(Kind::Task, false), &heap(false), QuestionState::Withdrawn),
            is_empty()
        );
        expect_that!(
            reply(&item(Kind::Task, true), &heap(false), QuestionState::Open),
            is_empty()
        );
        expect_that!(
            reply(&item(Kind::Task, true), &heap(false), QuestionState::Answered),
            is_empty()
        );
        expect_that!(
            reply(&item(Kind::Task, false), &heap(true), QuestionState::Open),
            is_empty()
        );
    }

    #[gtest]
    fn a_comment_is_added_on_open_and_closed_items_but_not_in_an_archived_heap() {
        let now = Timestamp::EPOCH;
        let actions = |item: &Item, heap: &Heap| allowed_item_actions(item, heap, None, now);

        expect_that!(
            actions(&item(Kind::Note, false), &heap(false)),
            contains(eq(&ItemAction::Comment))
        );
        expect_that!(
            actions(&item(Kind::Task, false), &heap(false)),
            contains(eq(&ItemAction::Comment))
        );
        expect_that!(
            actions(&item(Kind::Reminder, false), &heap(false)),
            contains(eq(&ItemAction::Comment))
        );
        expect_that!(
            actions(&item(Kind::Task, true), &heap(false)),
            elements_are![eq(&ItemAction::Reopen), eq(&ItemAction::Comment)]
        );
        let long_closed = allowed_item_actions(
            &item(Kind::Task, true),
            &heap(false),
            None,
            Timestamp::EPOCH
                .checked_add(crate::time::Duration::from_days(30))
                .expect("in range"),
        );
        expect_that!(long_closed, elements_are![eq(&ItemAction::Comment)]);
        expect_that!(actions(&item(Kind::Task, false), &heap(true)), is_empty());
        expect_that!(actions(&item(Kind::Task, true), &heap(true)), is_empty());
    }

    #[gtest]
    fn changes_are_offered_last_and_only_on_a_reached_turn_with_none_open() {
        use crate::turn::{Reach, TurnSource, goal_for};

        let now = Timestamp::EPOCH;
        let note = item(Kind::Note, false);
        let user = UserId::from_uuid(Uuid::from_u128(10));
        let reached = Turn::open(
            crate::TurnId::from_uuid(Uuid::from_u128(40)),
            &note,
            Reach::AllTheWay,
            goal_for(&note),
            None,
            TurnSource::Prepare,
            user,
            now,
        )
        .reached(user, now);
        let actions = |item: &Item, heap: &Heap, has_open_turn: bool, latest: Option<&Turn>| {
            item_allowance(item, heap, own_turn(has_open_turn, false), latest, now).actions
        };

        expect_that!(
            actions(&note, &heap(false), false, Some(&reached)).last(),
            some(eq(&ItemAction::RedoTurn))
        );
        expect_that!(
            actions(&note, &heap(false), false, None),
            not(contains(eq(&ItemAction::RedoTurn)))
        );
        expect_that!(
            actions(&note, &heap(false), true, Some(&reached)),
            not(contains(eq(&ItemAction::RedoTurn)))
        );
        expect_that!(actions(&note, &heap(true), false, Some(&reached)), is_empty());
        expect_that!(
            actions(&item(Kind::Note, true), &heap(false), false, Some(&reached)),
            not(contains(eq(&ItemAction::RedoTurn)))
        );
    }

    #[gtest]
    fn stage_choices_are_offered_on_an_open_item_in_an_active_heap() {
        let note = item(Kind::Note, false);

        expect_that!(
            allowed_stage_choices(&note, &heap(false), None),
            elements_are![eq(&Stage::AsWritten), eq(&Stage::WithContext)]
        );
        expect_that!(allowed_stage_choices(&note, &heap(true), None), is_empty());
        expect_that!(
            allowed_stage_choices(&item(Kind::Task, true), &heap(false), None),
            is_empty()
        );
    }

    fn held_by_another(stuck: bool) -> Option<OpenTurn> {
        Some(OpenTurn {
            stuck,
            held_by_another: true,
        })
    }

    #[gtest]
    fn an_open_item_held_by_another_offers_only_taking_it_back_even_when_stuck() {
        let now = Timestamp::EPOCH;
        let task = item(Kind::Task, false);

        for stuck in [false, true] {
            let actions = item_allowance(&task, &heap(false), held_by_another(stuck), None, now);

            expect_that!(actions.actions, elements_are![eq(&ItemAction::TakeBack)]);
            expect_that!(actions.stage_choices, is_empty());
            expect_that!(actions.step_actions, is_empty());
        }
    }

    #[gtest]
    fn an_item_the_reader_holds_keeps_its_actions_with_taking_it_back() {
        let now = Timestamp::EPOCH;
        let actions = allowed_item_actions(&item(Kind::Task, false), &heap(false), own_turn(true, false), now);

        expect_that!(actions, contains(eq(&ItemAction::Edit)));
        expect_that!(actions, contains(eq(&ItemAction::TakeBack)));
    }

    #[gtest]
    fn a_question_of_an_item_held_by_another_offers_no_reply() {
        let actions = allowed_question_actions(&item(Kind::Task, false), &heap(false), QuestionState::Open, true);

        expect_that!(actions, is_empty());
    }
}
