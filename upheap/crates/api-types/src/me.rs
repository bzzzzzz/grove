//! The signed-in user, their teams and heaps.

use domain::personal_token::TokenExpiry;
use domain::user::{ItemOpening, User};
use domain::validation::{Field, ValidationError};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::common::HeapSummaryDto;

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = User)]
pub struct UserDto {
    pub id: Uuid,
    /// Also the slug of the user's personal team. Never changes.
    pub username: String,
    pub email: String,
    pub display_name: String,
    /// Send back in `If-Match` when changing the display name.
    pub version: u32,
}

impl From<&User> for UserDto {
    fn from(user: &User) -> Self {
        Self {
            id: *user.id.as_uuid(),
            username: user.username.to_string(),
            email: user.email.as_str().to_owned(),
            display_name: user.display_name.as_str().to_owned(),
            version: user.version.get(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = TeamSummary)]
pub struct TeamDto {
    pub id: Uuid,
    /// The team's path is `/teams/{slug}`.
    pub slug: String,
    pub name: String,
    /// Whether this is the caller's personal team, which is theirs alone.
    pub personal: bool,
    /// By name, archived ones included.
    pub heaps: Vec<HeapOverviewDto>,
}

/// A heap of one of the caller's teams, with how many items it has open.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = HeapOverview)]
pub struct HeapOverviewDto {
    #[serde(flatten)]
    pub heap: HeapSummaryDto,
    /// Items the heap's list shows by default, before filters: open and in progress ones, as the list's
    /// `unfiltered_count` with the default view.
    pub open_count: u32,
    /// `open_count` plus that of every heap below this one at any depth, reached through heaps that aren't archived.
    // Defaults so this client reads a server older than the total, which has none.
    #[serde(default)]
    #[schema(required = true)]
    pub total_open_count: u32,
    /// The heap of the same team this one sits under; `null` for the team's root heap, the only one with no parent.
    // Defaults so this client reads a server older than heap trees, which has none.
    #[serde(default)]
    #[schema(required = true)]
    pub parent_id: Option<Uuid>,
}

/// An action the caller can take on their account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = MeAction)]
pub enum MeActionDto {
    /// End the session.
    SignOut,
    /// Start a new team.
    CreateTeam,
}

/// Which page of the account history to read.
#[derive(Clone, Debug, Default, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct AccountHistoryQueryDto {
    /// `next_cursor` from the previous page.
    pub cursor: Option<String>,
    /// Page size, 1 to 200. Defaults to 50.
    pub limit: Option<u64>,
}

/// What happened to the account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = AccountEventKind)]
pub enum AccountEventKindDto {
    /// The user changed their own priority for a heap.
    HeapPriorityChanged,
    /// The user set, changed or cleared their default heap.
    DefaultHeapChanged,
    /// The user changed how items open from a list.
    ItemOpeningChanged,
    /// A kind this client doesn't know: one the server added later. Only read, never sent, so it isn't in the API's
    /// schema.
    #[serde(other, skip_serializing)]
    Unknown,
}

/// One event in the account's history.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = AccountEvent)]
pub struct AccountEventDto {
    pub id: Uuid,
    pub kind: AccountEventKindDto,
    /// One sentence worded by the server: "Heap priority changed."
    pub description: String,
    /// UTC milliseconds.
    pub created_at: i64,
    /// When it happened, in the request's timezone, as the audit log words it: "9 Nov 2026, 14:05".
    pub created_label: String,
}

/// A page of the caller's account history, newest first.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = AccountHistory)]
pub struct AccountHistoryDto {
    pub entries: Vec<AccountEventDto>,
    /// Pass as `cursor` for the next page; `null` on the last page.
    pub next_cursor: Option<String>,
}

/// One live personal token. The secret is never shown again after it is made.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = PersonalToken)]
pub struct PersonalTokenDto {
    /// Names the token in `DELETE /me/personal-tokens/{id}`.
    pub id: Uuid,
    /// What the person called it.
    pub name: String,
    /// UTC milliseconds.
    pub created_at: i64,
    /// The day it was made, in the request's timezone: "today", "yesterday", "3 Nov", or "3 Nov 2025".
    pub created_label: String,
    /// UTC milliseconds. `null` for a token that never expires.
    pub expires_at: Option<i64>,
    /// The day it stops working, worded like `created_label`. `null` for a token that never expires.
    pub expires_label: Option<String>,
    /// UTC milliseconds, precise to a minute. `null` until it is first used.
    pub last_used_at: Option<i64>,
    /// How long ago it was last used, in calendar days in the request's timezone: "today", "2 days ago". `null`
    /// until it is first used.
    pub last_used_label: Option<String>,
}

/// How long a new personal token lasts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = PersonalTokenExpiry)]
pub enum PersonalTokenExpiryDto {
    #[serde(rename = "30_days")]
    Days30,
    #[default]
    #[serde(rename = "90_days")]
    Days90,
    /// 365 days.
    #[serde(rename = "1_year")]
    Year1,
    #[serde(rename = "never")]
    Never,
}

impl From<PersonalTokenExpiryDto> for TokenExpiry {
    fn from(expiry: PersonalTokenExpiryDto) -> Self {
        match expiry {
            PersonalTokenExpiryDto::Days30 => Self::Days30,
            PersonalTokenExpiryDto::Days90 => Self::Days90,
            PersonalTokenExpiryDto::Year1 => Self::Year1,
            PersonalTokenExpiryDto::Never => Self::Never,
        }
    }
}

impl From<TokenExpiry> for PersonalTokenExpiryDto {
    fn from(expiry: TokenExpiry) -> Self {
        match expiry {
            TokenExpiry::Days30 => Self::Days30,
            TokenExpiry::Days90 => Self::Days90,
            TokenExpiry::Year1 => Self::Year1,
            TokenExpiry::Never => Self::Never,
        }
    }
}

/// What the signed-in user gives to make a personal token.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = PersonalTokenMake)]
#[serde(deny_unknown_fields)]
pub struct PersonalTokenMakeDto {
    /// What to call it, to tell it from the others: at most 64 characters, trimmed, without control characters.
    pub name: String,
    /// How long it lasts. Defaults to `90_days`.
    #[serde(default)]
    pub expires_in: PersonalTokenExpiryDto,
}

/// A personal token just made.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = PersonalTokenMade)]
pub struct PersonalTokenMadeDto {
    pub token: PersonalTokenDto,
    /// The secret, `uph_` and a random value, to give as `Authorization: Bearer`. Shown in this response only.
    pub secret: String,
}

/// The caller's live personal tokens, newest first.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = PersonalTokenList)]
pub struct PersonalTokenListDto {
    pub tokens: Vec<PersonalTokenDto>,
    /// The expiries the caller may pick for a new token, shortest first.
    pub expiries: Vec<PersonalTokenExpiryDto>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Me)]
