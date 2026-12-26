//! The opaque cursor a page of a list hands out: the time and the ID of its last row, where the next page starts.

use std::fmt::Display;

use domain::Timestamp;
use uuid::Uuid;

use crate::ApiError;

pub(crate) fn format_cursor(time: Timestamp, id: impl Display) -> String {
    format!("{}.{id}", time.as_millis())
}

/// Reads back what [`format_cursor`] wrote.
pub(crate) fn parse_cursor(raw: &str) -> Result<(Timestamp, Uuid), ApiError> {
    let parts = raw.split_once('.').and_then(|(millis, id)| {
        let time = millis.parse().ok().and_then(Timestamp::from_millis)?;
        Some((time, Uuid::parse_str(id).ok()?))
    });
    parts.ok_or_else(|| ApiError::BadRequest {
        code: "invalid_cursor",
        detail: "cursor is not one this server issued".to_owned(),
    })
}
