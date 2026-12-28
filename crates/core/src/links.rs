//! Links: the ones records store, the ones their text holds, and the inverses of the stored ones.
//!
//! Computed once at load, after every record's fields are read.

use crate::declare::{LINKS_FIELD, SETTINGS_PATH};
use crate::graph::{BrokenLink, Graph, Ref, Walk};
use crate::key::key_of;
use crate::values::{LinkTarget, REPLACED_BY, StoredLink, plain_link};
use crate::view::{LinkFrom, Problem};
use percent_encoding::percent_decode_str;
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// The link forms read in text, from the settings record's `links`.
#[derive(Clone, Copy)]
pub(crate) struct Forms {
    pub markdown: bool,
    pub wikilink: bool,
}

impl Forms {
    /// How a text is parsed to find its links. A footnote is read as one, as its mark `[^1]` would else be a link
    /// to the note's text wherever that is a single word.
    pub(crate) fn options(self) -> Options {
        if self.wikilink {
            Options::ENABLE_FOOTNOTES | Options::ENABLE_WIKILINKS
        } else {
            Options::ENABLE_FOOTNOTES
        }
    }
}

/// What a link leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    Found(usize),
    Broken,
    Ambiguous(usize),
}

/// A stored link that leads somewhere, seen from its target.
struct Inbound {
    target: usize,
    inverse: String,
    from: usize,
    field: String,
    note: Option<String>,
}

/// Records by the keys a name ref finds them by: the key of the name, and of the name with its extension.
pub(crate) type NameIndex = HashMap<String, Vec<usize>>;

impl Graph {
    /// Resolves every record's stored and text links, reports the ones that fail and gives targets their inverses.
    pub(crate) fn read_links(&mut self) {
        let forms = self.link_forms();
        let names = self.name_index();
        let mut problems: Vec<(usize, Problem, Option<String>)> = Vec::new();
        let mut text_links: Vec<(usize, Vec<Value>)> = Vec::new();
        let mut inbound: Vec<Inbound> = Vec::new();
        for idx in 0..self.nodes.len() {
            for link in &self.nodes[idx].read.links {
                let outcome = match &link.target {
                    LinkTarget::Graph => continue,
                    target => self.resolve_target(target, &names),
                };
                let problem = self.check_stored(idx, link, outcome, &mut inbound);
                problems.extend(problem.map(|problem| (idx, problem, link.note.clone())));
            }
            let (found, failed) = self.read_text_links(idx, forms, &names);
            text_links.push((idx, found));
            problems.extend(failed.into_iter().map(|problem| (idx, problem, None)));
        }
        for (idx, problem, note) in problems {
            if problem.code == "broken_link" {
                self.nodes[idx].broken.push(BrokenLink {
                    field: problem.field.clone().unwrap_or_default(),
                    note,
                    message: problem.message.clone(),
                });
            }
            self.nodes[idx].problems.push(problem);
        }
        for (idx, found) in text_links {
            self.nodes[idx].text_links = found;
        }
        self.mark_replacement_cycles(&mut inbound);
        self.give_inverses(inbound);
    }

    /// A record on a cycle of `replaces` gets a warning and no `replaced by`, so it reads as current: nothing can
    /// say which of the records is the newest.
    fn mark_replacement_cycles(&mut self, inbound: &mut Vec<Inbound>) {
        let edges: Vec<(usize, usize)> = inbound
            .iter()
            .filter(|link| link.inverse == REPLACED_BY)
            .map(|link| (link.from, link.target))
            .collect();
        let cyclic = cycle_members(self.nodes.len(), &edges);
        inbound.retain(|link| !(link.inverse == REPLACED_BY && cyclic.contains(&link.target)));
        for idx in cyclic {
            let message = format!(
                "{:?} is on a cycle of replaces, so it reads as current",
                self.nodes[idx].path
            );
            let problem = Problem::warning("replacement_cycle", message).on_field("replaces");
            self.nodes[idx].problems.push(problem);
        }
    }

    pub(crate) fn link_forms(&self) -> Forms {
        let links = self
            .nodes
            .iter()
            .find(|node| node.path == SETTINGS_PATH)
            .and_then(|node| node.read.fields.get(LINKS_FIELD))
            .and_then(Value::as_array);
        let has = |form: &str| links.is_some_and(|forms| forms.iter().any(|f| f.as_str() == Some(form)));
        match links {
            Some(_) => Forms {
                markdown: has("markdown"),
                wikilink: has("wikilink"),
            },
            None => Forms {
                markdown: true,
                wikilink: false,
            },
        }
    }

