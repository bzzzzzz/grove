//! A user's account history: their own settings, heap priorities, the default heap and how items open
//! (architecture.md, Authentication and authorization).
//!
//! The entries are the audit log's, in the user's personal team where their account entries go. A heap priority or
//! default heap change is recorded there and not in the heap's team, since the value is private to the user. Each
//! entry's sentence is made from its diff on reading, so a wording fix reaches old entries.

use std::collections::{HashMap, HashSet};

use domain::audit::{AuditAction, AuditField};
use domain::due::describe_time;
use domain::user::{ItemOpening, User};
use domain::{HeapId, TeamId, Timestamp};
use jiff::tz::TimeZone;
use serde_json::Value;
use store::audit::{AuditEntry, AuditScope};
use uuid::Uuid;

use crate::audit_log::{AuditCursor, AuditRequest};
use crate::{Principal, ServiceError, Services};

/// The audit actions an account history holds.
const ACCOUNT_ACTIONS: [AuditAction; AccountEventKind::ALL.len()] = {
    let mut actions = [AuditAction::HeapPriorityChanged; AccountEventKind::ALL.len()];
    let mut i = 0;
    while i < actions.len() {
        actions[i] = AccountEventKind::ALL[i].action();
        i += 1;
    }
    actions
};

/// What happened to the account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountEventKind {
    HeapPriorityChanged,
    DefaultHeapChanged,
    ItemOpeningChanged,
}

impl AccountEventKind {
    /// Every kind. The actions the history reads are derived from it, so a new kind is read as soon as it's listed.
    pub const ALL: [Self; 3] = [
        Self::HeapPriorityChanged,
        Self::DefaultHeapChanged,
        Self::ItemOpeningChanged,
    ];

    /// The audit action a kind is recorded as.
    pub const fn action(self) -> AuditAction {
        match self {
            Self::HeapPriorityChanged => AuditAction::HeapPriorityChanged,
            Self::DefaultHeapChanged => AuditAction::DefaultHeapChanged,
            Self::ItemOpeningChanged => AuditAction::ItemOpeningChanged,
        }
    }

    /// The kind an audit action is, or `None` for an action the account history doesn't hold.
    fn of(action: AuditAction) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.action() == action)
    }
}

/// A page of a user's account history, newest first.
#[derive(Debug)]
pub struct AccountHistoryPage {
    pub entries: Vec<AccountEvent>,
    /// Where the next page starts; `None` on the last page.
    pub next: Option<AuditCursor>,
}

/// One thing that happened to the account, worded for the user.
#[derive(Debug)]
pub struct AccountEvent {
    pub id: Uuid,
    pub kind: AccountEventKind,
    /// One sentence: "You changed your priority for Work from 1 to 3."
    pub description: String,
    pub created_at: Timestamp,
    /// When it happened, in the caller's timezone.
    pub created_label: String,
}

impl Services {
    /// The caller's changes to their own settings, newest first. `limit` is clamped to 1..=[`crate::audit_log::MAX_AUDIT_PAGE`].
    pub async fn list_account_history(
        &self,
        principal: Principal,
        after: Option<AuditCursor>,
        limit: u64,
        tz: &TimeZone,
    ) -> Result<AccountHistoryPage, ServiceError> {
        let user = store::users::find_user(&self.db, principal.user_id)
            .await?
            .ok_or(ServiceError::Unauthenticated)?;
        self.read_account_history(principal, &user, after, limit, tz).await
    }

    /// A page of `user`'s account history.
    async fn read_account_history(
        &self,
        principal: Principal,
        user: &User,
        after: Option<AuditCursor>,
        limit: u64,
        tz: &TimeZone,
    ) -> Result<AccountHistoryPage, ServiceError> {
        let personal_team = self.load_personal_team(&self.db, user).await?;
        let request = AuditRequest {
            entity_id: Some(*user.id.as_uuid()),
            after,
            limit,
        };
        let (entries, next) = self
            .read_page(AuditScope::Team(personal_team), &ACCOUNT_ACTIONS, request)
            .await?;
        let names = self.heap_names_for(principal, &entries).await?;
        let entries = entries
            .into_iter()
            .filter_map(|entry| {
                let kind = AccountEventKind::of(entry.action)?;
                Some(AccountEvent {
                    id: entry.id,
                    kind,
                    description: describe_account_event(kind, &entry.diff, &names),
                    created_at: entry.created_at,
                    created_label: describe_time(entry.created_at, tz),
                })
            })
            .collect();
        Ok(AccountHistoryPage { entries, next })
    }

