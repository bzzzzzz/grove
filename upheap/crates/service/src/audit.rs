//! Building audit entries and diffs.

use domain::TagId;
use domain::audit::AuditField;
use domain::comment::Comment;
use domain::document::{Document, DocumentComment, DocumentVersion, VersionNumber};
use domain::handle::Handle;
use domain::heap::{Heap, HeapPolicy};
use domain::item::{Due, Item, Kind, Placement, PlacementDirection, Stage};
use domain::question::Question;
use domain::step::Step;
use domain::tag::Tag;
use domain::text::Name;
use domain::turn::{Goal, TakeBackWhy, Turn};
use serde_json::{Map, Value, json};

/// The fields of a newly created item, for its `item_created` entry. The kind and the stage are left out while they
/// are the defaults every new item starts with, so a new item's history doesn't grow two lines.
pub(crate) fn describe_new_item(item: &Item) -> Value {
    let mut fields = item_fields(item);
    if item.kind == Kind::Note {
        fields.remove(AuditField::Kind.code());
    }
    if item.stage == Stage::AsWritten {
        fields.remove(AuditField::Stage.code());
    }
    if let Some(origin) = item.origin_id {
        fields.insert(AuditField::Origin.code().into(), json!(origin.to_string()));
    }
    Value::Object(fields)
}

/// Changed fields between two versions of an item, as `{"field": {"before": …, "after": …}}`.
pub(crate) fn diff_items(before: &Item, after: &Item) -> Value {
    diff_fields(item_fields(before), item_fields(after))
}

/// The changes a move to another heap makes to an item, in the shape of [`diff_items`] with the heap, and the key when
/// it changed. Tags and values the target heap lacks show as removed, and the blocker as cleared.
pub(crate) fn diff_moved(before: &Item, after: &Item) -> Value {
    let Value::Object(mut changes) = diff_items(before, after) else {
        return Value::Null;
    };
    changes.insert(
        AuditField::Heap.code().into(),
        json!({ "before": before.heap_id.to_string(), "after": after.heap_id.to_string() }),
    );
    if before.key != after.key {
        changes.insert(
            AuditField::Key.code().into(),
            json!({ "before": before.key.as_str(), "after": after.key.as_str() }),
        );
    }
    Value::Object(changes)
}

/// The entry in the log of the team an item left for another: the heap it was in, with no target, and the title it had,
/// which that log names it by afterwards (`item_title` is never shown as a change).
pub(crate) fn diff_moved_out(before: &Item) -> Value {
    json!({
        AuditField::Heap.code(): { "before": before.heap_id.to_string(), "after": null },
        AuditField::ItemTitle.code(): before.title.as_str(),
    })
}

/// The entry in the log of the team an item came to from another: the heap it is in, with no source and nothing else,
/// as the key, tags, values and blocker it had are the source team's.
pub(crate) fn diff_moved_in(after: &Item) -> Value {
    json!({ AuditField::Heap.code(): { "before": null, "after": after.heap_id.to_string() } })
}

/// The change a place or a reset makes to an item's placement: which way it was and is placed, or `null` for not
/// placed. Written even when the way doesn't change, since placing again is a change the history shows.
pub(crate) fn diff_placed(before: Option<Placement>, after: Option<Placement>) -> Value {
    let way = |placement: Option<Placement>| {
        placement.map(|placement| match placement.direction() {
            PlacementDirection::Up => "up",
            PlacementDirection::Down => "down",
        })
    };
    json!({ AuditField::Placement.code(): { "before": way(before), "after": way(after) } })
}

/// The changes freeing an item makes when its blocker is closed as done, in the shape of [`diff_items`], with
/// `blocker_done` naming the blocker as the reason.
pub(crate) fn diff_freed(before: &Item, after: &Item, blocker: &Item) -> Value {
    let Value::Object(mut changes) = diff_items(before, after) else {
        return Value::Null;
    };
    changes.insert(AuditField::BlockerDone.code().into(), json!(blocker.id.to_string()));
    Value::Object(changes)
}

