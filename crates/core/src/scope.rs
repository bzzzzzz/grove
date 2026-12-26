//! The declarations that hold at a node: its ancestors' and its own, merged from the root down.
//!
//! Merging also checks them. A name declared where an ancestor already declares it is `redeclared`, and means
//! nothing in that node's subtree. A part of a declaration that names what doesn't exist, or gives an option its
//! field's kind doesn't take, is `invalid_declaration` and is left out of what holds.

use crate::decl::{BlobTypes, ChildTypes, Declarations, FieldDecl, FieldKind, Rules, SourceKind, TypeDecl};
use crate::values::{Reader, is_reserved};
use crate::view::Problem;
use indexmap::IndexMap;
use std::collections::HashSet;
use std::rc::Rc;

/// The types every graph has; declaring one is `invalid_declaration`.
pub const BUILT_IN_TYPES: [&str; 6] = ["container", "blob", "view", "mount", "trait", "settings"];

/// A declaration, with the node that declares it.
#[derive(Debug, Clone)]
pub struct Declared<T> {
    pub at: usize,
    pub value: T,
}

#[derive(Debug, Clone, Default)]
pub struct Scope {
    pub types: IndexMap<String, Declared<Rc<TypeDecl>>>,
    pub fields: IndexMap<String, Declared<FieldDecl>>,
    pub source_kinds: IndexMap<String, Declared<SourceKind>>,
    /// Field names and inverse names, which share one namespace.
    taken_fields: HashSet<String>,
    /// Names redeclared above, which mean nothing below.
    void_types: HashSet<String>,
    void_fields: HashSet<String>,
    void_source_kinds: HashSet<String>,
}

/// What a node's declarations add to its scope.
pub struct Extended {
    pub scope: Scope,
    /// The node's own rules, as they hold.
    pub rules: Option<Rules>,
    pub problems: Vec<Problem>,
}

/// What the cleaning of a declaration checks names against.
struct Names<'a> {
    /// Types that hold at the declaring node.
    holding: HashSet<String>,
    /// Types declared anywhere in the graph.
    declared_anywhere: &'a HashSet<String>,
}

impl Names<'_> {
    fn holds(&self, name: &str) -> bool {
        self.holding.contains(name) || BUILT_IN_TYPES.contains(&name)
    }

    fn exists(&self, name: &str) -> bool {
        self.declared_anywhere.contains(name) || BUILT_IN_TYPES.contains(&name)
    }
}

/// Merges a node's declarations into its parent's scope. `declared_anywhere` is every type name declared in the
/// graph, which `under` and `to` are checked against.
pub fn extend(parent: &Scope, at: usize, declares: &Declarations, declared_anywhere: &HashSet<String>) -> Extended {
    let mut scope = parent.clone();
    let mut problems = Vec::new();

    let mut new_types = Vec::new();
    for name in declares.types.keys() {
        if BUILT_IN_TYPES.contains(&name.as_str()) {
            problems.push(invalid_declaration(format!("the type {name:?} is built in")));
        } else if scope.types.contains_key(name) || scope.void_types.contains(name) {
            scope.types.shift_remove(name);
            scope.void_types.insert(name.clone());
            problems.push(redeclared("type", name));
        } else {
            new_types.push(name.clone());
        }
    }
    let mut new_fields = Vec::new();
    let declared_fields = drop_reserved("the node", declares.fields.clone(), &mut problems);
    for name in declared_fields.keys() {
        if claim_field(&mut scope, name) {
            new_fields.push(name.clone());
        } else {
            problems.push(redeclared("field", name));
        }
    }
    let mut new_source_kinds = Vec::new();
    for name in declares.source_kinds.keys() {
        if scope.source_kinds.contains_key(name) || scope.void_source_kinds.contains(name) {
            scope.source_kinds.shift_remove(name);
            scope.void_source_kinds.insert(name.clone());
            problems.push(redeclared("source kind", name));
        } else {
            new_source_kinds.push(name.clone());
        }
    }

    let mut holding: HashSet<String> = scope.types.keys().cloned().collect();
    holding.extend(new_types.iter().cloned());
    let names = Names {
        holding,
        declared_anywhere,
    };

    for name in new_types {
        let decl = clean_type(&name, declares.types[&name].clone(), &names, &mut problems);
        scope.types.insert(
            name,
            Declared {
                at,
                value: Rc::new(decl),
            },
        );
    }
    for name in new_fields {
        let mut decl = clean_field(
            &format!("field {name:?}"),
            declared_fields[&name].clone(),
            &names,
            &mut problems,
        );
        if let Some(inverse) = decl.inverse.clone()
            && !claim_field(&mut scope, &inverse)
        {
            problems.push(redeclared("field", &inverse));
            decl.inverse = None;
        }
        scope.fields.insert(name, Declared { at, value: decl });
    }
    for name in new_source_kinds {
        let value = declares.source_kinds[&name].clone();
        scope.source_kinds.insert(name, Declared { at, value });
    }
    let rules = declares
        .rules
        .clone()
        .map(|rules| clean_rules(rules, &names, &mut problems));
    Extended { scope, rules, problems }
}

