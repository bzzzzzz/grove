//! What declarations make of each record: its scope, its type, its fields and what it lacks.
//!
//! Computed once at load, from the root down, so each record finds its home parent done.

use crate::decl::{BlobTypes, ChildTypes, Content, FieldDecl, FieldKind, TypeDecl};
use crate::graph::Node;
use crate::input::{BlobInfo, FieldValue};
use crate::order::SortKey;
use crate::pattern::{media_matches, pattern_matches, specificity};
use crate::scope::{self, BUILT_IN_TYPES, Scope};
use crate::values::{REPLACED_BY, RESERVED_KEYS, Reader, StoredLink, collect_links, kept, plain_link};
use crate::view::Problem;
use indexmap::IndexMap;
use serde_json::Value;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// A record's resolved type.
#[derive(Debug, Clone)]
pub struct Resolved {
    pub name: String,
    /// `named`, `rule`, `parent` or `generic`.
    pub from: &'static str,
    /// The node whose declarations gave the type.
    pub declared_at: Option<usize>,
    /// `None` for a generic or built-in type.
    pub decl: Option<Rc<TypeDecl>>,
}

/// A record's stored parts read against the declarations.
#[derive(Debug, Clone, Default)]
pub struct ReadFields {
    pub fields: IndexMap<String, Value>,
    pub defaulted: Vec<String>,
    pub missing: Vec<String>,
    pub sources: Option<Vec<Value>>,
    pub related: Option<Vec<Value>>,
    pub replaces: Option<Vec<Value>>,
    pub parent: Option<Vec<Value>>,
    /// What each valid scalar field orders as, for the parent's `order`.
    pub sort_keys: HashMap<String, SortKey>,
    /// The links stored in `related`, in declared link fields and in groups.
    pub links: Vec<StoredLink>,
}

impl Resolved {
    pub fn generic(is_blob: bool) -> Resolved {
        let name = if is_blob { "blob" } else { "container" };
        Resolved {
            name: name.to_owned(),
            from: "generic",
            declared_at: None,
            decl: None,
        }
    }
}

/// Works out the scope, type and fields of every record, and the problems they bring.
pub fn declare(nodes: &mut [Node]) {
    let declared_anywhere: HashSet<String> = nodes
        .iter()
        .filter_map(|node| node.input.declares.as_ref())
        .flat_map(|d| d.types.keys().cloned())
        .collect();
    for idx in 0..nodes.len() {
        let parent_scope = match nodes[idx].input.home {
            Some(home) => Rc::clone(&nodes[home].scope),
            None => Rc::new(Scope::default()),
        };
        nodes[idx].scope = match &nodes[idx].input.declares {
            Some(declares) => {
                let extended = scope::extend(&parent_scope, idx, declares, &declared_anywhere);
                nodes[idx].rules = extended.rules;
                nodes[idx].problems.extend(extended.problems);
                Rc::new(extended.scope)
            }
            None => parent_scope,
        };
        let (resolved, unknown_type) = resolve_type(nodes, idx);
        nodes[idx].resolved = resolved;
        nodes[idx].problems.extend(unknown_type);
        let (read, problems) = read_record(nodes, idx);
        nodes[idx].read = read;
        nodes[idx].problems.extend(problems);
    }
}

type Found = (Option<usize>, Option<Rc<TypeDecl>>);

fn lookup(scope: &Scope, name: &str) -> Option<Found> {
    if let Some(declared) = scope.types.get(name) {
        return Some((Some(declared.at), Some(Rc::clone(&declared.value))));
    }
    BUILT_IN_TYPES.contains(&name).then_some((None, None))
}

fn resolved_as(name: &str, from: &'static str, (declared_at, decl): Found) -> Resolved {
    Resolved {
        name: name.to_owned(),
        from,
        declared_at,
        decl,
    }
}

