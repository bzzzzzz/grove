//! Writes audit entries. Each is of a write in the same transaction, so a change is never saved without its entry.

use domain::audit::{AuditAction, EntityType};
use domain::heap::Heap;
use domain::tag::{Tag, TagOwner};
use domain::{ItemId, TeamId, Timestamp, UserId};
use serde_json::Value;
use store::ConnectionTrait;
use store::audit::{AuditEntry, insert_audit_entry};
use uuid::Uuid;

use crate::{Principal, ServiceError, Services};

impl Services {
    /// Records `action` on the item `item_id` of `heap`, with the run it was made in.
    #[allow(clippy::too_many_arguments)] // Every one differs between the callers.
    pub(crate) async fn record_item(
        &self,
        txn: &impl ConnectionTrait,
        heap: &Heap,
        principal: Principal,
        action: AuditAction,
        item_id: ItemId,
        diff: Value,
        now: Timestamp,
    ) -> Result<(), ServiceError> {
        let entity = (EntityType::Item, *item_id.as_uuid());
        let entry = AuditEntry {
            heap_id: Some(heap.id),
            run_id: principal.run,
            ..self.new_entry(heap.team_id, principal.user_id, action, entity, diff, now)
        };
        Ok(insert_audit_entry(txn, &entry).await?)
    }

    /// Records `action` on `heap` itself.
    pub(crate) async fn record_heap(
        &self,
        txn: &impl ConnectionTrait,
        principal: Principal,
        heap: &Heap,
        action: AuditAction,
        diff: Value,
        now: Timestamp,
    ) -> Result<(), ServiceError> {
        let entity = (EntityType::Heap, *heap.id.as_uuid());
        let entry = AuditEntry {
            heap_id: Some(heap.id),
            ..self.new_entry(heap.team_id, principal.user_id, action, entity, diff, now)
        };
        Ok(insert_audit_entry(txn, &entry).await?)
    }

    /// Records `action` on `tag`, of `team_id`: in its heap's log for a heap tag, in the team's alone for a team tag.
    #[allow(clippy::too_many_arguments)] // Every one differs between the callers.
    pub(crate) async fn record_tag(
        &self,
        txn: &impl ConnectionTrait,
        team_id: TeamId,
        principal: Principal,
        action: AuditAction,
        tag: &Tag,
        diff: Value,
        now: Timestamp,
    ) -> Result<(), ServiceError> {
        let entity = (EntityType::Tag, *tag.id.as_uuid());
        let entry = AuditEntry {
            heap_id: match tag.owner {
                TagOwner::Heap(heap_id) => Some(heap_id),
                TagOwner::Team(_) => None,
            },
            ..self.new_entry(team_id, principal.user_id, action, entity, diff, now)
        };
        Ok(insert_audit_entry(txn, &entry).await?)
    }

    /// Records `action` on the team `team_id`.
    pub(crate) async fn record_team(
        &self,
        txn: &impl ConnectionTrait,
        principal: Principal,
        team_id: TeamId,
        action: AuditAction,
        diff: Value,
        now: Timestamp,
    ) -> Result<(), ServiceError> {
        let entity = (EntityType::Team, *team_id.as_uuid());
        self.record_outside_heaps(txn, principal, team_id, action, entity, diff, now)
            .await
    }

    /// Records `action` of the caller on themselves in the team `team_id`: for their own settings, their personal one.
    pub(crate) async fn record_user(
        &self,
        txn: &impl ConnectionTrait,
        principal: Principal,
        team_id: TeamId,
        action: AuditAction,
        diff: Value,
        now: Timestamp,
    ) -> Result<(), ServiceError> {
        let entity = (EntityType::User, *principal.user_id.as_uuid());
        self.record_outside_heaps(txn, principal, team_id, action, entity, diff, now)
            .await
    }

    /// Records `action` on `entity` in the log of the team `team_id` alone.
    #[allow(clippy::too_many_arguments)] // Every one differs between the callers.
    async fn record_outside_heaps(
        &self,
        txn: &impl ConnectionTrait,
        principal: Principal,
        team_id: TeamId,
        action: AuditAction,
        entity: (EntityType, Uuid),
        diff: Value,
        now: Timestamp,
    ) -> Result<(), ServiceError> {
        let entry = self.new_entry(team_id, principal.user_id, action, entity, diff, now);
        Ok(insert_audit_entry(txn, &entry).await?)
    }

    /// An entry of a write made outside a run, in the team's log alone.
    pub(crate) fn new_entry(
        &self,
        team_id: TeamId,
        actor: UserId,
        action: AuditAction,
        (entity_type, entity_id): (EntityType, Uuid),
        diff: Value,
        now: Timestamp,
    ) -> AuditEntry {
        AuditEntry {
            id: self.new_id(now),
            team_id,
            heap_id: None,
            actor,
            action,
            entity_type,
            entity_id,
            diff,
            run_id: None,
            created_at: now,
        }
    }
}