/// The fields of a newly added step, for its `step_added` entry. The step is named by its number and title; the
/// context is left out when there is none.
pub(crate) fn describe_new_step(step: &Step) -> Value {
    let mut fields = Map::new();
    fields.insert(AuditField::Step.code().into(), step_name(step));
    if let Some(context) = &step.context {
        fields.insert(AuditField::StepContext.code().into(), json!(context.as_str()));
    }
    Value::Object(fields)
}

/// Changed fields between two versions of a step, in the shape of [`diff_items`], led by the step's name as it is
/// after the change. `places` is the number of the step it followed before and follows after, 0 for first.
pub(crate) fn diff_steps(before: &Step, after: &Step, places: (u32, u32)) -> Value {
    let fields = |step: &Step, place: u32| {
        let mut fields = Map::new();
        fields.insert(AuditField::StepTitle.code().into(), json!(step.title.as_str()));
        fields.insert(
            AuditField::StepContext.code().into(),
            json!(step.context.as_ref().map(|c| c.as_str())),
        );
        fields.insert(AuditField::StepState.code().into(), json!(step.state.code()));
        fields.insert(AuditField::StepPlace.code().into(), json!(place));
        fields
    };
    let Value::Object(mut changes) = diff_fields(fields(before, places.0), fields(after, places.1)) else {
        return Value::Null;
    };
    changes.insert(AuditField::Step.code().into(), step_name(after));
    Value::Object(changes)
}

/// The fields of a newly asked question, for its `question_asked` entry. Details, choices, `many` and the step are
/// left out when there are none.
pub(crate) fn describe_new_question(question: &Question) -> Value {
    let mut fields = Map::new();
    fields.insert(AuditField::Question.code().into(), json!(question.number.get()));
    fields.insert(AuditField::QuestionKind.code().into(), json!(question.kind.code()));
    fields.insert(AuditField::QuestionText.code().into(), json!(question.text.as_str()));
    if let Some(details) = &question.details {
        fields.insert(AuditField::QuestionDetails.code().into(), json!(details.as_str()));
    }
    if !question.choices.is_empty() {
        fields.insert(
            AuditField::QuestionChoices.code().into(),
            json!(question.choices.labels()),
        );
    }
    if question.many {
        fields.insert(AuditField::QuestionMany.code().into(), json!(true));
    }
    if let Some(step) = question.step {
        fields.insert(AuditField::QuestionStep.code().into(), json!(step.get()));
    }
    if let Some(review) = &question.review {
        fields.insert(AuditField::QuestionLink.code().into(), json!(review.link.as_str()));
        fields.insert(AuditField::QuestionPiece.code().into(), json!(review.piece.as_str()));
        fields.insert(AuditField::QuestionRound.code().into(), json!(review.round));
    }
    if let Some(document) = question.document {
        fields.insert(AuditField::Document.code().into(), json!(document.number.get()));
        if let Some(version) = document.version {
            fields.insert(AuditField::DocumentVersion.code().into(), json!(version.get()));
        }
    }
    Value::Object(fields)
}

/// A newly added comment, for its `comment_added` entry: its number and its whole text.
pub(crate) fn describe_new_comment(comment: &Comment) -> Value {
    json!({
        AuditField::Comment.code(): comment.number.get(),
        AuditField::CommentText.code(): comment.body.as_str(),
    })
}

/// A newly published version of a document, for its `document_published` entry: the document's number, the version's
/// number and its title.
pub(crate) fn describe_new_document_version(document: &Document, version: &DocumentVersion) -> Value {
    json!({
        AuditField::Document.code(): document.number.get(),
        AuditField::DocumentVersion.code(): version.number.get(),
        AuditField::Title.code(): version.title.as_str(),
    })
}

