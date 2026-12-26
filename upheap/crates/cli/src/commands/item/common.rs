//! What the item commands share: the calls on one item, finding the item a command names, due times from flags,
//! and the words and cells that show an item.

use api_types::common::{DueInputDto, ItemDto, SizeDto};
use api_types::due_choices::DueChoicesDto;
use api_types::tags::{CreateTagDto, TagDto, TagListDto};
use api_types::turns::{AgentStateDto, SendToAgentDto};
use api_types::waiting::ItemHeapDto;
use domain::step::StepNumber;
use domain::tag::TagName;
use serde::Serialize;
use uuid::Uuid;

use crate::client::{ApiClient, ClientError, Fetched, NO_QUERY};
use crate::commands::heap_api::{HeapApi, named_heap, resolve_heap_handle};
use crate::commands::{HeapArgs, SharedArgs, UsageError};
use crate::lookup::{
    DueWhen, HeapHandle, HeapName, ItemName, LookupError, PartKind, PartName, due_on, match_due_choice, resolve_tags,
    resolve_tags_or_missing,
};
use crate::output::{Cell, Mode, Output, Tone};
use crate::{App, CliError};

impl HeapApi {
    /// The item with `key`, which the user typed as `typed`.
    pub async fn get_item(&self, typed: &str, key: &str) -> Result<Fetched<ItemDto>, CliError> {
        self.client
            .get(&self.path(&["items", key]), NO_QUERY)
            .await
            .map_err(|err| self.missing_item(typed, err))
    }

    /// `POST` of `body` to `resource` of the item with `key`, which the user typed as `typed`. It takes no version.
    pub async fn post_to_item(
        &self,
        typed: &str,
        key: &str,
        resource: &str,
        body: &(impl Serialize + ?Sized),
    ) -> Result<Fetched<ItemDto>, CliError> {
        self.client
            .post(&self.path(&["items", key, resource]), body)
            .await
            .map_err(|err| self.missing_item(typed, err))
    }

    /// [`post_to_item`](Self::post_to_item) for a `resource` that only an open item takes. A closed item's refusal
    /// names the item as `team/heap/key`, so the hint built from it can be pasted.
    pub async fn post_to_open_item(
        &self,
        typed: &str,
        key: &str,
        resource: &str,
        body: &(impl Serialize + ?Sized),
    ) -> Result<Fetched<ItemDto>, CliError> {
        self.post_to_item(typed, key, resource, body)
            .await
            .map_err(|err| match err {
                CliError::Client(err) => self.refused_item(key, err, &["item_closed"]),
                other => other,
            })
    }

    /// `POST` of `body` to `action` of the item with `key`, which is at `version`. A refusal is reported like
    /// [`patch_item`](Self::patch_item)'s.
    pub async fn post_item_action(
        &self,
        key: &str,
        action: &str,
        version: u32,
        body: &(impl Serialize + ?Sized),
    ) -> Result<Fetched<ItemDto>, CliError> {
        self.client
            .post_at_version(&self.path(&["items", key, action]), body, version)
            .await
            .map_err(|err| self.refused_item(key, err, STALE_OR_CLOSED))
    }

    /// `DELETE` of the item with `key`'s `place`, which is at `version`: take its place by hand away. A refusal is
    /// reported like [`post_item_action`](Self::post_item_action)'s.
    pub async fn reset_item_placement(&self, key: &str, version: u32) -> Result<Fetched<ItemDto>, CliError> {
        self.client
            .delete_at_version(&self.path(&["items", key, "place"]), version)
            .await
            .map_err(|err| self.refused_item(key, err, STALE_OR_CLOSED))
    }

    /// `POST` of `body` to the item with `key`'s `turn`: send it to an agent.
    pub async fn send_item(&self, typed: &str, key: &str, body: &SendToAgentDto) -> Result<Fetched<ItemDto>, CliError> {
        let hint = format!(
            "run the same command again with --accept-heap to add {} to your default heaps and send",
            self.heap
        );
        self.post_to_item(typed, key, "turn", body)
            .await
            .map_err(|err| self.not_agents(err, hint))
    }

