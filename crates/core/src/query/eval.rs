//! What a record holds for a field, how a value compares with it and the tests of the language.

use super::parse::{Condition, Field, Op, OrderBy, Test, Value};
use super::{QueryOptions, Reach};
use crate::convert::{is_date, is_datetime_with_offset};
use crate::decl::{FieldDecl, FieldKind};
use crate::declare::field_decls;
use crate::graph::{Graph, Node, Ref};
use crate::input::{FieldValue, Number};
use crate::key::key_of;
use crate::order::{SortKey, compare};
use crate::search::words;
use crate::values::{REPLACED_BY, Reader, link};
use crate::view::Level;
use jiff::Timestamp;
use jiff::civil::Date;
use serde_json::Value as Json;
use std::cmp::Ordering;
use std::collections::HashSet;

/// One thing a record holds for a field.
enum Item {
    /// A text, a choice or a url.
    Text(String),
    Number(f64),
    Boolean(bool),
    Date(String),
    Datetime(String),
    Name(String),
    Path(String),
    /// A link, and the record it leads to: none when it leads nowhere, to several records or to another graph.
    Link(Option<usize>),
    /// A group, or an object, by the keys of its entries.
    Group(Vec<(String, Items)>),
    /// Set, and compares with nothing: a local datetime, a time, a blob.
    Opaque,
}

/// What a record holds for a field: its items, and whether they come from a list.
#[derive(Default)]
struct Items {
    list: Vec<Item>,
    many: bool,
}

impl Items {
    fn one(item: Item) -> Items {
        Items {
            list: vec![item],
            many: false,
        }
    }

    fn many(list: Vec<Item>) -> Items {
        Items { list, many: true }
    }

    /// What it orders by: one value, not from a list, of a kind that orders.
    fn sort_key(&self) -> Option<SortKey> {
        let [item] = self.list.as_slice() else {
            return None;
        };
        if self.many {
            return None;
        }
        match item {
            Item::Text(text) | Item::Name(text) | Item::Path(text) => Some(SortKey::Text(text.clone())),
            Item::Number(number) => Some(SortKey::Number(*number)),
            Item::Date(date) => SortKey::of(FieldKind::Date, &Json::from(date.as_str())),
            Item::Datetime(datetime) => SortKey::of(FieldKind::Datetime, &Json::from(datetime.as_str())),
            Item::Boolean(_) | Item::Link(_) | Item::Group(_) | Item::Opaque => None,
        }
    }
}

/// The built-in parts a record has, found before its fields.
const BUILT_IN: [&str; 21] = [
    "name",
    "type",
    "path",
    "aliases",
    "title",
    "id",
    "media",
    "extension",
    "parent",
    "children",
    "related",
    "replaces",
    "replaced_by",
    "origin",
    "sources",
    "content",
    "declares",
    "trait",
    "view",
    "mount",
    "settings",
];

pub(super) struct Eval<'a> {
    graph: &'a Graph,
    reach: &'a Reach,
    options: &'a QueryOptions,
}

