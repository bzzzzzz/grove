//! Ordering children by a field of theirs.

use crate::decl::FieldKind;
use serde_json::Value;
use std::cmp::Ordering;

/// What a child's value of the ordering field compares as. Different kinds compare by kind, numbers first.
#[derive(Debug, Clone, PartialEq, PartialOrd)]
pub enum SortKey {
    Number(f64),
    /// Seconds since the epoch.
    Time(i64),
    Text(String),
}

impl SortKey {
    /// The key of a valid plain value of a field of this kind, or `None` for a kind that doesn't order.
    pub fn of(kind: FieldKind, value: &Value) -> Option<SortKey> {
        match kind {
            FieldKind::Number => value.as_f64().map(SortKey::Number),
            FieldKind::Date | FieldKind::Datetime => value.as_str().and_then(epoch_seconds).map(SortKey::Time),
            FieldKind::Text | FieldKind::Url | FieldKind::Choice => value.as_str().map(|s| SortKey::Text(s.to_owned())),
            _ => None,
        }
    }
}

/// Compares two optional keys, a missing one last.
pub fn compare(a: &Option<SortKey>, b: &Option<SortKey>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => a.partial_cmp(b).unwrap_or(Ordering::Equal),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// Seconds since the epoch of `YYYY-MM-DD`, or of `YYYY-MM-DDTHH:MM:SS[.fraction]` with a `Z` or `+HH:MM` offset.
fn epoch_seconds(text: &str) -> Option<i64> {
    let (date, rest) = match text.split_once(['T', 't', ' ']) {
        Some((date, rest)) => (date, Some(rest)),
        None => (text, None),
    };
    let mut parts = date.splitn(3, '-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    let days = days_from_civil(year, month, day);
    let Some(time) = rest else {
        return Some(days * 86_400);
    };
    let (clock, offset) = match time.find(['Z', 'z', '+', '-']) {
        Some(at) => (&time[..at], &time[at..]),
        None => (time, ""),
    };
    let mut fields = clock.splitn(3, ':');
    let hours: i64 = fields.next()?.parse().ok()?;
    let minutes: i64 = fields.next()?.parse().ok()?;
    let seconds: i64 = fields.next()?.split('.').next()?.parse().ok()?;
    let shift = match offset.split_at_checked(1) {
        Some(("+" | "-", hm)) => {
            let (h, m) = hm.split_once(':')?;
            let magnitude = h.parse::<i64>().ok()? * 3600 + m.parse::<i64>().ok()? * 60;
            if offset.starts_with('-') { -magnitude } else { magnitude }
        }
        _ => 0,
    };
    Some(days * 86_400 + hours * 3600 + minutes * 60 + seconds - shift)
}

/// Days since 1970-01-01 of a civil date.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn dates_and_datetimes_compare_chronologically() {
        expect_eq!(epoch_seconds("1970-01-02"), Some(86_400));
        expect_eq!(epoch_seconds("1970-01-01T01:00:00+01:00"), Some(0));
        expect_eq!(epoch_seconds("1970-01-01T00:00:00Z"), Some(0));
        expect_eq!(epoch_seconds("1970-01-01T00:00:00.5-02:00"), Some(7_200));
    }
}