/// The spec's "How a record's type is found", on the home path only.
fn resolve_type(nodes: &[Node], idx: usize) -> (Resolved, Option<Problem>) {
    let node = &nodes[idx];
    let blob = node.input.blob.as_ref();
    if let Some(stored) = &node.input.r#type {
        return match lookup(&node.scope, stored) {
            Some(found) => (resolved_as(stored, "named", found), None),
            None => {
                let message = format!("the type {stored:?} is declared nowhere above, so the record reads as generic");
                (
                    Resolved::generic(blob.is_some()),
                    Some(Problem::warning("unknown_type", message).on_field("type")),
                )
            }
        };
    }
    let from_parent = node
        .input
        .home
        .and_then(|home| type_from_parent(&nodes[home], node, blob));
    let resolved = by_rule(nodes, idx)
        .or(from_parent)
        .unwrap_or_else(|| Resolved::generic(blob.is_some()));
    (resolved, None)
}

/// A type matched by a rule of an ancestor, the nearest first.
fn by_rule(nodes: &[Node], idx: usize) -> Option<Resolved> {
    let node = &nodes[idx];
    let mut chain = vec![idx];
    while let Some(home) = nodes[*chain.last()?].input.home {
        chain.push(home);
    }
    for above in 1..chain.len() {
        let Some(rules) = &nodes[chain[above]].rules else {
            continue;
        };
        let segments: Vec<Vec<String>> = chain[..above].iter().rev().map(|&i| segment_keys(&nodes[i])).collect();
        for rule in &rules.match_rules {
            if let Some(media) = &rule.media {
                let fits = node
                    .input
                    .blob
                    .as_ref()
                    .is_some_and(|b| media.iter().any(|m| media_matches(m, &b.media_type)));
                if !fits {
                    continue;
                }
            }
            if pattern_matches(&rule.pattern, &segments)
                && let Some(found) = lookup(&node.scope, &rule.r#type)
            {
                return Some(resolved_as(&rule.r#type, "rule", found));
            }
        }
    }
    None
}

/// The keys a record on a path may be named by: its name's, and for a blob its name's with the extension.
fn segment_keys(node: &Node) -> Vec<String> {
    let mut keys = vec![node.key.clone()];
    if let Some(blob) = &node.input.blob
        && !blob.extension.is_empty()
    {
        keys.push(crate::key::key_of(&format!("{}.{}", node.input.name, blob.extension)));
    }
    keys
}

/// The type the home parent gives its children: its resolved type's `children`, else its `rules.children`.
fn type_from_parent(parent: &Node, node: &Node, blob: Option<&BlobInfo>) -> Option<Resolved> {
    let candidates = [
        parent.resolved.decl.as_ref().and_then(|decl| decl.children.as_ref()),
        parent.rules.as_ref().and_then(|rules| rules.children.as_ref()),
    ];
    candidates.into_iter().flatten().find_map(|children| {
        let name = child_type(children, blob)?;
        lookup(&node.scope, name).map(|found| resolved_as(name, "parent", found))
    })
}

/// The type a `children` declaration gives a child of this shape and media type.
fn child_type<'a>(children: &'a ChildTypes, blob: Option<&BlobInfo>) -> Option<&'a str> {
    let by_shape = match children {
        ChildTypes::Name(name) => return Some(name),
        ChildTypes::ByShape(by_shape) => by_shape,
    };
    let Some(blob) = blob else {
        return by_shape.container.as_deref();
    };
    match by_shape.blob.as_ref()? {
        BlobTypes::Name(name) => Some(name),
        BlobTypes::ByMedia(by_media) => by_media
            .iter()
            .filter_map(|(entry, name)| specificity(entry, &blob.media_type).map(|fit| (fit, name)))
            .max_by_key(|(fit, _)| *fit)
            .map(|(_, name)| name.as_str()),
    }
}

/// The record's stored parts read against what holds at it, and the problems that come of it.
fn read_record(nodes: &[Node], idx: usize) -> (ReadFields, Vec<Problem>) {
    let node = &nodes[idx];
    let input = &node.input;
    let decls = field_decls(node);
    let mut reader = Reader {
        source_kinds: &node.scope.source_kinds,
        problems: Vec::new(),
    };
    // name -> (the value to show, whether it is valid)
    let mut found: IndexMap<String, (Value, bool)> = IndexMap::new();
    for (name, value) in &input.fields {
        // The settings record's own `media` is declared, so it is the one reserved name that is a field.
        if RESERVED_KEYS.contains(&name.as_str()) && !decls.contains_key(name.as_str()) {
            reader.problems.push(invalid_value(name));
            found.insert(name.clone(), (kept(value), false));
            continue;
        }
        let entry = match decls.get(name.as_str()) {
            Some(decl) => match reader.read(decl, value, name) {
                Some(plain) => (plain, true),
                None => {
                    reader.problems.push(invalid_value(name));
                    (kept(value), false)
                }
            },
            None => {
                let message = format!("the field {name:?} is neither built in nor declared here");
                reader
                    .problems
                    .push(Problem::warning("unknown_field", message).on_field(name));
                (kept(value), false)
            }
        };
        found.insert(name.clone(), entry);
    }

    let mut read = ReadFields::default();
    let mut valid: HashSet<String> = HashSet::new();
    for (name, decl) in &decls {
        if let Some((value, is_valid)) = found.shift_remove(*name) {
            if is_valid {
                valid.insert((*name).to_owned());
                read.sort_keys
                    .extend(SortKey::of(decl.kind, &value).map(|key| ((*name).to_owned(), key)));
            }
            read.fields.insert((*name).to_owned(), value);
        } else if let Some(default) = &decl.default {
            let before = reader.problems.len();
            let plain = reader.read(decl, default, name);
            reader.problems.truncate(before);
            if let Some(plain) = plain {
                valid.insert((*name).to_owned());
                read.sort_keys
                    .extend(SortKey::of(decl.kind, &plain).map(|key| ((*name).to_owned(), key)));
                read.defaulted.push((*name).to_owned());
                read.fields.insert((*name).to_owned(), plain);
            }
        }
    }
    read.fields
        .extend(found.into_iter().map(|(name, (value, _))| (name, value)));

    let source = FieldDecl::of_kind(FieldKind::Source);
    let link = FieldDecl::of_kind(FieldKind::Link);
    read.sources = read_part(&mut reader, &mut read.fields, "sources", &source, &input.sources);
    read.related = read_part(&mut reader, &mut read.fields, "related", &link, &input.related);
    read.replaces = read_part(&mut reader, &mut read.fields, "replaces", &link, &input.replaces);
    read.parent = read_part(&mut reader, &mut read.fields, "parent", &link, &input.parent);

    let mut links = Vec::new();
    for (name, decl) in &decls {
        let stored = valid.contains(*name) && !read.defaulted.iter().any(|defaulted| defaulted == name);
        if stored && let Some(plain) = read.fields.get(*name) {
            collect_links(decl, plain, name, &mut links);
        }
    }
    let related = read.related.iter().flatten();
    links.extend(related.filter_map(|plain| plain_link(plain, "related", None, None)));
    let replaces = read.replaces.iter().flatten();
    links.extend(replaces.filter_map(|plain| plain_link(plain, "replaces", None, Some(REPLACED_BY.to_owned()))));
    read.links = links;

    let mut problems = std::mem::take(&mut reader.problems);
    problems.extend(content_problems(node));
    problems.extend(misplaced(nodes, idx));
    if let Some(decl) = &node.resolved.decl {
        read.missing = decl
            .complete
            .iter()
            .filter(|field| !valid.contains(*field))
            .cloned()
            .collect();
        if decl.content == Some(Content::Blob) && input.blob.is_none() {
            read.missing.push("content".to_owned());
        }
    }
    (read, problems)
}

/// Field declarations by name.
pub(crate) type FieldDecls<'a> = IndexMap<&'a str, Cow<'a, FieldDecl>>;

/// The field declarations that hold at a record: the settings fields for the settings record, then its resolved
/// type's fields, then the fields declared in scope above it. The first to name a field wins.
pub(crate) fn field_decls(node: &Node) -> FieldDecls<'_> {
    let mut decls: FieldDecls<'_> = IndexMap::new();
    if node.path == SETTINGS_PATH {
        decls.extend(
            settings_fields()
                .into_iter()
                .map(|(name, decl)| (name, Cow::Owned(decl))),
        );
    }
    if let Some(decl) = &node.resolved.decl {
        decls.extend(
            decl.fields
                .iter()
                .map(|(name, field)| (name.as_str(), Cow::Borrowed(field))),
        );
    }
    for (name, declared) in &node.scope.fields {
        decls.entry(name.as_str()).or_insert(Cow::Borrowed(&declared.value));
    }
    decls
}