/// A newly added comment on a document, for its `document_comment_added` entry: the document's number, the comment's
/// number, the version it was made on, and the block's key, left out for a comment on the whole document.
pub(crate) fn describe_new_document_comment(
    document: &Document,
    comment: &DocumentComment,
    version: VersionNumber,
) -> Value {
    let mut fields = Map::new();
    fields.insert(AuditField::Document.code().into(), json!(document.number.get()));
    fields.insert(AuditField::Comment.code().into(), json!(comment.number.get()));
    fields.insert(AuditField::DocumentVersion.code().into(), json!(version.get()));
    if let Some(block) = &comment.block {
        fields.insert(AuditField::Key.code().into(), json!(block.as_str()));
    }
    Value::Object(fields)
}

/// The labels `question`'s reply picked, joined, and its comment, each `None` when there is none.
fn reply_parts(question: &Question) -> (Option<String>, Option<&str>) {
    let reply = question.reply.as_ref();
    let picked: Vec<&str> = reply
        .map(|reply| {
            reply
                .picked
                .iter()
                .filter_map(|index| question.choices.labels().get(usize::try_from(*index).ok()?))
                .map(String::as_str)
                .collect()
        })
        .unwrap_or_default();
    (
        (!picked.is_empty()).then(|| picked.join(", ")),
        reply
            .and_then(|reply| reply.comment.as_ref())
            .map(|comment| comment.as_str()),
    )
}

/// The reply to a question, for its `question_answered` entry: the labels picked, joined, and the comment, each
/// `null` when there is none.
pub(crate) fn describe_reply(question: &Question) -> Value {
    let (reply, reply_comment) = reply_parts(question);
    json!({
        AuditField::Question.code(): question.number.get(),
        AuditField::QuestionText.code(): question.text.as_str(),
        AuditField::Reply.code(): reply,
        AuditField::ReplyComment.code(): reply_comment,
    })
}

/// A reply changed from `before` to `after`, the same question, for its `reply_changed` entry: the question, and
/// the picks and the comment as before and after, only those that changed.
pub(crate) fn describe_reply_change(before: &Question, after: &Question) -> Value {
    let (picked_before, comment_before) = reply_parts(before);
    let (picked_after, comment_after) = reply_parts(after);
    let mut fields = Map::new();
    fields.insert(AuditField::Question.code().into(), json!(after.number.get()));
    fields.insert(AuditField::QuestionText.code().into(), json!(after.text.as_str()));
    if picked_before != picked_after {
        fields.insert(
            AuditField::Reply.code().into(),
            json!({"before": picked_before, "after": picked_after}),
        );
    }
    if comment_before != comment_after {
        fields.insert(
            AuditField::ReplyComment.code().into(),
            json!({"before": comment_before, "after": comment_after}),
        );
    }
    Value::Object(fields)
}

/// The question withdrawn when its item was closed, or taken back from the agent that asked it, for its
/// `question_withdrawn` entry.
pub(crate) fn describe_withdrawal(question: &Question, why: TakeBackWhy) -> Value {
    json!({
        AuditField::Question.code(): question.number.get(),
        AuditField::QuestionText.code(): question.text.as_str(),
        AuditField::Why.code(): why.code(),
    })
}

/// A turn just opened, for its `turn_opened` entry. The line is `null` when there is none.
pub(crate) fn describe_new_turn(turn: &Turn) -> Value {
    json!({
        AuditField::Reach.code(): turn.reach.code(),
        AuditField::Goal.code(): turn.goal.code(),
        AuditField::Line.code(): turn.line.as_ref().map(domain::turn::TurnLine::as_str),
        AuditField::Source.code(): turn.source.code(),
    })
}

/// A turn just taken back, for its `turn_taken_back` entry.
pub(crate) fn describe_take_back(turn: &Turn, why: TakeBackWhy) -> Value {
    json!({ AuditField::Goal.code(): turn.goal.code(), AuditField::Why.code(): why.code() })
}