    /// `err` as [`CliError::HeapNotAgents`] for this heap, with `hint`, when it is the server's `heap_not_agents`.
    pub(in crate::commands) fn not_agents(&self, err: CliError, hint: String) -> CliError {
        match err {
            CliError::Client(refused) if refused.has_code(&["heap_not_agents"]) => CliError::HeapNotAgents {
                heap: self.heap.to_string(),
                hint,
                refused,
            },
            other => other,
        }
    }

    /// `DELETE` of the item with `key`'s `turn`: take it back from the agent that has it. It takes no version.
    pub async fn take_back_item(&self, typed: &str, key: &str) -> Result<Fetched<ItemDto>, CliError> {
        self.client
            .delete(&self.path(&["items", key, "turn"]))
            .await
            .map_err(|err| self.missing_item(typed, err))
    }

    /// `PATCH` of `body` to the item with `key`, which is at `version`. A stale or closed item's refusal names the
    /// item as `team/heap/key`, so the hint built from it works whatever heap is the default and is safe to paste.
    pub async fn patch_item(
        &self,
        key: &str,
        version: u32,
        body: &(impl Serialize + ?Sized),
    ) -> Result<Fetched<ItemDto>, CliError> {
        self.client
            .patch(&self.path(&["items", key]), body, version)
            .await
            .map_err(|err| self.refused_item(key, err, STALE_OR_CLOSED))
    }

    /// `err`, with a `404` reported as the item `typed` not being in the heap. The heap may also not be the caller's,
    /// which the server doesn't tell apart.
    pub(in crate::commands) fn missing_item(&self, typed: &str, err: ClientError) -> CliError {
        if err.is_not_found() {
            CliError::NoSuchItem {
                name: typed.to_owned(),
                heap: self.heap.to_string(),
                source: err,
            }
        } else {
            err.into()
        }
    }

    /// `err`, with a refusal of one of `codes` reported with the item's name as `team/heap/key`.
    pub(in crate::commands) fn refused_item(&self, key: &str, err: ClientError, codes: &[&str]) -> CliError {
        if err.has_code(codes) {
            CliError::ItemRefused {
                name: format!("{}/{key}", self.heap),
                source: err,
            }
        } else {
            err.into()
        }
    }
}

/// The refusals of a write to an item that changed since it was read, or that is closed.
pub(in crate::commands) const STALE_OR_CLOSED: &[&str] = &["version_conflict", "item_closed"];

/// Where an item is: the heap it named itself, or the heap to look up for its key.
pub(in crate::commands) enum HeapSpot<'a> {
    Known(HeapHandle),
    Named(HeapName<'a>),
}

impl HeapSpot<'_> {
    pub async fn resolve(self, client: &ApiClient) -> Result<HeapHandle, CliError> {
        match self {
            Self::Known(handle) => Ok(handle),
            Self::Named(name) => resolve_heap_handle(name, client).await,
        }
    }
}

/// The item a command named, found without asking the server.
pub(in crate::commands) struct ItemLocation<'a> {
    pub key: String,
    pub heap: HeapSpot<'a>,
}

impl ItemLocation<'_> {
    /// The calls in the item's heap, and the item's key.
    pub async fn open(self, shared: &SharedArgs, app: &App) -> Result<(HeapApi, String), CliError> {
        let client = app.connect(shared).await?;
        let heap = self.heap.resolve(&client).await?;
        Ok((HeapApi { client, heap }, self.key))
    }
}

/// The calls in the heap of the item `typed`, and the item's key: what most commands on an item start with.
pub(in crate::commands) async fn open_item(
    typed: &str,
    heap: &HeapArgs,
    app: &App,
) -> Result<(HeapApi, String), CliError> {
    let at = locate_item(typed, ItemName::parse(typed)?, heap.name.as_deref(), app)?;
    at.open(&heap.shared, app).await
}

/// Where the item is that the step, question or document `part` is of, found as [`locate_item`] does.
pub(in crate::commands) fn locate_part<'a>(
    part: &PartName,
    heap: &'a HeapArgs,
    app: &'a App,
) -> Result<ItemLocation<'a>, CliError> {
    locate_item(&part.item_typed, part.item.clone(), heap.name.as_deref(), app)
}