/// The path of the settings record, which the graph's own settings are read from.
pub const SETTINGS_PATH: &str = ".service/settings";
/// The settings field that says which link forms are read in text.
pub const LINKS_FIELD: &str = "links";

/// The fields of the settings record. `links` is a many choice of `markdown` and `wikilink`, defaulting to
/// `["markdown"]`; `commit` and `ignore` are read by the files storage. `media` and `graphs` have no effect so far, and
/// are declared so that a real settings file reads cleanly.
fn settings_fields() -> Vec<(&'static str, FieldDecl)> {
    let links = FieldDecl {
        many: true,
        choices: Some(vec!["markdown".to_owned(), "wikilink".to_owned()]),
        default: Some(FieldValue::Many(vec![FieldValue::Text("markdown".to_owned())])),
        ..FieldDecl::of_kind(FieldKind::Choice)
    };
    let ignore = FieldDecl {
        many: true,
        ..FieldDecl::of_kind(FieldKind::Text)
    };
    let open_group = || FieldDecl {
        open: true,
        ..FieldDecl::of_kind(FieldKind::Group)
    };
    vec![
        (LINKS_FIELD, links),
        ("ignore", ignore),
        ("commit", FieldDecl::of_kind(FieldKind::Boolean)),
        ("media", open_group()),
        ("graphs", open_group()),
    ]
}

