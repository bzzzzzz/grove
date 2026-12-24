//! Teams and adding heaps to them.

use domain::permission::TeamAction;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::heaps::HeapDto;

/// An action the caller can take on a team.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = TeamAction)]
pub enum TeamActionDto {
    /// Not offered on a personal team, which is shown by its owner's name.
    Rename,
    /// Not offered on a personal team, whose slug is its owner's username.
    ChangeSlug,
    CreateHeap,
}

impl From<TeamAction> for TeamActionDto {
    fn from(action: TeamAction) -> Self {
        match action {
            TeamAction::Rename => Self::Rename,
            TeamAction::ChangeSlug => Self::ChangeSlug,
            TeamAction::CreateHeap => Self::CreateHeap,
        }
    }
}

/// A team with its heaps.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Team)]
pub struct TeamDto {
    pub id: Uuid,
    /// Unique among teams and usernames; the team's path is `/teams/{slug}`.
    pub slug: String,
    pub name: String,
    /// Whether this is the caller's personal team: theirs alone, with their username as its slug.
    pub personal: bool,
    /// Send back in `If-Match` when renaming.
    pub version: u32,
    /// By name, archived ones included.
    pub heaps: Vec<HeapDto>,
    #[serde(deserialize_with = "crate::common::known_values")]
    pub allowed_actions: Vec<TeamActionDto>,
}

/// A new team or heap.
#[derive(Serialize, Deserialize, ToSchema)]
#[schema(as = CreateNamedRequest)]
#[serde(deny_unknown_fields)]
pub struct CreateNamedDto {
    /// 1 to 100 characters.
    pub name: String,
    /// Lowercase letters, digits and single dashes, starting with a letter, 2 to 39 characters. Leave it out to have
    /// one made from the name: "My Team" gets `my-team`, or `my-team-2` if that is taken.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
}

/// A new heap, optionally made from a note.
#[derive(Serialize, Deserialize, ToSchema)]
#[schema(as = CreateHeapRequest)]
#[serde(deny_unknown_fields)]
pub struct CreateHeapDto {
    /// 1 to 100 characters.
    pub name: String,
    /// Lowercase letters, digits and single dashes, starting with a letter, 2 to 39 characters. Leave it out to have
    /// one made from the name: "My Heap" gets `my-heap`, or `my-heap-2` if that is taken.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    /// What the project is, in Markdown, as `PATCH …/heaps/{heap}` takes it; blank is none. Required in a run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    /// The open note of this team the heap is made from. The note stays as it is; it closes with `became`. Required
    /// in a run, where it must be the run's item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_id: Option<Uuid>,
    /// An active heap of this team to put the new heap under; left out, it goes under the team's root heap. In a run
    /// it must be the heap of the note the heap is made from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<Uuid>,
}

/// A change to a team. Leave a field out to keep it.
#[derive(Deserialize, ToSchema)]
#[schema(as = TeamPatchRequest)]
#[serde(deny_unknown_fields)]
pub struct TeamPatchDto {
    /// 1 to 100 characters. A new name is refused with `personal_team` on a personal team.
    pub name: Option<String>,
    /// Lowercase letters, digits and single dashes, starting with a letter, 2 to 39 characters. Refused with
    /// `personal_team` on a personal team. Links with the old slug stop working.
    pub slug: Option<String>,
}