/// Where the item `typed` is. A key is in the current heap; a path or link names its own heap, which beats the
/// environment and the config file, but not a different `--heap`.
pub(in crate::commands) fn locate_item<'a>(
    typed: &str,
    item: ItemName,
    heap_flag: Option<&'a str>,
    app: &'a App,
) -> Result<ItemLocation<'a>, CliError> {
    match item {
        ItemName::Key(key) => Ok(ItemLocation {
            key,
            heap: HeapSpot::Named(named_heap(heap_flag, app)?),
        }),
        ItemName::Full { heap, key } => {
            if let Some(flag) = heap_flag
                && is_other_heap(&heap, HeapName::parse(flag)?)
            {
                return Err(UsageError::ItemInOtherHeap {
                    item: typed.to_owned(),
                    item_heap: heap.to_string(),
                    flag_heap: flag.to_owned(),
                }
                .into());
            }
            Ok(ItemLocation {
                key,
                heap: HeapSpot::Known(heap),
            })
        }
    }
}

/// Whether `named` isn't `heap`. A bare slug is the same heap if the slugs match.
pub(in crate::commands) fn is_other_heap(heap: &HeapHandle, named: HeapName<'_>) -> bool {
    match named {
        HeapName::Full { team, heap: slug } => team != heap.team || slug != heap.heap,
        HeapName::Bare(slug) => slug != heap.heap,
    }
}

/// A step or document as a flag takes it beside the item it is of: a bare number, or a name.
pub(crate) enum PartRef {
    Number(u32),
    Named {
        kind: PartKind,
        typed: String,
        name: PartName,
    },
}

impl PartRef {
    pub(crate) fn parse(kind: PartKind, raw: &str) -> Result<Self, LookupError> {
        if raw.bytes().all(|byte| byte.is_ascii_digit()) {
            let number = match kind {
                // A document's bare number may start with zeros.
                PartKind::Document => raw.parse::<u32>().ok().filter(|number| *number > 0),
                PartKind::Step | PartKind::Question => StepNumber::parse(raw).map(StepNumber::get),
            };
            return number.map(Self::Number).ok_or_else(|| kind.malformed(raw));
        }
        Ok(Self::Named {
            kind,
            typed: raw.to_owned(),
            name: PartName::parse(kind, raw)?,
        })
    }

    /// The part's number, once it's known to be a part of the item `item` (as typed), found at `at`. Checked from the
    /// command line alone, before any request, as `locate_item` checks `--heap`.
    pub(in crate::commands) fn number_in(&self, item: &str, at: &ItemLocation<'_>) -> Result<u32, UsageError> {
        match self {
            Self::Number(number) => Ok(*number),
            Self::Named { name, .. } if names_item(&name.item, at) => Ok(name.number),
            Self::Named { kind, typed, .. } => {
                let (part, item) = (typed.clone(), item.to_owned());
                Err(match kind {
                    PartKind::Document => UsageError::DocumentInOtherItem { document: part, item },
                    PartKind::Step | PartKind::Question => UsageError::StepInOtherItem { step: part, item },
                })
            }
        }
    }
}

/// Whether `name`, an item as typed, is the item found at `at`. Checked from the command line alone, before any
/// request: a bare heap slug is the same heap if the slugs match.
fn names_item(name: &ItemName, at: &ItemLocation<'_>) -> bool {
    match name {
        ItemName::Key(other) => *other == at.key,
        ItemName::Full {
            heap: other_heap,
            key: other,
        } => {
            *other == at.key
                && match &at.heap {
                    HeapSpot::Known(heap) => other_heap == heap,
                    HeapSpot::Named(named) => !is_other_heap(other_heap, *named),
                }
        }
    }
}

/// The due time `raw` stands for: a date is a firm deadline; anything else is a rough choice, looked up in the
/// server's `GET /due-choices`.
pub(super) async fn resolve_due(raw: &str, client: &ApiClient) -> Result<DueInputDto, CliError> {
    match DueWhen::parse(raw) {
        DueWhen::Date(date) => Ok(due_on(&date)),
        DueWhen::Rough(typed) => {
            let choices = client.get::<DueChoicesDto>(&["due-choices"], NO_QUERY).await?;
            Ok(match_due_choice(&typed, &choices.value)?)
        }
    }
}