    pub(crate) fn name_index(&self) -> NameIndex {
        let mut names: NameIndex = HashMap::new();
        for (idx, node) in self.nodes.iter().enumerate().skip(1) {
            names.entry(node.key.clone()).or_default().push(idx);
            if let Some(blob) = node.input.blob.as_ref().filter(|blob| !blob.extension.is_empty()) {
                let with_extension = key_of(&format!("{}.{}", node.input.name, blob.extension));
                if with_extension != node.key {
                    names.entry(with_extension).or_default().push(idx);
                }
            }
        }
        names
    }

    pub(crate) fn resolve_target(&self, target: &LinkTarget, names: &NameIndex) -> Outcome {
        let reference = match target {
            LinkTarget::Path(path) => Ref::Path(path.clone()),
            LinkTarget::Id(id) => Ref::Id(id.clone()),
            LinkTarget::Name(name) => return by_name(name, names),
            // A link into another graph isn't resolved; callers skip it.
            LinkTarget::Graph => return Outcome::Broken,
        };
        match self.resolve(&reference) {
            Ok(found) => Outcome::Found(found),
            Err(crate::Refusal::Ambiguous { count, .. }) => Outcome::Ambiguous(count),
            // `resolve` gives only the first; the others are a query's.
            Err(
                crate::Refusal::NotFound { .. }
                | crate::Refusal::InvalidQuery { .. }
                | crate::Refusal::Unsupported { .. },
            ) => Outcome::Broken,
        }
    }

    /// The record a link in its plain form, `{"to": <Ref>}`, leads to; `None` for one that leads nowhere, to several
    /// records or to another graph.
    pub(crate) fn link_target(&self, plain: &Value, names: &NameIndex) -> Option<usize> {
        let link = plain_link(plain, "", None, None)?;
        match self.resolve_target(&link.target, names) {
            Outcome::Found(found) => Some(found),
            Outcome::Broken | Outcome::Ambiguous(_) => None,
        }
    }

    /// The problem with a stored link, if it has one. A link that leads somewhere gives its target an inverse.
    fn check_stored(
        &self,
        from: usize,
        link: &StoredLink,
        outcome: Outcome,
        inbound: &mut Vec<Inbound>,
    ) -> Option<Problem> {
        let shown = describe(&link.target);
        let target = match outcome {
            Outcome::Found(target) => target,
            Outcome::Broken => {
                return Some(
                    Problem::warning("broken_link", format!("the link to {shown} leads nowhere")).on_field(&link.field),
                );
            }
            Outcome::Ambiguous(count) => {
                let message = format!("the link to {shown} leads to {count} records");
                return Some(Problem::warning("ambiguous_link", message).on_field(&link.field));
            }
        };
        if let Some(inverse) = &link.inverse {
            inbound.push(Inbound {
                target,
                inverse: inverse.clone(),
                from,
                field: link.field.clone(),
                note: link.note.clone(),
            });
        }
        let allowed = link
            .to
            .as_ref()
            .is_none_or(|types| types.contains(&self.nodes[target].resolved.name));
        if allowed {
            return None;
        }
        let message = format!(
            "the link to {shown} leads to a {:?}, which the field doesn't allow",
            self.nodes[target].resolved.name
        );
        Some(Problem::warning("wrong_link_target", message).on_field(&link.field))
    }

    fn give_inverses(&mut self, inbound: Vec<Inbound>) {
        let mut by_target: Vec<(usize, String, usize, LinkFrom)> = inbound
            .into_iter()
            .map(|link| {
                let from = LinkFrom {
                    from: self.record_ref(link.from),
                    field: link.field,
                    note: link.note,
                };
                (link.target, link.inverse, link.from, from)
            })
            .collect();
        by_target.sort_by(|(.., a), (.., b)| (&a.from.path, &a.field).cmp(&(&b.from.path, &b.field)));
        for (target, inverse, holder, from) in by_target {
            self.nodes[target]
                .inverses
                .entry(inverse)
                .or_default()
                .push((holder, from));
        }
    }

