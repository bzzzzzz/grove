//! Teams and who they belong to. A team belongs to its owner, the one person this runs for.

use crate::handle::Handle;
use crate::text::Name;
use crate::{TeamId, Timestamp, UserId, Version};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Team {
    pub id: TeamId,
    /// Unique among teams. On a personal team it is the owner's username, and never changes.
    pub slug: Handle,
    pub name: Name,
    /// The user whose personal team this is. `None` for a shared team.
    pub personal_user: Option<UserId>,
    pub created_at: Timestamp,
    pub version: Version,
}

impl Team {
    /// A personal team is its owner's own: shown by their name, with a slug that is fixed.
    pub const fn is_personal(&self) -> bool {
        self.personal_user.is_some()
    }

    /// Refuses a change only a shared team can take: a new name or a new slug.
    pub const fn ensure_shared(&self) -> Result<(), TeamError> {
        if self.is_personal() {
            return Err(TeamError::PersonalTeam { team_id: self.id });
        }
        Ok(())
    }
}

/// A person's place in a team. The one person this runs for belongs to each team of theirs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Membership {
    pub team_id: TeamId,
    pub user_id: UserId,
    pub joined_at: Timestamp,
}

/// Why a change to a team was refused.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TeamError {
    #[error("team {team_id} is a personal team, which keeps its owner's name and slug")]
    PersonalTeam { team_id: TeamId },
}

#[cfg(test)]
mod tests {
    use googletest::prelude::*;
    use uuid::Uuid;

    use super::*;

    #[gtest]
    fn only_shared_teams_change_name_or_slug() {
        let team_id = TeamId::from_uuid(Uuid::from_u128(1));
        let shared = Team {
            id: team_id,
            slug: Handle::parse("ops", crate::validation::Field::Slug).expect("valid"),
            name: Name::parse("Ops").expect("valid"),
            personal_user: None,
            created_at: Timestamp::EPOCH,
            version: Version::INITIAL,
        };
        let personal = Team {
            personal_user: Some(UserId::from_uuid(Uuid::from_u128(10))),
            ..shared.clone()
        };

        expect_that!(shared.ensure_shared(), ok(eq(&())));
        expect_that!(personal.ensure_shared(), err(eq(&TeamError::PersonalTeam { team_id })));
    }
}