/// The help for `--due`, naming every rough choice the way it's typed, `next-week`, so an agent reading the guide
/// needn't guess one. The labels are the shared rule's, not a copy, since help is read offline; the dates and the match
/// still come from the server's list.
pub(super) fn describe_due_flag() -> String {
    let choices: Vec<String> = domain::due::list_due_choice_labels()
        .into_iter()
        .map(|label| label.replace(' ', "-"))
        .collect();
    format!("When: a date, YYYY-MM-DD, or a rough choice: {}", choices.join(", "))
}

/// The IDs of the tags `--tag` names, to put on an item. With `create`, the names no tag has too, each checked to be
/// one a tag can have; without it, such a name is refused.
pub(super) fn tags_to_put_on(
    names: &[String],
    create: bool,
    tags: &TagListDto,
    heap: &HeapHandle,
) -> Result<(Vec<Uuid>, Vec<String>), CliError> {
    if !create {
        let found = resolve_tags(names, tags, heap).map_err(LookupError::offering_add)?;
        return Ok((found, Vec::new()));
    }
    let (found, missing) = resolve_tags_or_missing(names, tags, heap);
    check_tag_names(&missing)?;
    Ok((found, missing))
}

/// Adds each of `names` as a tag of the heap, one at a time in order, and gives the new tags. Each is told on stderr,
/// but not with `--json`. When one can't be added the tags added before stay, and a note names those left, with
/// `failed_what`, what then didn't happen to the item.
pub(super) async fn add_missing_tags(
    names: &[String],
    failed_what: &str,
    api: &HeapApi,
    out: &mut Output,
) -> Result<Vec<TagDto>, CliError> {
    let mut added = Vec::with_capacity(names.len());
    let mut failure = None;
    for (done, name) in names.iter().enumerate() {
        let body = CreateTagDto {
            name: name.clone(),
            description: None,
            color: None,
        };
        match api.post::<TagDto>(&["tags"], &body).await {
            Ok(tag) => added.push(tag.value),
            Err(error) => {
                failure = Some((&names[done..], error));
                break;
            }
        }
    }
    if out.mode() != Mode::Json {
        for tag in &added {
            out.note(&format!("Added tag \"{}\".", tag.name))?;
        }
        if let Some((left, _)) = &failure {
            out.note(&tags_not_added_note(left, failed_what))?;
        }
    }
    match failure {
        Some((_, error)) => Err(error),
        None => Ok(added),
    }
}

/// The note for tags `left` unadded: `failed_what` is what didn't happen to the item.
fn tags_not_added_note(left: &[String], failed_what: &str) -> String {
    let quoted: Vec<String> = left.iter().map(|name| format!("\"{name}\"")).collect();
    let noun = if quoted.len() == 1 { "tag" } else { "tags" };
    format!("Couldn't add the {noun} {}, so {failed_what}.", quoted.join(", "))
}

/// Refuses a name no tag can have, before anything is written.
fn check_tag_names(names: &[String]) -> Result<(), UsageError> {
    for name in names {
        TagName::parse(name).map_err(|err| UsageError::BadNewTag {
            name: name.clone(),
            reason: err.to_string(),
        })?;
    }
    Ok(())
}

/// `ids` without repeats, in the order they first appear.
pub(in crate::commands) fn dedupe(ids: Vec<Uuid>) -> Vec<Uuid> {
    let mut seen = Vec::with_capacity(ids.len());
    for id in ids {
        if !seen.contains(&id) {
            seen.push(id);
        }
    }
    seen
}

/// The tag IDs `current` with `added` after them and `removed` taken out. Tags already there keep their order, new
/// ones come in the order given, and none repeats. Shared by the commands that take `--tag` and `--untag`.
pub(in crate::commands) fn merge_tag_ids(
    current: impl IntoIterator<Item = Uuid>,
    added: Vec<Uuid>,
    removed: &[Uuid],
) -> Vec<Uuid> {
    dedupe(
        current
            .into_iter()
            .chain(added)
            .filter(|id| !removed.contains(id))
            .collect(),
    )
}

/// Titles longer than this are cut short in a table, so the columns after them stay on screen.
pub(super) const TITLE_WIDTH: usize = 60;

/// `team/heap`, the name every item command takes for a heap.
pub(super) fn heap_label(heap: &ItemHeapDto) -> String {
    format!("{}/{}", heap.team_slug, heap.slug)
}