    /// The links in a record's text that lead somewhere, and a problem for each that doesn't.
    fn read_text_links(&self, idx: usize, forms: Forms, names: &NameIndex) -> (Vec<Value>, Vec<Problem>) {
        let mut found = Vec::new();
        let mut failed = Vec::new();
        let node = &self.nodes[idx];
        let is_markdown = node
            .input
            .blob
            .as_ref()
            .is_some_and(|blob| blob.media_type == "text/markdown");
        let Some(text) = node.input.text.as_ref().filter(|_| is_markdown) else {
            return (found, failed);
        };
        for event in Parser::new_ext(text, forms.options()) {
            let Event::Start(Tag::Link {
                link_type, dest_url, ..
            }) = event
            else {
                continue;
            };
            let dest: &str = &dest_url;
            let read = match link_type {
                LinkType::Email => None,
                LinkType::WikiLink { .. } if forms.wikilink => self.wikilink_target(dest, names),
                LinkType::WikiLink { .. } => None,
                _ if forms.markdown => self.markdown_target(idx, dest),
                _ => None,
            };
            let Some(read) = read else {
                continue;
            };
            found.push(json!({ "to": read.reference }));
            match read.outcome {
                Outcome::Found(_) => {}
                Outcome::Broken => {
                    let message = format!("the link to {dest:?} leads nowhere");
                    failed.push(Problem::warning("broken_link", message).on_field("content"));
                }
                Outcome::Ambiguous(count) => {
                    let message = format!("the link to {dest:?} leads to {count} records");
                    failed.push(Problem::warning("ambiguous_link", message).on_field("content"));
                }
            }
        }
        (found, failed)
    }

    /// The record a text's relative links are read from: itself when it has a folder of its own, else its home.
    pub(crate) fn text_base(&self, idx: usize) -> usize {
        let node = &self.nodes[idx];
        if node.has_own_folder() {
            idx
        } else {
            node.input.home.unwrap_or(0)
        }
    }

    /// A markdown link's target, read from where the text sits (see [`Graph::text_base`]). The
    /// order is: relative, from the root, relative through an alias, from the root through an alias. `None` for a
    /// target that isn't a path in the graph.
    pub(crate) fn markdown_target(&self, from: usize, dest: &str) -> Option<Read> {
        if dest.starts_with("//") || dest.starts_with('#') || has_scheme(dest) {
            return None;
        }
        let before_anchor = dest.split('#').next().unwrap_or_default();
        let decoded = percent_decode_str(before_anchor).decode_utf8_lossy();
        let path: &str = &decoded;
        if path.is_empty() {
            return None;
        }
        let rooted = path.starts_with('/');
        let segments: Vec<&str> = path.split('/').filter(|segment| !segment.is_empty()).collect();
        let base = self.text_base(from);
        let base_path = self.nodes[base].path.as_str();
        let found = |walk: Walk, base_path: &str, way: Way| {
            matches!(walk, Walk::Found(_) | Walk::Ambiguous(_)).then(|| (join_path(base_path, &segments), walk, way))
        };
        let through_alias = |base_path: &str, way: Way| {
            let joined = join_path(base_path, &segments);
            let absolute: Vec<&str> = joined.split('/').filter(|part| !part.is_empty()).collect();
            found(self.walk_through_alias(&absolute), base_path, way)
        };
        let hit = (!rooted)
            .then(|| found(self.walk(base, &segments, true), base_path, Way::Relative))
            .flatten()
            .or_else(|| found(self.walk(0, &segments, true), "", Way::Root))
            .or_else(|| {
                (!rooted)
                    .then(|| through_alias(base_path, Way::RelativeAlias))
                    .flatten()
            })
            .or_else(|| through_alias("", Way::RootAlias));
        let (path, walk, way) = hit.unwrap_or_else(|| (join_path("", &segments), Walk::NotFound, Way::Root));
        Some(Read {
            reference: json!({"path": path}),
            outcome: outcome_of(walk),
            way,
            segments: segments.iter().map(|segment| (*segment).to_owned()).collect(),
            rooted,
        })
    }

    /// A wikilink's target: a path from the root when it holds a `/`, else a name.
    pub(crate) fn wikilink_target(&self, dest: &str, names: &NameIndex) -> Option<Read> {
        let target = dest.split('#').next().unwrap_or_default();
        if target.is_empty() {
            return None;
        }
        let read = |reference: Value, outcome: Outcome, segments: Vec<String>| Read {
            reference,
            outcome,
            way: Way::Root,
            segments,
            rooted: false,
        };
        if !target.contains('/') {
            return Some(read(
                json!({"name": target}),
                by_name(target, names),
                vec![target.to_owned()],
            ));
        }
        let segments: Vec<&str> = target.split('/').filter(|segment| !segment.is_empty()).collect();
        let (walk, through_alias) = self.walk_from_root(&segments);
        let owned = segments.iter().map(|segment| (*segment).to_owned()).collect();
        let mut read = read(json!({"path": segments.join("/")}), outcome_of(walk), owned);
        if through_alias {
            read.way = Way::RootAlias;
        }
        Some(read)
    }
}

