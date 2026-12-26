//! Workers: agent loops on other machines, how one is let in and what it is told.

use domain::worker::SignedOutOf;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::me::PersonalTokenExpiryDto;
use crate::waiting::ItemHeapDto;

/// A worker that asks to be let in.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = WorkerJoin)]
#[serde(deny_unknown_fields)]
pub struct WorkerJoinDto {
    /// What the worker is called, such as its host's name: at most 64 characters, trimmed, without control characters.
    pub name: String,
    /// The version of `upheap` it runs.
    #[serde(default)]
    pub version: Option<String>,
}

/// What a worker that asked shows, and asks with.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = WorkerAsked)]
pub struct WorkerAskedDto {
    /// What the person types or opens to let it in. It is shown in the open: it lets nobody in by itself.
    #[schema(example = "KTRW-4826")]
    pub code: String,
    /// What the worker asks with whether it was let in. Only it knows this.
    pub secret: String,
    /// When the code stops working, in UTC milliseconds.
    pub ends_at: i64,
}

/// A worker that asks whether it was let in.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = WorkerJoinWait)]
#[serde(deny_unknown_fields)]
pub struct WorkerJoinWaitDto {
    /// The `secret` it was given when it asked.
    pub secret: String,
}

/// Whether a worker was let in.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = WorkerJoined)]
pub struct WorkerJoinedDto {
    /// The worker's token, `upw_` and a random value, to give as `Authorization: Bearer`. In one answer only. `null`
    /// while nobody let it in.
    pub token: Option<String>,
}

/// A worker that waits to be let in, as the person is asked about it.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = WaitingWorker)]
pub struct WaitingWorkerDto {
    pub name: String,
    /// How long ago it asked: "just now", "3 minutes ago".
    pub asked_label: String,
    /// The heaps it takes work from once it is in, by name: those of the agent of its name, or your default set.
    pub heaps: Vec<ItemHeapDto>,
    /// Whether its runs may read all of your heaps, as those it works in are at the top.
    pub reaches_everything: bool,
    /// Whether a worker of its name is let in now, which is signed out by this.
    pub replaces: bool,
}

/// What the person gives to make a token for a worker's environment.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = WorkerTokenMake)]
#[serde(deny_unknown_fields)]
pub struct WorkerTokenMakeDto {
    /// What the worker is called, as in a request to join.
    pub name: String,
    /// How long the token lasts. Defaults to `90_days`; `never` is refused.
    #[serde(default)]
    pub expires_in: PersonalTokenExpiryDto,
}

/// A token just made for a worker's environment.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = WorkerTokenMade)]
pub struct WorkerTokenMadeDto {
    pub name: String,
    /// The secret, `upw_` and a random value. Shown in this response only.
    pub secret: String,
    /// The day it stops working, such as "3 Nov".
    pub expires_label: String,
}

/// The expiries a token for a worker's environment may have.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = WorkerTokenExpiries)]
pub struct WorkerTokenExpiriesDto {
    /// Shortest first.
    pub expiries: Vec<PersonalTokenExpiryDto>,
}

/// A sign-in of a worker's machine that is gone. More can join.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = SignedOutOf)]
pub enum SignedOutOfDto {
    #[serde(rename = "github")]
    GitHub,
    Claude,
    Copilot,
}

impl From<SignedOutOf> for SignedOutOfDto {
    fn from(of: SignedOutOf) -> Self {
        match of {
            SignedOutOf::GitHub => Self::GitHub,
            SignedOutOf::Claude => Self::Claude,
            SignedOutOf::Copilot => Self::Copilot,
        }
    }
}

impl From<SignedOutOfDto> for SignedOutOf {
    fn from(of: SignedOutOfDto) -> Self {
        match of {
            SignedOutOfDto::GitHub => Self::GitHub,
            SignedOutOfDto::Claude => Self::Claude,
            SignedOutOfDto::Copilot => Self::Copilot,
        }
    }
}

/// The worker that is let in under an agent's name.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = AgentWorker)]
pub struct AgentWorkerDto {
    /// The day it was let in or its token was made: "today", "3 Nov".
    pub since_label: String,
    /// How long ago it was last heard from: "just now", "2 days ago".
    pub heard_label: String,
    /// The day its token ends, for one made for the environment; `null` for one that was let in, which ends when it
    /// stops or isn't heard from for 7 days.
    pub expires_label: Option<String>,
    /// The version of `upheap` it runs, when it isn't this server's; `null` when it is, or isn't known.
    pub other_version: Option<String>,
    /// The sign-ins of its machine that are gone. It takes no work until they are back.
    pub signed_out_of: Vec<SignedOutOfDto>,
}

/// What a worker is told about itself.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Worker)]
pub struct WorkerDto {
    /// The agent's name, which its runs have whatever it calls itself.
    pub name: String,
    /// The heaps it takes work from, by name.
    pub heaps: Vec<ItemHeapDto>,
    /// When its token ends, in UTC milliseconds; `null` for one that ends when it stops.
    pub expires_at: Option<i64>,
}

/// What a worker says of its machine.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = WorkerReport)]
#[serde(deny_unknown_fields)]
pub struct WorkerReportDto {
    /// The version of `upheap` it runs.
    pub version: Option<String>,
    /// The sign-ins that are gone. Empty when all is well.
    pub signed_out_of: Vec<SignedOutOfDto>,
}

/// The run a request with a run's token is made in.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = OwnRun)]
pub struct OwnRunDto {
    pub id: Uuid,
}
