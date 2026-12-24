//! Mapping a JSON value to the form a field is stored in, by the kind its declaration gives.
//!
//! Only the mapping is done here, and a shape that TOML couldn't hold as the kind is refused. Whether the value is
//! valid for its declaration is decided afterwards by reading it back.

use crate::apply::ApplyRefusal;
use crate::decl::{FieldDecl, FieldKind};
use crate::edit::EditRef;
use crate::graph::Ref;
use crate::input::{FieldValue, Number};
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::Value;

/// The value of a field of this declaration, as it is stored. A many field takes an array.
pub(crate) fn convert(decl: &FieldDecl, json: &Value, field: &str) -> Result<FieldValue, ApplyRefusal> {
    if !decl.many {
        return convert_one(decl, json, field);
    }
    let Value::Array(items) = json else {
        return Err(mismatch(field, "an array", json));
    };
    let items = items.iter().map(|item| convert_one(decl, item, field));
    Ok(FieldValue::Many(items.collect::<Result<_, _>>()?))
}

/// One value of a field, whether or not the field is many.
pub(crate) fn convert_one(decl: &FieldDecl, json: &Value, field: &str) -> Result<FieldValue, ApplyRefusal> {
    match decl.kind {
        FieldKind::Text | FieldKind::Url | FieldKind::Choice => text(json, field).map(FieldValue::Text),
        FieldKind::Number => number(json, field),
        FieldKind::Boolean => json
            .as_bool()
            .map(FieldValue::Boolean)
            .ok_or_else(|| mismatch(field, "a boolean", json)),
        FieldKind::Date => {
            let date = text(json, field)?;
            if !is_date(&date) {
                return Err(ApplyRefusal::invalid_value(format!(
                    "{field}: {date:?} is not a date, which is YYYY-MM-DD"
                )));
            }
            Ok(FieldValue::Date(date))
        }
        FieldKind::Datetime => {
            let datetime = text(json, field)?;
            if !is_datetime_with_offset(&datetime) {
                return Err(ApplyRefusal::invalid_value(format!(
                    "{field}: {datetime:?} is not a date and time with an offset, such as 2026-12-01T09:30:00Z"
                )));
            }
            Ok(FieldValue::Datetime(datetime))
        }
        FieldKind::Link => link(json, field),
        FieldKind::Source => source(json, field),
        FieldKind::Group => group(decl, json, field),
    }
}

/// A value with no declaration to go by, mapped by its JSON type. It is how an undeclared entry of a group is kept.
pub(crate) fn infer(json: &Value, field: &str) -> Result<FieldValue, ApplyRefusal> {
    match json {
        Value::String(text) => Ok(FieldValue::Text(text.clone())),
        Value::Number(_) => number(json, field),
        Value::Bool(flag) => Ok(FieldValue::Boolean(*flag)),
        Value::Array(items) => Ok(FieldValue::Many(
            items.iter().map(|item| infer(item, field)).collect::<Result<_, _>>()?,
        )),
        Value::Object(entries) => Ok(FieldValue::Group(
            entries
                .iter()
                .map(|(key, value)| Ok((key.clone(), infer(value, &format!("{field}.{key}"))?)))
                .collect::<Result<_, ApplyRefusal>>()?,
        )),
        Value::Null => Err(mismatch(field, "a value", json)),
    }
}

fn text(json: &Value, field: &str) -> Result<String, ApplyRefusal> {
    json.as_str()
        .map(str::to_owned)
        .ok_or_else(|| mismatch(field, "a string", json))
}

fn number(json: &Value, field: &str) -> Result<FieldValue, ApplyRefusal> {
    let Value::Number(number) = json else {
        return Err(mismatch(field, "a number", json));
    };
    match (number.as_i64(), number.as_f64()) {
        (Some(integer), _) => Ok(FieldValue::Number(Number::Integer(integer))),
        (None, Some(float)) => Ok(FieldValue::Number(Number::Float(float))),
        (None, None) => Err(mismatch(field, "a number", json)),
    }
}

/// A link stored as its ref in text when it has no note, else as a table.
fn link(json: &Value, field: &str) -> Result<FieldValue, ApplyRefusal> {
    let Value::Object(object) = json else {
        return Err(mismatch(field, "a link, {\"to\": Ref, \"note\"?}", json));
    };
    if let Some(unknown) = object.keys().find(|key| !["to", "note"].contains(&key.as_str())) {
        return Err(ApplyRefusal::invalid_value(format!(
            "{field}: a link has `to` and `note`, not {unknown:?}"
        )));
    }
    let to = object
        .get("to")
        .ok_or_else(|| ApplyRefusal::invalid_value(format!("{field}: a link needs `to`")))?;
    let to = EditRef::deserialize(to)
        .map_err(|e| ApplyRefusal::invalid_value(format!("{field}: the link's `to` is not a reference: {e}")))?;
    let to = match to {
        EditRef::Ref(Ref::Path(path)) => path,
        EditRef::Ref(Ref::Id(id)) => format!("id:{id}"),
        EditRef::Unsupported(what) => {
            return Err(ApplyRefusal::unsupported(format!(
                "{field}: a link to {what} isn't written yet"
            )));
        }
    };
    let Some(note) = object.get("note") else {
        return Ok(FieldValue::Text(to));
    };
    let note = text(note, &format!("{field}.note"))?;
    Ok(FieldValue::Group(IndexMap::from([
        ("to".to_owned(), FieldValue::Text(to)),
        ("note".to_owned(), FieldValue::Text(note)),
    ])))
}