/// A turn whose goal a run reached, for its `turn_reached` entry: the goal, and the stage the item moved from and to.
pub(crate) fn describe_reached(goal: Goal, before: Stage, after: Stage) -> Value {
    json!({
        AuditField::Goal.code(): goal.code(),
        AuditField::Stage.code(): { "before": before.code(), "after": after.code() },
    })
}

/// How a turn came to end because its item was at the goal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GoalMetHow {
    /// The person set the item's stage to the goal or past it.
    StageSet,
    /// A claim found the item already there.
    AlreadyMet,
    /// A run's became made the item defined, as a task split from its note.
    Became,
}

impl GoalMetHow {
    /// Stable code used in audit diffs. Never renamed.
    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::StageSet => "stage_set",
            Self::AlreadyMet => "already_met",
            Self::Became => "became",
        }
    }
}

/// A turn that ended because its item was at the goal, for its `turn_reached` entry: the run path's diff, and how.
/// The stage is left out when it didn't change, as for a claim that found the item already there.
pub(crate) fn describe_goal_met(goal: Goal, before: Stage, after: Stage, how: GoalMetHow) -> Value {
    if before == after {
        return json!({ AuditField::Goal.code(): goal.code(), AuditField::How.code(): how.code() });
    }
    json!({
        AuditField::Goal.code(): goal.code(),
        AuditField::Stage.code(): { "before": before.code(), "after": after.code() },
        AuditField::How.code(): how.code(),
    })
}

/// A turn a run handed back, for its `turn_handed_back` entry.
pub(crate) fn describe_hand_back(turn: &Turn, reason: &str) -> Value {
    json!({ AuditField::Goal.code(): turn.goal.code(), AuditField::Reason.code(): reason })
}

/// A turn a run left to watch the pull request `url`, for its `turn_watching` entry.
pub(crate) fn describe_watch(turn: &Turn, url: &str) -> Value {
    json!({ AuditField::Goal.code(): turn.goal.code(), AuditField::Url.code(): url })
}

/// A turn the person sent back for changes, for its `turn_redone` entry: the redone turn's goal, the stage the item
/// moved from and to, and the person's line.
pub(crate) fn describe_redone(turn: &Turn, before: Stage, after: Stage, line: &str) -> Value {
    json!({
        AuditField::Goal.code(): turn.goal.code(),
        AuditField::Stage.code(): { "before": before.code(), "after": after.code() },
        AuditField::Line.code(): line,
    })
}

/// A stuck turn let go again, for its `turn_retried` entry.
pub(crate) fn describe_retry(turn: &Turn) -> Value {
    json!({ AuditField::Goal.code(): turn.goal.code() })
}

fn step_name(step: &Step) -> Value {
    json!({ "number": step.number.get(), "title": step.title.as_str() })
}

/// The fields of a newly created tag, for its `tag_created` entry.
pub(crate) fn describe_new_tag(tag: &Tag) -> Value {
    Value::Object(tag_fields(tag))
}

/// Changed fields between two versions of a tag.
pub(crate) fn diff_tags(before: &Tag, after: &Tag) -> Value {
    diff_fields(tag_fields(before), tag_fields(after))
}

/// Changed weights and tag order between a heap and its new `policy` and `tag_order`, named like the heap's columns.
pub(crate) fn diff_policies(before: &Heap, policy: &HeapPolicy, tag_order: &[TagId]) -> Value {
    diff_fields(
        policy_fields(&before.policy, &before.tag_order),
        policy_fields(policy, tag_order),
    )
}

/// What the entry of a new team or heap says: its slug and name.
pub(crate) fn describe_new_named(slug: &Handle, name: &Name) -> Value {
    json!({ AuditField::Slug.code(): slug.as_str(), AuditField::Name.code(): name.as_str() })
}