impl<'a> Eval<'a> {
    pub(super) fn new(graph: &'a Graph, reach: &'a Reach, options: &'a QueryOptions) -> Eval<'a> {
        Eval { graph, reach, options }
    }

    pub(super) fn holds(&self, idx: usize, condition: &Condition) -> bool {
        match condition {
            Condition::Or(terms) => terms.iter().any(|term| self.holds(idx, term)),
            Condition::And(factors) => factors.iter().all(|factor| self.holds(idx, factor)),
            Condition::Not(inner) => !self.holds(idx, inner),
            Condition::Test(test) => self.test(idx, test),
        }
    }

    /// Puts the records in the order of the fields named, a record without a value last either way, then by path.
    pub(super) fn order(&self, found: &mut Vec<usize>, order: &[OrderBy]) {
        let mut keyed: Vec<(usize, Vec<Option<SortKey>>)> = found
            .iter()
            .map(|&idx| {
                let keys = order.iter().map(|by| self.items(idx, &by.field).sort_key());
                (idx, keys.collect())
            })
            .collect();
        keyed.sort_by(|(a, keys_a), (b, keys_b)| {
            let by_fields = order.iter().zip(keys_a.iter().zip(keys_b)).map(|(by, (key_a, key_b))| {
                match (by.descending, key_a, key_b) {
                    (true, Some(_), Some(_)) => compare(key_a, key_b).reverse(),
                    _ => compare(key_a, key_b),
                }
            });
            by_fields
                .fold(Ordering::Equal, Ordering::then)
                .then_with(|| self.graph.nodes[*a].path.cmp(&self.graph.nodes[*b].path))
        });
        *found = keyed.into_iter().map(|(idx, _)| idx).collect();
    }

    fn test(&self, idx: usize, test: &Test) -> bool {
        let node = &self.graph.nodes[idx];
        match test {
            Test::Compare { field, op, value } => {
                let items = self.items(idx, field);
                items.list.iter().any(|item| self.matches(item, *op, value))
            }
            Test::IsSet(field) => !self.items(idx, field).list.is_empty(),
            Test::Missing(Some(field)) => self.items(idx, field).list.is_empty(),
            Test::Missing(None) => !node.read.missing.is_empty(),
            Test::Link(field, inner) => self
                .items(idx, field)
                .list
                .iter()
                .any(|item| matches!(item, Item::Link(Some(target)) if self.holds(*target, inner))),
            Test::Under(ancestor) => self.reach.is_below(idx, *ancestor),
            Test::Problem(None) => !node.problems.is_empty(),
            Test::Problem(Some(name)) => node.problems.iter().any(|problem| match name.as_str() {
                "error" => problem.level == Level::Error,
                "warning" => problem.level == Level::Warning,
                code => problem.code == code,
            }),
            Test::Text(wanted) => {
                let held: HashSet<String> = node.input.text.iter().flat_map(|text| words(text)).collect();
                !wanted.is_empty() && wanted.iter().all(|word| held.contains(word))
            }
        }
    }

    /// What the record holds for a field: its first segment, then each further one read into groups.
    fn items(&self, idx: usize, field: &Field) -> Items {
        let Some((first, rest)) = field.0.split_first() else {
            return Items::default();
        };
        let mut items = self.first_segment(idx, first);
        for key in rest {
            items = read_into(items, key);
        }
        items
    }

    /// A built-in part if the key names one, else the record's fields and the inverses by that key.
    fn first_segment(&self, idx: usize, key: &str) -> Items {
        let node = &self.graph.nodes[idx];
        if BUILT_IN.contains(&key) {
            return self.built_in(idx, key);
        }
        let decls = field_decls(node);
        let mut items = match node.input.fields.iter().find(|(name, _)| key_of(name) == key) {
            Some((name, value)) => {
                let decl = decls.get(name.as_str()).map(|decl| decl.as_ref());
                self.read_value(node, value, decl)
            }
            None => {
                let defaulted = decls
                    .iter()
                    .find(|(name, decl)| key_of(name) == key && decl.default.is_some());
                match defaulted {
                    Some((_, decl)) => decl
                        .default
                        .as_ref()
                        .map(|default| self.read_value(node, default, Some(decl.as_ref())))
                        .unwrap_or_default(),
                    None => Items::default(),
                }
            }
        };
        for (_, links) in node.inverses.iter().filter(|(name, _)| key_of(name) == key) {
            items.many = true;
            items
                .list
                .extend(links.iter().map(|(holder, _)| Item::Link(Some(*holder))));
        }
        items
    }

    fn built_in(&self, idx: usize, key: &str) -> Items {
        let node = &self.graph.nodes[idx];
        let input = &node.input;
        let link_to = |plain: &Json| Item::Link(self.graph.link_target(plain, &self.reach.names));
        match key {
            "name" => Items::one(Item::Name(input.name.clone())),
            "type" => Items::one(Item::Name(node.resolved.name.clone())),
            "path" => Items::one(Item::Path(node.path.clone())),
            "aliases" => Items::many(input.aliases.iter().flatten().cloned().map(Item::Path).collect()),
            "title" => Items::one(Item::Text(self.graph.title_of(idx))),
            "id" => optional(input.id.clone().map(Item::Text)),
            "media" => optional(input.blob.as_ref().map(|blob| Item::Text(blob.media_type.clone()))),
            "extension" => optional(
                input
                    .blob
                    .as_ref()
                    .filter(|blob| !blob.extension.is_empty())
                    .map(|blob| Item::Text(blob.extension.clone())),
            ),
            "parent" => {
                let home = input.home.map(|home| Item::Link(Some(home)));
                let others = node.read.parent.iter().flatten().map(link_to);
                Items::many(home.into_iter().chain(others).collect())
            }
            "children" => Items::many(
                self.reach
                    .children(self.graph, idx, self.options.service)
                    .map(|child| Item::Link(Some(child)))
                    .collect(),
            ),
            "related" => {
                let stored = node.read.related.iter().flatten();
                Items::many(stored.chain(&node.text_links).map(link_to).collect())
            }
            "replaces" => Items::many(node.read.replaces.iter().flatten().map(link_to).collect()),
            "replaced_by" => {
                let newer = node.inverses.get(REPLACED_BY).into_iter().flatten();
                Items::many(newer.map(|(holder, _)| Item::Link(Some(*holder))).collect())
            }
            "origin" => match input.origin.as_ref().filter(|origin| !origin.is_empty()) {
                Some(origin) => {
                    // The parts are field paths, which compare by key as names do.
                    let parts = origin.unconfirmed.iter().cloned().map(Item::Name).collect();
                    let by = origin
                        .by
                        .map(|by| json_items(&serde_json::to_value(by).unwrap_or_default()));
                    Items::one(Item::Group(vec![
                        ("by".to_owned(), by.unwrap_or_default()),
                        ("unconfirmed".to_owned(), Items::many(parts)),
                    ]))
                }
                None => Items::default(),
            },
            "sources" => json_items(&Json::Array(node.read.sources.clone().unwrap_or_default())),
            "content" => optional(input.blob.as_ref().map(|_| Item::Opaque)),
            "declares" => match &input.declares {
                Some(declares) => non_empty(serde_json::to_value(declares).unwrap_or_default()),
                None => Items::default(),
            },
            "trait" => json_part(&input.r#trait),
            "view" => json_part(&input.view),
            "mount" => json_part(&input.mount),
            _ => json_part(&input.settings),
        }
    }

    /// The items of a stored value. A declared field's value counts only when it is valid for the declaration; an
    /// undeclared one counts in the kind it was read as.
    fn read_value(&self, node: &Node, value: &FieldValue, decl: Option<&FieldDecl>) -> Items {
        let mut reader = Reader {
            source_kinds: &node.scope.source_kinds,
            problems: Vec::new(),
        };
        if decl.is_some_and(|decl| reader.read(decl, value, "").is_none()) {
            return Items::default();
        }
        let mut items = Items::default();
        self.collect(node, value, decl, &mut items);
        items
    }

    fn collect(&self, node: &Node, value: &FieldValue, decl: Option<&FieldDecl>, into: &mut Items) {
        let item = match value {
            FieldValue::Many(values) => {
                into.many = true;
                for value in values {
                    self.collect(node, value, decl, into);
                }
                return;
            }
            _ if decl.is_some_and(|decl| decl.kind == FieldKind::Link) => {
                let plain = link(value);
                Item::Link(plain.and_then(|plain| self.graph.link_target(&plain, &self.reach.names)))
            }
            FieldValue::Text(text) => Item::Text(text.clone()),
            FieldValue::Number(Number::Integer(number)) => Item::Number(*number as f64),
            FieldValue::Number(Number::Float(number)) => Item::Number(*number),
            FieldValue::Boolean(flag) => Item::Boolean(*flag),
            FieldValue::Date(date) => Item::Date(date.clone()),
            FieldValue::Datetime(datetime) => Item::Datetime(datetime.clone()),
            FieldValue::LocalDatetime(_) | FieldValue::Time(_) => Item::Opaque,
            FieldValue::Group(entries) => {
                let mut group: Vec<(String, Items)> = entries
                    .iter()
                    .map(|(name, value)| {
                        let entry_decl = decl.and_then(|decl| decl.fields.get(name));
                        (key_of(name), self.read_value(node, value, entry_decl))
                    })
                    .collect();
                let missing = decl
                    .iter()
                    .flat_map(|decl| &decl.fields)
                    .filter(|(name, _)| !entries.contains_key(name.as_str()));
                for (name, entry_decl) in missing {
                    if let Some(default) = &entry_decl.default {
                        group.push((key_of(name), self.read_value(node, default, Some(entry_decl))));
                    }
                }
                Item::Group(group)
            }
        };
        into.list.push(item);
    }

    /// Whether a value, read in the item's kind, compares to it. A value that can't be read doesn't match.
    fn matches(&self, item: &Item, op: Op, value: &Value) -> bool {
        let literal = value.text.as_deref();
        match item {
            Item::Text(text) => literal.is_some_and(|value| matches_text(text, op, value)),
            Item::Name(name) => literal.is_some_and(|value| match op {
                Op::Eq | Op::Ne => relation_holds(op, key_of(name).cmp(&key_of(value))),
                _ => matches_text(name, op, value),
            }),
            Item::Path(path) => literal.is_some_and(|value| match op {
                Op::Eq | Op::Ne => relation_holds(op, path_keys(path).cmp(&path_keys(value))),
                _ => matches_text(path, op, value),
            }),
            Item::Number(number) => literal
                .and_then(|value| value.parse::<f64>().ok())
                .and_then(|value| number.partial_cmp(&value))
                .is_some_and(|ordering| relation_holds(op, ordering)),
            Item::Boolean(flag) => match (literal, op) {
                (Some("true"), Op::Eq | Op::Ne) => relation_holds(op, flag.cmp(&true)),
                (Some("false"), Op::Eq | Op::Ne) => relation_holds(op, flag.cmp(&false)),
                _ => false,
            },
            Item::Date(date) => {
                let item = parse_date(date);
                let wanted = match &value.when {
                    Some(when) => Some(when.date()),
                    None => literal.and_then(parse_date),
                };
                item.zip(wanted)
                    .is_some_and(|(item, wanted)| relation_holds(op, item.cmp(&wanted)))
            }
            Item::Datetime(datetime) => {
                let item = datetime.parse::<Timestamp>().ok();
                item.zip(self.instant(value))
                    .is_some_and(|(item, wanted)| relation_holds(op, item.cmp(&wanted)))
            }
            Item::Link(Some(target)) => {
                let resolve = || self.graph.resolve(&Ref::parse(literal?)).ok();
                value.record.get_or_init(resolve).is_some_and(|wanted| match op {
                    Op::Eq => wanted == *target,
                    Op::Ne => wanted != *target,
                    _ => false,
                })
            }
            Item::Link(None) | Item::Group(_) | Item::Opaque => false,
        }
    }

    /// A value read as an instant: a datetime with an offset, a date as the start of that day in the caller's
    /// zone, `today` and `now`.
    fn instant(&self, value: &Value) -> Option<Timestamp> {
        if let Some(when) = &value.when {
            return Some(when.timestamp());
        }
        let text = value.text.as_deref()?;
        if is_datetime_with_offset(text) {
            return text.parse().ok();
        }
        let start = parse_date(text)?.to_zoned_datetime(self.options.now.time_zone().clone());
        Some(start.ok()?.timestamp())
    }
}

fn optional(item: Option<Item>) -> Items {
    Items {
        list: item.into_iter().collect(),
        many: false,
    }
}

/// The parts that are stored as JSON, read into by key.
fn json_part(part: &Option<Json>) -> Items {
    part.as_ref().map(json_items).unwrap_or_default()
}

/// An object with no entry isn't set.
fn non_empty(value: Json) -> Items {
    match value {
        Json::Object(entries) if entries.is_empty() => Items::default(),
        other => json_items(&other),
    }
}

/// JSON read as items: a string is a text, numbers and booleans are themselves, an array gives each element and an
/// object is a group.
fn json_items(value: &Json) -> Items {
    match value {
        Json::Null => Items::default(),
        Json::String(text) => Items::one(Item::Text(text.clone())),
        Json::Number(number) => Items::one(Item::Number(number.as_f64().unwrap_or_default())),
        Json::Bool(flag) => Items::one(Item::Boolean(*flag)),
        Json::Array(elements) => Items::many(elements.iter().flat_map(|element| json_items(element).list).collect()),
        Json::Object(entries) => {
            let group = entries.iter().map(|(name, value)| (key_of(name), json_items(value)));
            Items::one(Item::Group(group.collect()))
        }
    }
}

/// The entries with this key of the groups among the items.
fn read_into(items: Items, key: &str) -> Items {
    let mut found = Items {
        list: Vec::new(),
        many: items.many,
    };
    for item in items.list {
        let Item::Group(entries) = item else {
            continue;
        };
        for (_, entry) in entries.into_iter().filter(|(entry_key, _)| entry_key == key) {
            found.many |= entry.many;
            found.list.extend(entry.list);
        }
    }
    found
}

fn parse_date(text: &str) -> Option<Date> {
    if !is_date(text) {
        return None;
    }
    text.parse().ok()
}

/// A path's segments by key.
fn path_keys(path: &str) -> Vec<String> {
    path.trim_matches('/').split('/').map(key_of).collect()
}

/// Text compared as written: exact, by code point, or holding the value ignoring case.
fn matches_text(text: &str, op: Op, value: &str) -> bool {
    match op {
        Op::Contains => {
            let fold = caseless::default_case_fold_str;
            fold(text).contains(&fold(value))
        }
        _ => relation_holds(op, text.cmp(value)),
    }
}

/// Whether the item, compared with the value, is in the relation the operator says. `~` isn't one.
fn relation_holds(op: Op, ordering: Ordering) -> bool {
    match op {
        Op::Eq => ordering == Ordering::Equal,
        Op::Ne => ordering != Ordering::Equal,
        Op::Lt => ordering == Ordering::Less,
        Op::Le => ordering != Ordering::Greater,
        Op::Gt => ordering == Ordering::Greater,
        Op::Ge => ordering != Ordering::Less,
        Op::Contains => false,
    }
}
