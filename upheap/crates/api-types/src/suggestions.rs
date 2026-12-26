//! Changes to a heap's context and links that agents suggest: making one in a run, and accepting, editing or dismissing it.

use domain::ValidationError;
use domain::heap::{HeapLink, parse_links};
use domain::suggestion::SuggestionReason;
use domain::text::Context;
use domain::text_diff::{DiffPiece, DiffPieceKind};
use domain::validation::Field;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::common::ItemOriginDto;
use crate::heaps::HeapLinkDto;
use crate::waiting::ItemHeapDto;

/// A change to suggest: a new context, links, or both.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = SuggestHeapChangeRequest)]
pub struct SuggestHeapChangeDto {
    /// The heap's whole new context, at most 20,000 characters, trimmed. Leave it out, or blank, to keep the context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    /// Links to add. One with the name of a link that is there gives that a new address.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<HeapLinkDto>,
    /// Why, for the person: 1 to 2,000 characters.
    pub why: String,
}

impl SuggestHeapChangeDto {
    pub fn to_parts(&self) -> Result<(Option<Context>, Vec<HeapLink>, SuggestionReason), ValidationError> {
        let context = self.context.as_deref().map(Context::parse).transpose()?.flatten();
        let why = SuggestionReason::parse(&self.why, Field::Why)?;
        Ok((context, to_links(&self.links)?, why))
    }
}

/// Accepting a suggestion.
#[derive(Debug, Default, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = AcceptSuggestionRequest)]
pub struct AcceptSuggestionDto {
    /// What the heap becomes in place of what is suggested, when you changed that. It needs the heap's `version` in
    /// `If-Match`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited: Option<EditedSuggestionDto>,
}

/// A heap's whole context and links.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = EditedSuggestion)]
pub struct EditedSuggestionDto {
    /// At most 20,000 characters, trimmed; blank or `null` clears it.
    pub context: Option<String>,
    /// The whole list, in order.
    pub links: Vec<HeapLinkDto>,
}

impl EditedSuggestionDto {
    pub fn to_parts(&self) -> Result<(Option<Context>, Vec<HeapLink>), ValidationError> {
        let context = self.context.as_deref().map(Context::parse).transpose()?.flatten();
        Ok((context, to_links(&self.links)?))
    }
}

fn to_links(links: &[HeapLinkDto]) -> Result<Vec<HeapLink>, ValidationError> {
    let pairs: Vec<(&str, &str)> = links
        .iter()
        .map(|link| (link.name.as_str(), link.url.as_str()))
        .collect();
    parse_links(&pairs)
}

/// Turning a suggestion down.
#[derive(Debug, Default, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = DismissSuggestionRequest)]
pub struct DismissSuggestionDto {
    /// Why, for the runs to come: at most 2,000 characters. May be left out or blank.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub because: Option<String>,
}

impl DismissSuggestionDto {
    pub fn to_because(&self) -> Result<Option<SuggestionReason>, ValidationError> {
        self.because
            .as_deref()
            .filter(|because| !because.trim().is_empty())
            .map(|because| SuggestionReason::parse(because, Field::Because))
            .transpose()
    }
}

/// Whether a line stays, or what happens to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = LineChangeKind)]
pub enum LineChangeKindDto {
    Same,
    Added,
    Removed,
    /// A kind this client doesn't know: one the server added later. Only read, never sent, so it isn't in the API's
    /// schema.
    #[serde(other, skip_serializing)]
    Unknown,
}

/// One line of a context.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = LineChange)]
pub struct LineChangeDto {
    pub kind: LineChangeKindDto,
    pub text: String,
}

impl From<DiffPiece> for LineChangeDto {
    fn from(piece: DiffPiece) -> Self {
        Self {
            kind: match piece.kind {
                DiffPieceKind::Same => LineChangeKindDto::Same,
                DiffPieceKind::Added => LineChangeKindDto::Added,
                DiffPieceKind::Removed => LineChangeKindDto::Removed,
            },
            text: piece.text,
        }
    }
}

/// A link that is suggested.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = SuggestedLink)]
pub struct SuggestedLinkDto {
    pub name: String,
    pub url: String,
    /// The address the link of this name had when it was suggested; `null` for a new link.
    pub was: Option<String>,
}

/// A change to a heap that an agent suggests and the person hasn't answered.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = HeapSuggestion)]
pub struct HeapSuggestionDto {
    pub id: Uuid,
    pub heap: ItemHeapDto,
    /// The heap's version that the rest of this is about, for `If-Match`.
    pub heap_version: u32,
    /// Why, as the agent wrote it.
    pub why: String,
    /// The item whose run suggests it; `null` when you may not see it.
    pub item: Option<ItemOriginDto>,
    /// UTC milliseconds.
    pub created_at: i64,
    /// When it was made, ready to show in the request's timezone: the time ("14:02") for today, else the date.
    pub created_label: String,
    /// Whether the same part of the heap has changed since the agent saw it. It then can't be accepted as it is, only
    /// edited.
    pub conflict: bool,
    /// The context line by line: as it is against as it becomes, or with a `conflict` what the agent changed in the
    /// context it saw. Empty when only links are suggested.
    pub lines: Vec<LineChangeDto>,
    /// The links it adds or gives a new address.
    pub link_changes: Vec<SuggestedLinkDto>,
    /// The heap's context as it is now.
    pub current_context: Option<String>,
    /// The whole context to begin an edit with: as it becomes, or with a `conflict` the agent's own.
    pub context: Option<String>,
    /// The whole list of links as it becomes.
    pub links: Vec<HeapLinkDto>,
}

/// A suggestion that the person turned down.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = DismissedSuggestion)]
pub struct DismissedSuggestionDto {
    /// Why it was suggested.
    pub why: String,
    /// Why it was dismissed, when the person said.
    pub because: Option<String>,
    /// When it was dismissed, ready to show.
    pub dismissed_label: String,
}

/// A heap's suggestions.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = HeapSuggestionList)]
pub struct HeapSuggestionListDto {
    /// Those that wait for the person, oldest first.
    pub suggestions: Vec<HeapSuggestionDto>,
    /// The last five dismissed, newest first.
    pub dismissed: Vec<DismissedSuggestionDto>,
}
