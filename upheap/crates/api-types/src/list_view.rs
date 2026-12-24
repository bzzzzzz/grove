//! How the ranked list is shown, in the API's terms: the values of the query parameters of
//! `GET /teams/{team}/heaps/{heap}/items`, and the view they make.

use domain::TagId;
use domain::item::{Need, Size};
use domain::list_view::{BlockedLayout, ChildrenMode, ListFilter, ListView, RemindersMode, SortKey, StateMode};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::common::{NeedDto, SizeDto};

/// Where items in one state go in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = StateMode)]
pub enum StateModeDto {
    Pinned,
    Shown,
    Hidden,
}

impl From<StateModeDto> for StateMode {
    fn from(mode: StateModeDto) -> Self {
        match mode {
            StateModeDto::Pinned => Self::Pinned,
            StateModeDto::Shown => Self::Shown,
            StateModeDto::Hidden => Self::Hidden,
        }
    }
}

impl From<StateMode> for StateModeDto {
    fn from(mode: StateMode) -> Self {
        match mode {
            StateMode::Pinned => Self::Pinned,
            StateMode::Shown => Self::Shown,
            StateMode::Hidden => Self::Hidden,
        }
    }
}

/// Where shown blocked items go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = BlockedLayout)]
pub enum BlockedLayoutDto {
    Grouped,
    Mixed,
}

impl From<BlockedLayoutDto> for BlockedLayout {
    fn from(layout: BlockedLayoutDto) -> Self {
        match layout {
            BlockedLayoutDto::Grouped => Self::Grouped,
            BlockedLayoutDto::Mixed => Self::Mixed,
        }
    }
}

impl From<BlockedLayout> for BlockedLayoutDto {
    fn from(layout: BlockedLayout) -> Self {
        match layout {
            BlockedLayout::Grouped => Self::Grouped,
            BlockedLayout::Mixed => Self::Mixed,
        }
    }
}

/// Whether the list has a group of the heap's reminders to come, which are out of the ranking until their date.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = RemindersMode)]
pub enum RemindersModeDto {
    #[default]
    Hidden,
    Shown,
}

impl From<RemindersModeDto> for RemindersMode {
    fn from(mode: RemindersModeDto) -> Self {
        match mode {
            RemindersModeDto::Hidden => Self::Hidden,
            RemindersModeDto::Shown => Self::Shown,
        }
    }
}

impl From<RemindersMode> for RemindersModeDto {
    fn from(mode: RemindersMode) -> Self {
        match mode {
            RemindersMode::Hidden => Self::Hidden,
            RemindersMode::Shown => Self::Shown,
        }
    }
}

/// Whether a heap's list also holds the items of the heaps directly under it, merged by your heap priorities.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ChildrenMode)]
pub enum ChildrenModeDto {
    #[default]
    Off,
    Direct,
}

impl From<ChildrenModeDto> for ChildrenMode {
    fn from(mode: ChildrenModeDto) -> Self {
        match mode {
            ChildrenModeDto::Off => Self::Off,
            ChildrenModeDto::Direct => Self::Direct,
        }
    }
}

impl From<ChildrenMode> for ChildrenModeDto {
    fn from(mode: ChildrenMode) -> Self {
        match mode {
            ChildrenMode::Off => Self::Off,
            ChildrenMode::Direct => Self::Direct,
        }
    }
}

/// What the list is sorted by: `priority` (highest first), `due` (soonest first), `need` (most needed first),
/// `effort` (smallest first) or `impact` (largest first). Items without the value come last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ListSort)]
pub enum SortDto {
    Priority,
    Due,
    Need,
    Effort,
    Impact,
}

impl From<SortDto> for SortKey {
    fn from(sort: SortDto) -> Self {
        match sort {
            SortDto::Priority => Self::Priority,
            SortDto::Due => Self::Due,
            SortDto::Need => Self::Need,
            SortDto::Effort => Self::Effort,
            SortDto::Impact => Self::Impact,
        }
    }
}

impl From<SortKey> for SortDto {
    fn from(sort: SortKey) -> Self {
        match sort {
            SortKey::Priority => Self::Priority,
            SortKey::Due => Self::Due,
            SortKey::Need => Self::Need,
            SortKey::Effort => Self::Effort,
            SortKey::Impact => Self::Impact,
        }
    }
}