pub struct MeDto {
    pub user: UserDto,
    pub teams: Vec<TeamDto>,
    /// What the user may do with their account, such as signing out and making teams.
    #[serde(deserialize_with = "crate::common::known_values")]
    pub allowed_actions: Vec<MeActionDto>,
    /// The heap the user marked as their default, as stored, or null: it may be archived, or of a team the user has
    /// left, so check it against `teams`. The web app opens on it.
    // Defaults so this client reads a server older than default heaps, which has none.
    #[serde(default)]
    #[schema(required = true)]
    pub default_heap: Option<Uuid>,
    /// How the user opens an item from a list on a tablet or a wide screen: beside the list, or full screen. Set with
    /// `PUT /me/item-opening`.
    // Defaults so this client reads a server older than this setting, which has none.
    #[serde(default)]
    #[schema(required = true)]
    pub item_opening: ItemOpeningDto,
}

/// How an item opens from a list on a tablet or a wide screen. A phone always shows it as a sheet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ItemOpening)]
pub enum ItemOpeningDto {
    /// In the pane beside the list.
    #[default]
    Pane,
    /// Full screen.
    FullScreen,
    /// A way this client doesn't know: one the server added later. Only read, never sent, so it isn't in the API's
    /// schema.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl From<ItemOpening> for ItemOpeningDto {
    fn from(item_opening: ItemOpening) -> Self {
        match item_opening {
            ItemOpening::Pane => Self::Pane,
            ItemOpening::FullScreen => Self::FullScreen,
        }
    }
}

impl TryFrom<ItemOpeningDto> for ItemOpening {
    type Error = ValidationError;

    /// Fails on a way this server doesn't know, which a request can carry.
    fn try_from(item_opening: ItemOpeningDto) -> Result<Self, Self::Error> {
        match item_opening {
            ItemOpeningDto::Pane => Ok(Self::Pane),
            ItemOpeningDto::FullScreen => Ok(Self::FullScreen),
            ItemOpeningDto::Unknown => Err(ValidationError::ValueUnknown {
                field: Field::ItemOpening,
            }),
        }
    }
}

/// What the signed-in user sets to change how items open.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = ItemOpeningRequest)]
#[serde(deny_unknown_fields)]
pub struct ItemOpeningPutDto {
    pub item_opening: ItemOpeningDto,
}

#[derive(Deserialize, ToSchema)]
#[schema(as = MePatchRequest)]
#[serde(deny_unknown_fields)]
pub struct MePatchDto {
    /// 1 to 100 characters.
    pub display_name: String,
}
