//! The step commands: their args and flows, and what they share.

pub mod add;
pub mod edit;
pub mod move_step;
pub mod state;

use api_types::common::{ItemDto, StepDto};
use api_types::steps::StepPatchDto;

use crate::client::Fetched;
use crate::commands::SharedArgs;
use crate::commands::heap_api::HeapApi;
use crate::commands::item::common::{ItemLocation, PartRef, STALE_OR_CLOSED};
use crate::lookup::{PartKind, PartName};
use crate::{App, CliError};

/// The step that `--after` names, when it was given.
fn parse_after(after: Option<&str>) -> Result<Option<PartRef>, CliError> {
    Ok(after.map(|raw| PartRef::parse(PartKind::Step, raw)).transpose()?)
}

impl HeapApi {
    /// `PATCH` of `body` to step `number` of the item with `key`, which is at `version`. A `404` is the step not
    /// being there. A stale step's or closed item's refusal names the item as `team/heap/key`.
    pub async fn patch_step(
        &self,
        key: &str,
        number: u32,
        version: u32,
        body: &StepPatchDto,
    ) -> Result<Fetched<ItemDto>, CliError> {
        self.client
            .patch(&self.path(&["items", key, "steps", &number.to_string()]), body, version)
            .await
            .map_err(|err| match err {
                err if err.is_not_found() => self.no_such_step(key, number),
                err => self.refused_item(key, err, STALE_OR_CLOSED),
            })
    }

    /// The failure for a step number the item `key` doesn't have.
    fn no_such_step(&self, key: &str, number: u32) -> CliError {
        CliError::NoSuchStep {
            name: format!("{key}.{number}"),
            heap: self.heap.to_string(),
        }
    }
}

/// A step a command changes, as it was read with its item.
pub(super) struct ReadStep {
    pub api: HeapApi,
    /// The item's key.
    pub key: String,
    /// The item, but its steps: the one step is taken out of them.
    pub item: Fetched<ItemDto>,
    pub step: StepDto,
}

impl ReadStep {
    /// Reads the step `name`, whose item is at `at`: the read gives the version a write needs.
    pub async fn read(name: &PartName, at: ItemLocation<'_>, shared: &SharedArgs, app: &App) -> Result<Self, CliError> {
        let (api, key) = at.open(shared, app).await?;
        let mut item = api.get_item(&name.item_typed, &key).await?;
        let steps = item.value.steps.take().unwrap_or_default();
        let step = steps
            .into_iter()
            .find(|step| step.number == name.number)
            .ok_or_else(|| api.no_such_step(&key, name.number))?;
        Ok(Self { api, key, item, step })
    }

    /// Changes the step with `patch`, and gives the item after it.
    pub async fn patch(&self, patch: &StepPatchDto) -> Result<Fetched<ItemDto>, CliError> {
        self.api
            .patch_step(&self.key, self.step.number, self.step.version, patch)
            .await
    }

    /// The step in `changed`, the item after a change.
    pub fn now<'a>(&'a self, changed: &'a ItemDto) -> &'a StepDto {
        find_step(changed, self.step.number).unwrap_or(&self.step)
    }
}

/// Step `number` of `item`, if it has one. Only a single-item response carries steps; a list row has `null`.
fn find_step(item: &ItemDto, number: u32) -> Option<&StepDto> {
    item.steps.iter().flatten().find(|step| step.number == number)
}

/// A step's name: its item's key and its number, as `k3x9a.3`.
pub(super) fn step_name(item: &ItemDto, step: &StepDto) -> String {
    format!("{}.{}", item.key, step.number)
}