/// Takes a field or inverse name for the scope. When it is taken already, it means nothing from here down.
fn claim_field(scope: &mut Scope, name: &str) -> bool {
    if scope.taken_fields.contains(name) || scope.void_fields.contains(name) {
        scope.fields.shift_remove(name);
        scope.taken_fields.remove(name);
        scope.void_fields.insert(name.to_owned());
        return false;
    }
    scope.taken_fields.insert(name.to_owned());
    true
}

fn invalid_declaration(message: String) -> Problem {
    Problem::warning("invalid_declaration", message)
}

fn redeclared(what: &str, name: &str) -> Problem {
    Problem::error(
        "redeclared",
        format!("the {what} {name:?} is declared above, so it means nothing below"),
    )
}

fn clean_type(name: &str, mut decl: TypeDecl, names: &Names, problems: &mut Vec<Problem>) -> TypeDecl {
    let label = format!("type {name:?}");
    decl.fields = drop_reserved(&label, std::mem::take(&mut decl.fields), problems);
    decl.children = decl
        .children
        .and_then(|children| clean_children(&label, children, names, problems));
    if let Some(order) = &decl.order
        && !decl.fields.contains_key(order)
    {
        problems.push(invalid_declaration(format!(
            "{label} orders by {order:?}, which it doesn't declare"
        )));
        decl.order = None;
    }
    let own: HashSet<&String> = decl.fields.keys().collect();
    let (kept, ignored): (Vec<String>, Vec<String>) = decl.complete.iter().cloned().partition(|f| own.contains(f));
    for field in ignored {
        problems.push(invalid_declaration(format!(
            "{label} completes with {field:?}, which it doesn't declare"
        )));
    }
    decl.complete = kept;
    if let Some(under) = decl.under.take() {
        decl.under = Some(retain_existing(&label, "under", under, names, problems));
    }
    decl.fields = clean_fields(&label, decl.fields, names, problems);
    decl
}

fn clean_fields(
    label: &str,
    fields: IndexMap<String, FieldDecl>,
    names: &Names,
    problems: &mut Vec<Problem>,
) -> IndexMap<String, FieldDecl> {
    let clean = |(field, decl): (String, FieldDecl)| {
        let cleaned = clean_field(&format!("{label} field {field:?}"), decl, names, problems);
        (field, cleaned)
    };
    fields.into_iter().map(clean).collect()
}

fn retain_existing(
    label: &str,
    option: &str,
    types: Vec<String>,
    names: &Names,
    problems: &mut Vec<Problem>,
) -> Vec<String> {
    types
        .into_iter()
        .filter(|name| {
            let exists = names.exists(name);
            if !exists {
                problems.push(invalid_declaration(format!(
                    "{label} names {name:?} in `{option}`, declared nowhere"
                )));
            }
            exists
        })
        .collect()
}

