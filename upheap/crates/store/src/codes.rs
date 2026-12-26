//! Conversions between domain values and their stored form. Stored strings are stable and never renamed.

use domain::handle::{Handle, ItemKey};
use domain::validation::Field;
use domain::weight::Weight;
use domain::{Timestamp, Version};
use uuid::Uuid;

use crate::StoreError;

/// Most IDs in one `IN (…)` list, well under every backend's limit on bound parameters.
pub(crate) const IN_LIST_CHUNK: usize = 500;

/// Reads a column as a typed value, reporting the row as corrupt if it doesn't parse.
pub(crate) struct RowReader<'a> {
    pub table: &'static str,
    pub id: &'a str,
}

impl<'a> RowReader<'a> {
    pub fn new(table: &'static str, id: &'a str) -> Self {
        Self { table, id }
    }

    /// A stored ID as a typed one.
    pub fn id<T: From<Uuid>>(&self, raw: &str) -> Result<T, StoreError> {
        self.uuid(raw).map(T::from)
    }

    pub fn optional_id<T: From<Uuid>>(&self, raw: Option<&str>) -> Result<Option<T>, StoreError> {
        raw.map(|raw| self.id(raw)).transpose()
    }

    /// A stored code as the value `from_code` finds for it. `what` names the column in the problem.
    pub fn code<T>(&self, what: &str, raw: &str, from_code: impl Fn(&str) -> Option<T>) -> Result<T, StoreError> {
        from_code(raw).ok_or_else(|| self.corrupt(format!("unknown {what} {raw:?}")))
    }

    /// A stored positive number as the number type `make` builds.
    pub fn positive<T>(&self, what: &str, raw: i32, make: impl Fn(u32) -> Option<T>) -> Result<T, StoreError> {
        u32::try_from(raw)
            .ok()
            .and_then(make)
            .ok_or_else(|| self.corrupt(format!("{what} {raw} is not positive")))
    }

    pub fn not_negative(&self, what: &str, raw: i32) -> Result<u32, StoreError> {
        u32::try_from(raw).map_err(|_| self.corrupt(format!("{what} {raw} is negative")))
    }

    /// What a domain type made of a stored value, reporting its refusal as the row's problem.
    pub fn parsed<T, E: ToString>(&self, parsed: Result<T, E>) -> Result<T, StoreError> {
        parsed.map_err(|e| self.corrupt(e.to_string()))
    }

    /// A nullable text column, read by a `parse` that answers `None` for a blank text.
    pub fn optional_text<T, E: ToString>(
        &self,
        raw: Option<&str>,
        parse: impl Fn(&str) -> Result<Option<T>, E>,
    ) -> Result<Option<T>, StoreError> {
        raw.map_or(Ok(None), |raw| self.parsed(parse(raw)))
    }

    pub fn uuid(&self, raw: &str) -> Result<Uuid, StoreError> {
        Uuid::parse_str(raw).map_err(|_| self.corrupt(format!("invalid UUID {raw:?}")))
    }

    pub fn timestamp(&self, millis: i64) -> Result<Timestamp, StoreError> {
        Timestamp::from_millis(millis).ok_or_else(|| self.corrupt(format!("timestamp {millis} out of range")))
    }

    pub fn optional_timestamp(&self, millis: Option<i64>) -> Result<Option<Timestamp>, StoreError> {
        millis.map(|m| self.timestamp(m)).transpose()
    }

    pub fn version(&self, raw: i32) -> Result<Version, StoreError> {
        self.positive("version", raw, |raw| (raw >= 1).then(|| Version::new(raw)))
    }

    pub fn weight(&self, raw: i32) -> Result<Weight, StoreError> {
        Weight::parse(raw.into()).map_err(|_| self.corrupt(format!("weight {raw} out of range")))
    }

    pub fn handle(&self, raw: &str) -> Result<Handle, StoreError> {
        Handle::parse(raw, Field::Slug).map_err(|_| self.corrupt(format!("invalid handle {raw:?}")))
    }

    pub fn item_key(&self, raw: &str) -> Result<ItemKey, StoreError> {
        ItemKey::parse(raw).map_err(|_| self.corrupt(format!("invalid item key {raw:?}")))
    }

    pub fn corrupt(&self, problem: String) -> StoreError {
        StoreError::corrupt(self.table, self.id, problem)
    }
}

/// The stored form of a version. Versions that don't fit an `INT` can't come from a valid row.
pub(crate) fn version_to_db(version: Version, table: &'static str, id: &str) -> Result<i32, StoreError> {
    number_to_db(version.get(), "version", table, id)
}

/// The stored form of a number that `what` names, of the row `id` of `table`.
pub(crate) fn number_to_db(number: u32, what: &str, table: &'static str, id: &str) -> Result<i32, StoreError> {
    i32::try_from(number).map_err(|_| StoreError::corrupt(table, id, format!("{what} overflow")))
}

pub(crate) fn id_to_db(id: impl Into<Uuid>) -> String {
    id.into().hyphenated().to_string()
}

pub(crate) fn ids_to_db<I: Copy + Into<Uuid>>(ids: &[I]) -> Vec<String> {
    ids.iter().map(|id| id_to_db(*id)).collect()
}