/// A team's or heap's new name and slug, each when it is given one, against what it was called.
pub(crate) fn diff_names(before: (&Name, &Handle), name: Option<&Name>, slug: Option<&Handle>) -> Map<String, Value> {
    let mut fields = Map::new();
    if let Some(name) = name {
        fields.insert(AuditField::Name.code().into(), change(before.0.as_str(), name.as_str()));
    }
    if let Some(slug) = slug {
        fields.insert(AuditField::Slug.code().into(), change(before.1.as_str(), slug.as_str()));
    }
    fields
}

/// One changed field.
pub(crate) fn change(before: impl Into<Value>, after: impl Into<Value>) -> Value {
    json!({ "before": before.into(), "after": after.into() })
}

fn diff_fields(before: Map<String, Value>, after: Map<String, Value>) -> Value {
    let changes = after
        .into_iter()
        .filter_map(|(field, new)| {
            let old = before.get(&field).cloned().unwrap_or(Value::Null);
            (old != new).then(|| (field, change(old, new)))
        })
        .collect::<Map<_, _>>();
    Value::Object(changes)
}

fn item_fields(item: &Item) -> Map<String, Value> {
    let due = |due: Option<Due>| due.map(|d| json!({ "at": d.at.as_millis(), "firm": d.firm }));
    let mut fields = Map::new();
    fields.insert(AuditField::Title.code().into(), json!(item.title.as_str()));
    fields.insert(
        AuditField::Description.code().into(),
        json!(item.description.as_ref().map(|d| d.as_str())),
    );
    fields.insert(AuditField::Kind.code().into(), json!(item.kind.code()));
    fields.insert(AuditField::Stage.code().into(), json!(item.stage.code()));
    fields.insert(AuditField::State.code().into(), json!(item.state.kind().code()));
    fields.insert(
        AuditField::BlockedBy.code().into(),
        json!(item.blocked_by().map(|id| id.to_string())),
    );
    fields.insert(
        AuditField::BlockedReason.code().into(),
        json!(item.blocked_reason().map(|reason| reason.as_str())),
    );
    fields.insert(AuditField::Need.code().into(), json!(item.need.code()));
    fields.insert(AuditField::Effort.code().into(), json!(item.effort.map(|s| s.code())));
    fields.insert(AuditField::Impact.code().into(), json!(item.impact.map(|s| s.code())));
    fields.insert(AuditField::Due.code().into(), json!(due(item.due)));
    // Tag IDs rather than names: names change, and the audit entry must still say which tag it was.
    let tags: Vec<String> = item.tags.iter().map(ToString::to_string).collect();
    fields.insert(AuditField::Tags.code().into(), json!(tags));
    fields
}

fn policy_fields(policy: &HeapPolicy, tag_order: &[TagId]) -> Map<String, Value> {
    let mut fields = Map::new();
    fields.insert(AuditField::NeedWeight.code().into(), json!(policy.need_weight.get()));
    fields.insert(AuditField::AgeWeight.code().into(), json!(policy.age_weight.get()));
    fields.insert(
        AuditField::DeadlineWeight.code().into(),
        json!(policy.deadline_weight.get()),
    );
    fields.insert(AuditField::ValueWeight.code().into(), json!(policy.value_weight.get()));
    fields.insert(AuditField::TagsWeight.code().into(), json!(policy.tags_weight.get()));
    fields.insert(
        AuditField::TagOrder.code().into(),
        json!(tag_order.iter().map(ToString::to_string).collect::<Vec<_>>()),
    );
    fields
}

fn tag_fields(tag: &Tag) -> Map<String, Value> {
    let mut fields = Map::new();
    fields.insert(AuditField::Name.code().into(), json!(tag.name.as_str()));
    fields.insert(
        AuditField::Description.code().into(),
        json!(tag.description.as_ref().map(|d| d.as_str())),
    );
    fields.insert(AuditField::Color.code().into(), json!(tag.color.code()));
    fields
}