fn clean_field(label: &str, mut decl: FieldDecl, names: &Names, problems: &mut Vec<Problem>) -> FieldDecl {
    if decl.choices.is_some() && decl.kind != FieldKind::Choice {
        problems.push(invalid_declaration(format!("{label} has `choices` but isn't a choice")));
        decl.choices = None;
    }
    if decl.kind == FieldKind::Link {
        if let Some(to) = decl.to.take() {
            decl.to = Some(retain_existing(label, "to", to, names, problems));
        }
        if let Some(inverse) = decl.inverse.take_if(|inverse| is_reserved(inverse)) {
            problems.push(invalid_declaration(format!(
                "{label} has the inverse {inverse:?}, a reserved name"
            )));
        }
    } else {
        for (present, option) in [
            (decl.to.is_some(), "to"),
            (decl.inverse.is_some(), "inverse"),
            (decl.applies_below, "appliesBelow"),
        ] {
            if present {
                problems.push(invalid_declaration(format!("{label} has `{option}` but isn't a link")));
            }
        }
        decl.to = None;
        decl.inverse = None;
        decl.applies_below = false;
    }
    if decl.kind == FieldKind::Group {
        let kept = drop_reserved(label, std::mem::take(&mut decl.fields), problems);
        decl.fields = clean_fields(label, kept, names, problems);
    } else if !decl.fields.is_empty() {
        problems.push(invalid_declaration(format!("{label} has `fields` but isn't a group")));
        decl.fields.clear();
    }
    if let Some(default) = &decl.default {
        let no_source_kinds = IndexMap::new();
        let mut reader = Reader {
            source_kinds: &no_source_kinds,
            problems: Vec::new(),
        };
        if reader.read(&decl, default, "").is_none() {
            problems.push(invalid_declaration(format!(
                "{label} has a default that isn't valid for it"
            )));
            decl.default = None;
        }
    }
    decl
}

/// The fields whose names aren't reserved; a declared field with a reserved name is reported and left out.
fn drop_reserved(
    label: &str,
    fields: IndexMap<String, FieldDecl>,
    problems: &mut Vec<Problem>,
) -> IndexMap<String, FieldDecl> {
    fields
        .into_iter()
        .filter(|(name, _)| {
            let reserved = is_reserved(name);
            if reserved {
                problems.push(invalid_declaration(format!(
                    "{label} declares the field {name:?}, a reserved name"
                )));
            }
            !reserved
        })
        .collect()
}

/// The child types that hold; the parts naming others are reported and left out.
fn clean_children(label: &str, children: ChildTypes, names: &Names, problems: &mut Vec<Problem>) -> Option<ChildTypes> {
    let mut check = |name: &str| {
        let holds = names.holds(name);
        if !holds {
            problems.push(invalid_declaration(format!(
                "{label} names {name:?} in `children`, which doesn't hold here"
            )));
        }
        holds
    };
    match children {
        ChildTypes::Name(name) => check(&name).then_some(ChildTypes::Name(name)),
        ChildTypes::ByShape(mut shape) => {
            shape.container = shape.container.filter(|name| check(name));
            shape.blob = match shape.blob {
                Some(BlobTypes::Name(name)) => check(&name).then_some(BlobTypes::Name(name)),
                Some(BlobTypes::ByMedia(mut by_media)) => {
                    by_media.retain(|_, name| check(name));
                    (!by_media.is_empty()).then_some(BlobTypes::ByMedia(by_media))
                }
                None => None,
            };
            (shape.container.is_some() || shape.blob.is_some()).then_some(ChildTypes::ByShape(shape))
        }
    }
}

fn clean_rules(mut rules: Rules, names: &Names, problems: &mut Vec<Problem>) -> Rules {
    rules.children = rules
        .children
        .and_then(|children| clean_children("`rules`", children, names, problems));
    rules.match_rules.retain(|rule| {
        let holds = names.holds(&rule.r#type);
        if !holds {
            let message = format!(
                "the rule {:?} names the type {:?}, which doesn't hold here",
                rule.pattern, rule.r#type
            );
            problems.push(invalid_declaration(message));
        }
        holds
    });
    rules
}