/// The records on a cycle of the edges, one replacing itself included: Tarjan's strongly connected components with
/// an explicit stack, so a long chain doesn't overflow the call stack.
fn cycle_members(len: usize, edges: &[(usize, usize)]) -> HashSet<usize> {
    let mut next: HashMap<usize, Vec<usize>> = HashMap::new();
    for &(from, to) in edges {
        next.entry(from).or_default().push(to);
    }
    let mut members = HashSet::new();
    let mut index: Vec<Option<usize>> = vec![None; len];
    let mut low = vec![0; len];
    let mut on_stack = vec![false; len];
    let mut stack: Vec<usize> = Vec::new();
    let mut visited = 0;
    for &root in next.keys() {
        if index[root].is_some() {
            continue;
        }
        // Each entry is a record and how many of its edges have been followed.
        let mut work = vec![(root, 0)];
        index[root] = Some(visited);
        low[root] = visited;
        visited += 1;
        stack.push(root);
        on_stack[root] = true;
        while let Some(&(node, followed)) = work.last() {
            let successors = next.get(&node).map_or(&[][..], Vec::as_slice);
            if let Some(&to) = successors.get(followed) {
                if let Some(top) = work.last_mut() {
                    top.1 += 1;
                }
                match index[to] {
                    None => {
                        index[to] = Some(visited);
                        low[to] = visited;
                        visited += 1;
                        stack.push(to);
                        on_stack[to] = true;
                        work.push((to, 0));
                    }
                    Some(seen) if on_stack[to] => low[node] = low[node].min(seen),
                    Some(_) => {}
                }
                continue;
            }
            work.pop();
            if let Some(&(above, _)) = work.last() {
                low[above] = low[above].min(low[node]);
            }
            if Some(low[node]) != index[node] {
                continue;
            }
            let mut component = Vec::new();
            while let Some(member) = stack.pop() {
                on_stack[member] = false;
                component.push(member);
                if member == node {
                    break;
                }
            }
            if component.len() > 1 || successors.contains(&node) {
                members.extend(component);
            }
        }
    }
    members
}

/// What a destination in text was read to: the reference, where it leads and how it was found.
pub(crate) struct Read {
    /// `{"path": …}` as read, from the root, or `{"name": …}`.
    pub reference: Value,
    pub outcome: Outcome,
    pub way: Way,
    /// The segments as written, decoded, `.` and `..` among them.
    pub segments: Vec<String>,
    /// A markdown destination that began with `/`.
    pub rooted: bool,
}

/// How a destination in markdown was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    Relative,
    Root,
    RelativeAlias,
    RootAlias,
}

impl Way {
    pub(crate) fn is_alias(self) -> bool {
        matches!(self, Way::RelativeAlias | Way::RootAlias)
    }
}

/// A path from the root: a base path and segments below it, with `.` dropped and `..` going up.
pub(crate) fn join_path(base: &str, segments: &[&str]) -> String {
    let mut parts: Vec<&str> = base.split('/').filter(|part| !part.is_empty()).collect();
    for segment in segments {
        match *segment {
            "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

fn outcome_of(walk: Walk) -> Outcome {
    match walk {
        Walk::Found(found) => Outcome::Found(found),
        Walk::Ambiguous(count) => Outcome::Ambiguous(count),
        Walk::NotFound | Walk::AboveRoot => Outcome::Broken,
    }
}

pub(crate) fn by_name(name: &str, names: &NameIndex) -> Outcome {
    match names.get(&key_of(name)).map(Vec::as_slice) {
        None | Some([]) => Outcome::Broken,
        Some([only]) => Outcome::Found(*only),
        Some(many) => Outcome::Ambiguous(many.len()),
    }
}

/// A scheme is a letter, then letters, digits, `+`, `-` or `.`, then `:`.
fn has_scheme(target: &str) -> bool {
    let Some((scheme, _)) = target.split_once(':') else {
        return false;
    };
    let mut chars = scheme.chars();
    chars.next().is_some_and(|first| first.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

fn describe(target: &LinkTarget) -> String {
    match target {
        LinkTarget::Path(path) => format!("{path:?}"),
        LinkTarget::Id(id) => format!("\"id:{id}\""),
        LinkTarget::Name(name) => format!("the name {name:?}"),
        LinkTarget::Graph => "another graph".to_owned(),
    }
}