/// ` · with Ada's agent` when the item is in an agent's hands, to follow its state as in `Open · with Ada's agent`
/// (` · with an agent` when the holder isn't known); empty when it has no open turn.
pub(super) fn with_holder_text(item: &ItemDto) -> String {
    match (item.agent_state, &item.holder) {
        (AgentStateDto::None, _) => String::new(),
        (_, Some(holder)) => format!(" · with {}'s agent", holder.display_name),
        (_, None) => " · with an agent".to_owned(),
    }
}

/// Effort and impact as `S/M`, with `-` for one that's unset.
pub(super) fn sizes_text(effort: Option<SizeDto>, impact: Option<SizeDto>) -> String {
    let size = |size: Option<SizeDto>| size.map_or("-", SizeDto::label);
    format!("{}/{}", size(effort), size(impact))
}

pub(super) fn due_cell(item: &ItemDto) -> Cell {
    match &item.due {
        Some(due) if due.overdue => Cell::toned(due.label.clone(), Tone::Alert),
        Some(due) => Cell::new(due.label.clone()),
        None => Cell::default(),
    }
}

pub(super) fn tags_text(item: &ItemDto) -> String {
    item.tags
        .iter()
        .map(|tag| tag.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
pub(crate) mod tests {
    use googletest::prelude::*;
    use serde_json::{Value, json};

    use super::*;

    /// An open task as the server sends one, with `fields` in place of its own.
    pub(crate) fn sample_item(fields: Value) -> googletest::Result<ItemDto> {
        let mut item = json!({
            "id": Uuid::new_v4(), "key": "k3x9a", "heap_id": Uuid::new_v4(), "title": "Rotate the certs",
            "description": null, "kind": "task", "stage": "as_written", "stage_choices": [], "state": "open",
            "blocked_by": null, "need": "expected", "effort": null, "impact": null, "due": null, "tags": [],
            "created_at": 0, "created_label": "today", "created_by": null, "closed_at": null,
            "closed_label": null, "closed_by": null, "closed_group": null, "steps": [], "step_progress": null,
            "version": 1, "allowed_actions": [], "arrives_at": null,
        });
        if let (Some(item), Value::Object(fields)) = (item.as_object_mut(), fields) {
            item.extend(fields);
        }
        Ok(serde_json::from_value(item)?)
    }

    /// An item whose own turn is `agent_state` with `holder`.
    pub(in crate::commands::item) fn held_item(agent_state: &str, holder: Option<&str>) -> googletest::Result<ItemDto> {
        let user = |name: &str| json!({ "id": Uuid::new_v4(), "display_name": name });
        sample_item(json!({ "stage": "defined", "agent_state": agent_state, "holder": holder.map(user) }))
    }

    #[gtest]
    fn the_state_names_whose_agent_has_the_item() -> googletest::Result<()> {
        verify_that!(
            with_holder_text(&held_item("running", Some("Ben"))?),
            eq(" · with Ben's agent")
        )?;
        verify_that!(with_holder_text(&held_item("none", None)?), eq(""))
    }

    #[gtest]
    fn sizes_read_as_their_labels_with_a_dash_for_one_unset() {
        expect_that!(sizes_text(Some(SizeDto::S), Some(SizeDto::Xl)), eq("S/XL"));
        expect_that!(sizes_text(None, Some(SizeDto::L)), eq("-/L"));
        expect_that!(sizes_text(None, None), eq("-/-"));
    }

    #[gtest]
    fn a_heap_flag_is_the_items_heap_when_it_names_it() {
        let heap = HeapHandle {
            team: "ada".to_owned(),
            heap: "personal".to_owned(),
        };

        expect_that!(
            is_other_heap(
                &heap,
                HeapName::Full {
                    team: "ada",
                    heap: "personal"
                }
            ),
            eq(false)
        );
        expect_that!(is_other_heap(&heap, HeapName::Bare("personal")), eq(false));
        expect_that!(
            is_other_heap(
                &heap,
                HeapName::Full {
                    team: "infra",
                    heap: "personal"
                }
            ),
            eq(true)
        );
        expect_that!(is_other_heap(&heap, HeapName::Bare("backlog")), eq(true));
    }

    #[gtest]
    fn repeated_ids_are_kept_once_in_first_seen_order() {
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));

        expect_that!(dedupe(vec![b, a, b, a]), elements_are![eq(&b), eq(&a)]);
    }
}