    /// The current names of the heaps that priority and default heap entries without a recorded name point to, by heap
    /// ID. Only heaps of teams the caller is still in: a heap they left may have been renamed since, and that name
    /// isn't theirs to see.
    async fn heap_names_for(
        &self,
        principal: Principal,
        entries: &[AuditEntry],
    ) -> Result<HashMap<HeapId, String>, ServiceError> {
        let ids: Vec<HeapId> = entries
            .iter()
            .flat_map(|entry| match entry.action {
                AuditAction::HeapPriorityChanged if recorded_name(&entry.diff).is_none() => {
                    vec![diff_heap_id(&entry.diff)]
                }
                AuditAction::DefaultHeapChanged => ["before", "after"]
                    .into_iter()
                    .filter(|side| side_name(&entry.diff, side).is_none())
                    .map(|side| side_heap_id(&entry.diff, side))
                    .collect(),
                _ => Vec::new(),
            })
            .flatten()
            .collect();
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let teams: HashSet<TeamId> = store::teams::list_teams_for_user(&self.db, principal.user_id)
            .await?
            .into_iter()
            .map(|team| team.id)
            .collect();
        let heaps = store::heaps::find_heaps(&self.db, &ids).await?;
        Ok(heaps
            .into_iter()
            .filter(|heap| teams.contains(&heap.team_id))
            .map(|heap| (heap.id, heap.name.as_str().to_owned()))
            .collect())
    }
}

fn recorded_name(diff: &Value) -> Option<&str> {
    diff.get(AuditField::Name.code()).and_then(Value::as_str)
}

fn parse_heap_id(id: &Value) -> Option<HeapId> {
    Some(HeapId::from_uuid(id.as_str()?.parse().ok()?))
}

fn diff_heap_id(diff: &Value) -> Option<HeapId> {
    parse_heap_id(diff.get(AuditField::HeapId.code())?)
}

/// One side, `before` or `after`, of a default heap entry's recorded name.
fn side_name<'a>(diff: &'a Value, side: &str) -> Option<&'a str> {
    diff.get(AuditField::Name.code())?.get(side)?.as_str()
}

/// One side, `before` or `after`, of a default heap entry's heap.
fn side_heap_id(diff: &Value, side: &str) -> Option<HeapId> {
    parse_heap_id(diff.get(AuditField::HeapId.code())?.get(side)?)
}

/// The heap's name for a priority entry: the one recorded with it, else the heap's current name.
fn heap_name<'a>(diff: &'a Value, current: &'a HashMap<HeapId, String>) -> Option<&'a str> {
    recorded_name(diff).or_else(|| current.get(&diff_heap_id(diff)?).map(String::as_str))
}

/// The sentence for a default heap entry. Each side names its heap by the name recorded with it, else the heap's
/// current name; a side without a heap is no default. A new default is "a heap" without a name, and a replaced one
/// without a name is left out.
fn describe_default_heap(diff: &Value, current: &HashMap<HeapId, String>) -> String {
    let Some(heap_ids) = diff.get(AuditField::HeapId.code()) else {
        return "You changed your default heap.".to_owned();
    };
    // `None` for no heap, `Some(None)` for a heap without a name.
    let heap = |side: &str| -> Option<Option<&str>> {
        let id = heap_ids.get(side).filter(|id| !id.is_null())?;
        Some(side_name(diff, side).or_else(|| current.get(&parse_heap_id(id)?).map(String::as_str)))
    };
    match (heap("before"), heap("after")) {
        (None, Some(after)) => format!("You made {} your default heap.", after.unwrap_or("a heap")),
        (Some(Some(before)), Some(after)) => {
            format!(
                "You changed your default heap from {before} to {}.",
                after.unwrap_or("a heap")
            )
        }
        (Some(None), Some(after)) => format!("You changed your default heap to {}.", after.unwrap_or("a heap")),
        (Some(_), None) => "You cleared your default heap.".to_owned(),
        (None, None) => "You changed your default heap.".to_owned(),
    }
}