/// A list view with every setting spelled out.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = ListView)]
pub struct ListViewDto {
    pub open: StateModeDto,
    pub in_progress: StateModeDto,
    pub blocked: StateModeDto,
    pub blocked_layout: BlockedLayoutDto,
    // Decoding tolerates an older server that doesn't send it; every response of this server does, so the schema
    // says required.
    #[serde(default)]
    #[schema(required = true)]
    pub reminders: RemindersModeDto,
    // Decoding tolerates an older server that doesn't send it; every response of this server does, so the schema
    // says required.
    #[serde(default)]
    #[schema(required = true)]
    pub children: ChildrenModeDto,
    pub sort: SortDto,
    /// Keeps items with any of these tags. Empty doesn't filter.
    pub tag: Vec<Uuid>,
    /// Keeps items with any of these efforts. Empty doesn't filter.
    pub effort: Vec<SizeDto>,
    /// Keeps items with any of these impacts. Empty doesn't filter.
    pub impact: Vec<SizeDto>,
    /// Keeps items with any of these needs. Empty doesn't filter.
    pub need: Vec<NeedDto>,
}

impl From<&ListView> for ListViewDto {
    fn from(view: &ListView) -> Self {
        let sizes = |sizes: &std::collections::BTreeSet<Size>| sizes.iter().copied().map(SizeDto::from).collect();
        Self {
            open: view.open.into(),
            in_progress: view.in_progress.into(),
            blocked: view.blocked.into(),
            blocked_layout: view.blocked_layout.into(),
            reminders: view.reminders.into(),
            children: view.children.into(),
            sort: view.sort.into(),
            tag: view.filter.tags.iter().map(|id| *id.as_uuid()).collect(),
            effort: sizes(&view.filter.effort),
            impact: sizes(&view.filter.impact),
            need: view.filter.need.iter().copied().map(NeedDto::from).collect(),
        }
    }
}

/// The settings of a list view as a query gives them, each left out for its default: in-progress items pinned, open
/// items shown, blocked items hidden and grouped, reminders to come hidden, only the heap's own items, by priority,
/// without filters.
#[derive(Clone, Debug, Default)]
pub(crate) struct ViewSettings {
    pub open: Option<StateModeDto>,
    pub in_progress: Option<StateModeDto>,
    pub blocked: Option<StateModeDto>,
    pub blocked_layout: Option<BlockedLayoutDto>,
    pub reminders: Option<RemindersModeDto>,
    pub children: Option<ChildrenModeDto>,
    pub sort: Option<SortDto>,
    pub tag: Vec<Uuid>,
    pub effort: Vec<SizeDto>,
    pub impact: Vec<SizeDto>,
    pub need: Vec<NeedDto>,
}

impl ViewSettings {
    /// The view, with defaults for what was left out. Duplicates in the lists collapse.
    pub fn to_view(&self) -> ListView {
        let default = ListView::default();
        ListView {
            open: self.open.map_or(default.open, Into::into),
            in_progress: self.in_progress.map_or(default.in_progress, Into::into),
            blocked: self.blocked.map_or(default.blocked, Into::into),
            blocked_layout: self.blocked_layout.map_or(default.blocked_layout, Into::into),
            reminders: self.reminders.map_or(default.reminders, Into::into),
            children: self.children.map_or(default.children, Into::into),
            sort: self.sort.map_or(default.sort, Into::into),
            filter: ListFilter {
                // Not capped: every tag must belong to the heap, which the service checks in memory.
                tags: self.tag.iter().copied().map(TagId::from_uuid).collect(),
                effort: self.effort.iter().copied().map(Size::from).collect(),
                impact: self.impact.iter().copied().map(Size::from).collect(),
                need: self.need.iter().copied().map(Need::from).collect(),
                // A query sets the agent filters after.
                ..ListFilter::default()
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use googletest::prelude::*;
    use serde_json::json;

    use super::*;

    #[gtest]
    fn a_view_from_an_older_server_decodes_with_reminders_hidden_and_children_off() -> googletest::Result<()> {
        let older = json!({
            "open": "shown",
            "in_progress": "pinned",
            "blocked": "hidden",
            "blocked_layout": "grouped",
            "sort": "priority",
            "tag": [],
            "effort": [],
            "impact": [],
            "need": [],
        });

        let view: ListViewDto = serde_json::from_value(older).or_fail()?;

        expect_that!(view.reminders, eq(RemindersModeDto::Hidden));
        expect_that!(view.children, eq(ChildrenModeDto::Off));
        Ok(())
    }
}