/// A source: a table of text entries.
fn source(json: &Value, field: &str) -> Result<FieldValue, ApplyRefusal> {
    let Value::Object(object) = json else {
        return Err(mismatch(
            field,
            "a source, {\"at\", \"kind\", \"what\"?, \"when\"?}",
            json,
        ));
    };
    let entries = object
        .iter()
        .map(|(key, value)| Ok((key.clone(), FieldValue::Text(text(value, &format!("{field}.{key}"))?))))
        .collect::<Result<_, ApplyRefusal>>()?;
    Ok(FieldValue::Group(entries))
}

/// A group: each entry by its declaration in the group, an undeclared one by its JSON type.
fn group(decl: &FieldDecl, json: &Value, field: &str) -> Result<FieldValue, ApplyRefusal> {
    let Value::Object(object) = json else {
        return Err(mismatch(field, "an object", json));
    };
    let mut entries = IndexMap::new();
    for (key, value) in object {
        let path = format!("{field}.{key}");
        let converted = match decl.fields.get(key) {
            Some(entry) => convert(entry, value, &path)?,
            None => infer(value, &path)?,
        };
        entries.insert(key.clone(), converted);
    }
    Ok(FieldValue::Group(entries))
}

fn mismatch(field: &str, wanted: &str, json: &Value) -> ApplyRefusal {
    let got = match json {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    };
    ApplyRefusal::invalid_value(format!("{field} takes {wanted}, not {got}"))
}

/// `YYYY-MM-DD`, and a real date.
pub(crate) fn is_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let (Some(year), Some(month), Some(day)) = (digits(&text[..4]), digits(&text[5..7]), digits(&text[8..])) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

/// `YYYY-MM-DDThh:mm:ss`, with fractional seconds if any, then `Z` or `±hh:mm`.
pub(crate) fn is_datetime_with_offset(text: &str) -> bool {
    let Some((date, time)) = text.split_once('T') else {
        return false;
    };
    let (clock, offset) = match time.strip_suffix('Z') {
        Some(clock) => (clock, None),
        None => match time.rfind(['+', '-']) {
            Some(at) => (&time[..at], Some(&time[at + 1..])),
            None => return false,
        },
    };
    is_date(date) && is_clock(clock) && offset.is_none_or(is_offset)
}

fn is_clock(text: &str) -> bool {
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (text, None),
    };
    let parts: Vec<&str> = whole.split(':').collect();
    let [hours, minutes, seconds] = parts.as_slice() else {
        return false;
    };
    let fits = |part: &str, below: u32| part.len() == 2 && digits(part).is_some_and(|n| n < below);
    fits(hours, 24)
        && fits(minutes, 60)
        && fits(seconds, 60)
        && fraction.is_none_or(|f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()))
}

fn is_offset(text: &str) -> bool {
    let Some((hours, minutes)) = text.split_once(':') else {
        return false;
    };
    let fits = |part: &str, below: u32| part.len() == 2 && digits(part).is_some_and(|n| n < below);
    fits(hours, 24) && fits(minutes, 60)
}

fn digits(text: &str) -> Option<u32> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn dates_are_real_dates() {
        expect_that!(is_date("2026-02-28"), eq(true));
        expect_that!(is_date("2028-02-29"), eq(true));
        expect_that!(is_date("2026-02-30"), eq(false));
        expect_that!(is_date("2100-02-29"), eq(false));
        expect_that!(is_date("2026-13-01"), eq(false));
        expect_that!(is_date("2026-1-01"), eq(false));
        expect_that!(is_date("2026-01-01x"), eq(false));
    }

    #[gtest]
    fn datetimes_need_an_offset() {
        expect_that!(is_datetime_with_offset("2026-12-01T09:30:00Z"), eq(true));
        expect_that!(is_datetime_with_offset("2026-12-01T09:30:00.25+05:30"), eq(true));
        expect_that!(is_datetime_with_offset("2026-12-01T09:30:00-08:00"), eq(true));
        expect_that!(is_datetime_with_offset("2026-12-01T09:30:00"), eq(false));
        expect_that!(is_datetime_with_offset("2026-12-01T24:00:00Z"), eq(false));
        expect_that!(is_datetime_with_offset("2026-12-01 09:30:00Z"), eq(false));
        expect_that!(is_datetime_with_offset("2026-12-01T09:30:00+0530"), eq(false));
    }
}