/// The sentence for an account entry. A priority or default heap change names the heap by the name recorded with it,
/// else its name in `current_heap_names`, else "a heap".
fn describe_account_event(
    kind: AccountEventKind,
    diff: &Value,
    current_heap_names: &HashMap<HeapId, String>,
) -> String {
    match kind {
        AccountEventKind::HeapPriorityChanged => {
            let heap = heap_name(diff, current_heap_names).unwrap_or("a heap");
            let priority = diff.get(AuditField::Priority.code());
            let number = |side: &str| priority.and_then(|p| p.get(side)).and_then(Value::as_i64);
            match (number("before"), number("after")) {
                (Some(before), Some(after)) => {
                    format!("You changed your priority for {heap} from {before} to {after}.")
                }
                _ => format!("You changed your priority for {heap}."),
            }
        }
        AccountEventKind::DefaultHeapChanged => describe_default_heap(diff, current_heap_names),
        AccountEventKind::ItemOpeningChanged => {
            let after = diff
                .get(AuditField::ItemOpening.code())
                .and_then(|way| way.get("after"));
            match after.and_then(Value::as_str).and_then(ItemOpening::from_code) {
                Some(ItemOpening::FullScreen) => "You set items to open full screen.".to_owned(),
                Some(ItemOpening::Pane) => "You set items to open beside the list.".to_owned(),
                None => "You changed how items open.".to_owned(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn describe(kind: AccountEventKind, diff: Value) -> String {
        describe_account_event(kind, &diff, &HashMap::new())
    }

    /// A priority entry, with `name` recorded in it.
    fn describe_heap(mut diff: Value, name: Option<&str>) -> String {
        if let Some(name) = name {
            diff["name"] = json!(name);
        }
        describe(AccountEventKind::HeapPriorityChanged, diff)
    }

    const OLD: &str = "00000000-0000-0000-0000-000000000014";
    const NEW: &str = "00000000-0000-0000-0000-000000000015";

    fn describe_default(diff: Value, current: &[(&str, &str)]) -> String {
        let current = current
            .iter()
            .map(|(id, name)| (HeapId::from_uuid(id.parse().unwrap()), (*name).to_owned()))
            .collect();
        describe_account_event(AccountEventKind::DefaultHeapChanged, &diff, &current)
    }

    #[test]
    fn a_default_heap_change_names_the_recorded_heaps() {
        let set = json!({ "heap_id": { "before": null, "after": NEW }, "name": { "before": null, "after": "Garden" } });
        let moved = json!({
            "heap_id": { "before": OLD, "after": NEW },
            "name": { "before": "Launch", "after": "Garden" },
        });
        let cleared =
            json!({ "heap_id": { "before": OLD, "after": null }, "name": { "before": "Launch", "after": null } });
        assert_eq!(
            describe_default(set, &[(NEW, "Renamed")]),
            "You made Garden your default heap."
        );
        assert_eq!(
            describe_default(moved, &[]),
            "You changed your default heap from Launch to Garden."
        );
        assert_eq!(describe_default(cleared, &[]), "You cleared your default heap.");
    }

    #[test]
    fn a_default_heap_change_without_names_reads_the_current_names_or_says_a_heap() {
        let moved = json!({ "heap_id": { "before": OLD, "after": NEW } });
        assert_eq!(
            describe_default(moved.clone(), &[(NEW, "Garden")]),
            "You changed your default heap to Garden."
        );
        assert_eq!(
            describe_default(
                json!({ "heap_id": { "before": OLD, "after": NEW }, "name": { "before": null, "after": null } }),
                &[(OLD, "Launch")]
            ),
            "You changed your default heap from Launch to a heap."
        );
        assert_eq!(describe_default(json!({}), &[]), "You changed your default heap.");
    }

    #[test]
    fn an_item_opening_change_says_how_items_open_now() {
        let opening = |before, after| json!({ "item_opening": { "before": before, "after": after } });
        assert_eq!(
            describe(AccountEventKind::ItemOpeningChanged, opening("pane", "full_screen")),
            "You set items to open full screen."
        );
        assert_eq!(
            describe(AccountEventKind::ItemOpeningChanged, opening("full_screen", "pane")),
            "You set items to open beside the list."
        );
        assert_eq!(
            describe(AccountEventKind::ItemOpeningChanged, opening("pane", "sideways")),
            "You changed how items open."
        );
    }

    #[test]
    fn a_priority_change_names_the_heap_and_the_numbers() {
        let diff = json!({ "priority": { "before": 1, "after": 3 } });
        assert_eq!(
            describe_heap(diff, Some("Work")),
            "You changed your priority for Work from 1 to 3."
        );
    }

    #[test]
    fn a_priority_change_without_a_name_says_a_heap() {
        let diff = json!({ "priority": { "before": 1, "after": 3 } });
        assert_eq!(
            describe_heap(diff, None),
            "You changed your priority for a heap from 1 to 3."
        );
    }

    #[test]
    fn unreadable_priority_numbers_are_left_out() {
        for diff in [
            json!({}),
            json!({ "priority": { "before": 1 } }),
            json!({ "priority": { "before": "low", "after": 3 } }),
        ] {
            assert_eq!(describe_heap(diff, Some("Work")), "You changed your priority for Work.");
        }
    }
}
