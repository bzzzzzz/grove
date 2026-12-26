//! Audit actions, the kinds of entity they are about, and the fields of their diffs, each stored as a stable code.
//! The application only ever inserts audit entries.

use crate::ids::coded_enum;

coded_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum AuditAction {
        UserRegistered = "user_registered",
        UserUpdated = "user_updated",
        TeamCreated = "team_created",
        TeamUpdated = "team_updated",
        HeapCreated = "heap_created",
        HeapUpdated = "heap_updated",
        HeapContextUpdated = "heap_context_updated",
        HeapArchived = "heap_archived",
        HeapUnarchived = "heap_unarchived",
        HeapParentChanged = "heap_parent_changed",
        HeapChangeSuggested = "heap_change_suggested",
        HeapSuggestionDismissed = "heap_suggestion_dismissed",
        HeapPriorityChanged = "heap_priority_changed",
        DefaultHeapChanged = "default_heap_changed",
        ItemOpeningChanged = "item_opening_changed",
        AgentHeapAdded = "agent_heap_added",
        AgentHeapRemoved = "agent_heap_removed",
        AgentRemoved = "agent_removed",
        ItemCreated = "item_created",
        ItemUpdated = "item_updated",
        ItemMoved = "item_moved",
        ItemPlaced = "item_placed",
        StepAdded = "step_added",
        StepUpdated = "step_updated",
        QuestionAsked = "question_asked",
        QuestionAnswered = "question_answered",
        ReplyChanged = "reply_changed",
        QuestionWithdrawn = "question_withdrawn",
        CommentAdded = "comment_added",
        DocumentPublished = "document_published",
        DocumentCommentAdded = "document_comment_added",
        TurnOpened = "turn_opened",
        TurnTakenBack = "turn_taken_back",
        TurnReached = "turn_reached",
        TurnHandedBack = "turn_handed_back",
        TurnWatching = "turn_watching",
        TurnRetried = "turn_retried",
        TurnRedone = "turn_redone",
        TagCreated = "tag_created",
        TagUpdated = "tag_updated",
        TagMerged = "tag_merged",
    }
}

coded_enum! {
    /// The kind of entity an audit entry is about.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum EntityType {
        User = "user",
        Team = "team",
        Heap = "heap",
        Item = "item",
        Tag = "tag",
    }
}

coded_enum! {
    /// A field of an audit entry's diff, with its stored code. The declaration order is the order the audit log
    /// shows fields in.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum AuditField {
        Step = "step",
        StepTitle = "step_title",
        StepContext = "step_context",
        StepState = "step_state",
        StepPlace = "step_place",
        Question = "question",
        QuestionKind = "question_kind",
        QuestionText = "question_text",
        QuestionDetails = "question_details",
        QuestionChoices = "question_choices",
        QuestionMany = "question_many",
        QuestionStep = "question_step",
        Comment = "comment",
        CommentText = "comment_text",
        Document = "document",
        DocumentVersion = "document_version",
        Reply = "reply",
        ReplyComment = "reply_comment",
        Reach = "reach",
        Goal = "goal",
        Line = "line",
        Source = "source",
        Why = "why",
        How = "how",
        Reason = "reason",
        BlockerDone = "blocker_done",
        Title = "title",
        Heap = "heap",
        /// The title an item had when it left a team: how that team's log names it afterwards. Never shown as a change.
        ItemTitle = "item_title",
        Key = "key",
        /// Which way an item is placed in its heap's list, or nothing.
        Placement = "placement",
        Kind = "kind",
        Stage = "stage",
        Name = "name",
        DisplayName = "display_name",
        Description = "description",
        Color = "color",
        Context = "context",
        /// A heap's links, as `"<name> <<url>>"` strings.
        Links = "links",
        State = "state",
        BlockedBy = "blocked_by",
        Origin = "origin",
        BlockedReason = "blocked_reason",
        Need = "need",
        Effort = "effort",
        Impact = "impact",
        Due = "due",
        Tags = "tags",
        NeedWeight = "need_weight",
        AgeWeight = "age_weight",
        DeadlineWeight = "deadline_weight",
        ValueWeight = "value_weight",
        TagsWeight = "tags_weight",
        TagOrder = "tag_order",
        AgentsPrepare = "agents_prepare",
        HeapId = "heap_id",
        Priority = "priority",
        QuestionLink = "question_link",
        QuestionPiece = "question_piece",
        QuestionRound = "question_round",
        Slug = "slug",
        Username = "username",
        ArchivedAt = "archived_at",
        Merged = "merged",
        Url = "url",
        /// The heap a heap sits under, as `{"id", "name"}`.
        Parent = "parent",
        /// On a heap archived or unarchived with another: the heap it came with, as `{"id", "name"}`.
        ArchivedWith = "archived_with",
        /// On an agent's own-heap entries and its removal: the agent's name. Context for the phrase, never a change.
        Agent = "agent",
        /// How a person opens items from a list: `pane` or `full_screen`.
        ItemOpening = "item_opening",
    }
}