fn invalid_value(name: &str) -> Problem {
    Problem::warning("invalid_value", format!("the value of {name:?} is invalid for it")).on_field(name)
}

/// A built-in array part, read element by element. An invalid one reads as absent and is kept among the fields.
fn read_part(
    reader: &mut Reader,
    fields: &mut IndexMap<String, Value>,
    name: &str,
    element: &FieldDecl,
    stored: &Option<Vec<FieldValue>>,
) -> Option<Vec<Value>> {
    let items = stored.as_ref()?;
    let read: Option<Vec<Value>> = items.iter().map(|item| reader.read(element, item, name)).collect();
    if read.is_none() {
        reader.problems.push(invalid_value(name));
        fields.insert(name.to_owned(), kept(&FieldValue::Many(items.clone())));
    }
    read
}

/// `unexpected_content`: a blob where the type says none, or of a media type the type doesn't accept.
fn content_problems(node: &Node) -> Option<Problem> {
    let (decl, blob) = (node.resolved.decl.as_ref()?, node.input.blob.as_ref()?);
    let message = if decl.content == Some(Content::None) {
        format!("the type {:?} holds no content", node.resolved.name)
    } else {
        let media = decl.media.as_ref()?;
        if media.iter().any(|entry| media_matches(entry, &blob.media_type)) {
            return None;
        }
        format!("the type {:?} doesn't accept {}", node.resolved.name, blob.media_type)
    };
    Some(Problem::warning("unexpected_content", message))
}

/// `misplaced`: the type may not sit under the home parent's type. Under the root, that is the root's type.
fn misplaced(nodes: &[Node], idx: usize) -> Option<Problem> {
    let node = &nodes[idx];
    let home = node.input.home?;
    let under = node.resolved.decl.as_ref()?.under.as_ref()?;
    let parent_type = &nodes[home].resolved.name;
    if under.contains(parent_type) {
        return None;
    }
    let message = format!("the type {:?} may not sit under {parent_type:?}", node.resolved.name);
    Some(Problem::warning("misplaced", message))
}
