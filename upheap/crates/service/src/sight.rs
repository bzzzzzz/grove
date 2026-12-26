//! What a caller may know of. A person, and a run under their own sign-in, sees every heap of their teams. A run that a
//! worker started, and the worker itself, see only the heaps within reach of the work, and every other is to them as one
//! that doesn't exist: not listed, not found, and not named by a link or a blocker.
//!
//! It is worked out from the heaps as they are at each request, so moving a heap or an item changes it at once.

use std::collections::HashSet;

use domain::heap::{Heap, within_reach};
use domain::{AgentId, HeapId, RunId, TeamId};
use store::ConnectionTrait;

use crate::agent_heaps::working_set_of;
use crate::{Principal, ServiceError};

/// Whose reach limits what a caller sees.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sees {
    /// Every heap of the caller's teams.
    #[default]
    Everything,
    /// What the run reaches from the heap of its item.
    Run(RunId),
    /// What the runs in the heaps the agent takes work from would.
    Agent(AgentId),
}

/// The heaps a caller sees, among those of their teams.
#[derive(Clone, Debug)]
pub(crate) enum Sight {
    Everything,
    Only {
        heaps: HashSet<HeapId>,
        teams: HashSet<TeamId>,
    },
}

impl Sight {
    pub(crate) async fn of(db: &impl ConnectionTrait, principal: Principal) -> Result<Self, ServiceError> {
        let starts: Vec<Heap> = match principal.sees {
            Sees::Everything => return Ok(Self::Everything),
            Sees::Run(run_id) => {
                let run = store::runs::find_run(db, run_id).await?;
                let item = match run.filter(|run| run.user_id == principal.user_id) {
                    Some(run) => store::items::find_item(db, run.item_id).await?,
                    None => None,
                };
                match item {
                    Some(item) => store::heaps::find_heap(db, item.heap_id).await?.into_iter().collect(),
                    None => Vec::new(),
                }
            }
            Sees::Agent(agent_id) => working_set_of(db, principal.user_id, Some(agent_id)).await?,
        };
        let teams: HashSet<TeamId> = starts.iter().map(|heap| heap.team_id).collect();
        let ids: Vec<TeamId> = teams.iter().copied().collect();
        let all = store::heaps::list_heaps_for_teams(db, &ids).await?;
        let mut heaps = HashSet::new();
        for team in &teams {
            let of_team: Vec<Heap> = all.iter().filter(|heap| heap.team_id == *team).cloned().collect();
            for start in starts.iter().filter(|start| start.team_id == *team) {
                heaps.extend(within_reach(start.id, &of_team));
            }
        }
        Ok(Self::Only { heaps, teams })
    }

    pub(crate) fn has_heap(&self, heap_id: HeapId) -> bool {
        match self {
            Self::Everything => true,
            Self::Only { heaps, .. } => heaps.contains(&heap_id),
        }
    }

    pub(crate) fn has_team(&self, team_id: TeamId) -> bool {
        match self {
            Self::Everything => true,
            Self::Only { teams, .. } => teams.contains(&team_id),
        }
    }
}

/// The heaps a caller may view: those of their teams that they see.
pub(crate) struct Viewable {
    teams: HashSet<TeamId>,
    pub sight: Sight,
}

impl Viewable {
    pub(crate) async fn of(db: &impl ConnectionTrait, principal: Principal) -> Result<Self, ServiceError> {
        Ok(Self {
            teams: store::teams::list_teams_for_user(db, principal.user_id)
                .await?
                .into_iter()
                .map(|team| team.id)
                .collect(),
            sight: Sight::of(db, principal).await?,
        })
    }

    pub(crate) fn has(&self, heap: &Heap) -> bool {
        self.teams.contains(&heap.team_id) && self.sight.has_heap(heap.id)
    }
}
