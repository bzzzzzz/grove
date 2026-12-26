//! Rewriting links after a change of structure: a record moved, copied, given its first child or declarations, or left
//! without its last child. A relative link in a text reads from where the text sits, so a change of place or of base can send it
//! elsewhere.
//!
//! A link is looked at in the graph before the change, where it led to a record, and in the graph after, where that
//! record is expected to be some other one's index (the same record, or its copy). It is rewritten when it no longer
//! leads to the expected record, or when that record is among those whose links must not rest on an alias. The new
//! form keeps the way the link was written: relative or from the root, with or without the extension, by the
//! index file, with its anchor. If the new form wouldn't lead to the record either, the link stays as it was.

use crate::apply::is_unchangeable;
use crate::decl::{FieldDecl, FieldKind};
use crate::declare::field_decls;
use crate::graph::{Graph, Node, Walk};
use crate::input::{FieldValue, RecordInput};
use crate::key::key_of;
use crate::links::{Forms, NameIndex, Outcome, Read, Way, by_name};
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

const MARKDOWN: &str = "text/markdown";

/// What to look at, and what each link is expected to lead to afterwards.
pub(crate) struct Relink<'a> {
    pub before: &'a Graph,
    pub after: &'a Graph,
    /// The records whose stored links and text are looked at: the index before and the index after.
    pub sources: &'a [(usize, usize)],
    /// Where a link that led to a record (by its index before) must lead after, by the index after. A link to a
    /// record that isn't here is left as written.
    pub expected: &'a HashMap<usize, usize>,
    /// The records, by the index after, whose links are rewritten when they find them only through an alias.
    pub through_alias: &'a HashSet<usize>,
    /// The records, by the index after, that were renamed, have another extension, or have a path that now ends in
    /// it: the links by name to them are rewritten.
    pub renamed: &'a HashSet<usize>,
    /// Whether the sources are copies, whose links are rewritten whatever the originals' kind: a copy of an
    /// unchangeable record is a record of its own.
    pub copies: bool,
}

/// A record with its links rewritten.
pub(crate) struct Rewrite {
    /// Its index in the graph after.
    pub source: usize,
    /// Its stored parts and text as they are now.
    pub input: RecordInput,
    /// Each link rewritten.
    pub links: Vec<Link>,
    pub text_changed: bool,
}

/// A link that was rewritten.
pub(crate) struct Link {
    /// Its field, `content` for the text.
    pub field: String,
    pub note: Option<String>,
    /// Of a stored link, the path or name it was written with, and the one it has now.
    pub written: Option<(String, String)>,
}

/// How a path named a record, which the new path keeps.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    Plain,
    /// The record's name with its extension, `Note.md`.
    Extension,
    /// The folder's index file, `Task/Task.md`.
    Index,
}

struct Run<'a> {
    relink: &'a Relink<'a>,
    names_before: NameIndex,
    names_after: NameIndex,
    forms: Forms,
}

/// Rewrites the links of the sources, and returns each record that has any.
pub(crate) fn relink(relink: &Relink<'_>) -> Vec<Rewrite> {
    let run = Run {
        relink,
        names_before: relink.before.name_index(),
        names_after: relink.after.name_index(),
        forms: relink.before.link_forms(),
    };
    relink
        .sources
        .iter()
        .filter_map(|&(before, after)| run.rewrite_source(before, after))
        .collect()
}

impl Run<'_> {
    fn rewrite_source(&self, before: usize, after: usize) -> Option<Rewrite> {
        let node = &self.relink.before.nodes[before];
        if !self.relink.copies && is_unchangeable(node) {
            return None;
        }
        let mut input = self.relink.after.nodes[after].input.clone();
        let mut links = Vec::new();
        let decls = field_decls(node);
        for (name, value) in &mut input.fields {
            if let Some(decl) = decls.get(name.as_str()) {
                self.rewrite_value(decl, value, name, &mut links);
            }
        }
        for (field, items) in [
            ("related", &mut input.related),
            ("replaces", &mut input.replaces),
            ("parent", &mut input.parent),
        ] {
            for item in items.iter_mut().flatten() {
                self.rewrite_link(item, field, &mut links);
            }
        }
        let is_markdown = input.blob.as_ref().is_some_and(|blob| blob.media_type == MARKDOWN);
        let rewritten = input
            .text
            .as_deref()
            .filter(|_| is_markdown)
            .and_then(|text| self.rewrite_text(before, after, text));
        let text_changed = rewritten.is_some();
        if let Some((text, count)) = rewritten {
            links.extend((0..count).map(|_| Link {
                field: "content".to_owned(),
                note: None,
                written: None,
            }));
            input.text = Some(text);
        }
        (!links.is_empty()).then_some(Rewrite {
            source: after,
            input,
            links,
            text_changed,
        })
    }

    /// Walks a field's value by its declaration: a link, a group's entries, and each value of a `many` field.
    fn rewrite_value(&self, decl: &FieldDecl, value: &mut FieldValue, field: &str, out: &mut Vec<Link>) {
        match (decl.many, value) {
            (true, FieldValue::Many(items)) => {
                for item in items {
                    self.rewrite_one(decl, item, field, out);
                }
            }
            (true, _) => {}
            (false, value) => self.rewrite_one(decl, value, field, out),
        }
    }

    fn rewrite_one(&self, decl: &FieldDecl, value: &mut FieldValue, field: &str, out: &mut Vec<Link>) {
        match (decl.kind, value) {
            (FieldKind::Link, value) => self.rewrite_link(value, field, out),
            (FieldKind::Group, FieldValue::Group(entries)) => {
                for (name, entry) in entries {
                    if let Some(entry_decl) = decl.fields.get(name) {
                        self.rewrite_value(entry_decl, entry, &format!("{field}.{name}"), out);
                    }
                }
            }
            _ => {}
        }
    }

    /// A stored link: a path as text, or a group with `to` or `name`, and a note. A link by id or into another graph
    /// stays.
    fn rewrite_link(&self, value: &mut FieldValue, field: &str, out: &mut Vec<Link>) {
        match value {
            FieldValue::Text(path) => {
                if let Some(new) = self.stored_path(path) {
                    out.push(Link {
                        field: field.to_owned(),
                        note: None,
                        written: Some((std::mem::replace(path, new.clone()), new)),
                    });
                }
            }
            FieldValue::Group(entries) => {
                if entries.contains_key("graph") {
                    return;
                }
                let note = match entries.get("note") {
                    Some(FieldValue::Text(note)) => Some(note.clone()),
                    _ => None,
                };
                let replaced = match (entries.get("to"), entries.get("name")) {
                    (Some(FieldValue::Text(path)), None) => self.stored_path(path).map(|new| ("to", path.clone(), new)),
                    (None, Some(FieldValue::Text(name))) => {
                        self.stored_name(name).map(|new| ("name", name.clone(), new))
                    }
                    _ => None,
                };
                if let Some((key, old, new)) = replaced {
                    entries.insert(key.to_owned(), FieldValue::Text(new.clone()));
                    out.push(Link {
                        field: field.to_owned(),
                        note,
                        written: Some((old, new)),
                    });
                }
            }
            _ => {}
        }
    }

    /// The new text of a stored path link, if it needs one.
    fn stored_path(&self, written: &str) -> Option<String> {
        if written.starts_with("id:") {
            return None;
        }
        let trimmed = written.trim_matches('/');
        if trimmed.is_empty() {
            return None;
        }
        let segments: Vec<&str> = trimmed.split('/').collect();
        let (walk, _) = self.relink.before.walk_from_root(&segments);
        let Walk::Found(target_before) = walk else {
            return None;
        };
        let target = *self.relink.expected.get(&target_before)?;
        let (now, through_alias) = self.relink.after.walk_from_root(&segments);
        if !self.needs_rewrite(
            matches!(now, Walk::Found(found) if found == target),
            through_alias,
            target,
        ) {
            return None;
        }
        let owned: Vec<String> = segments.iter().map(|segment| (*segment).to_owned()).collect();
        let form = self.form_after(form_of(&owned, &self.relink.before.nodes[target_before]), target);
        let new_path = in_form(
            &path_of(&self.relink.after.nodes[target]),
            form,
            &self.relink.after.nodes[target],
        )?;
        let joined = new_path.join("/");
        let refs: Vec<&str> = new_path.iter().map(String::as_str).collect();
        let leads = matches!(self.relink.after.walk_from_root(&refs), (Walk::Found(found), false) if found == target);
        let written = if written.starts_with('/') {
            format!("/{joined}")
        } else {
            joined
        };
        leads.then_some(written)
    }

    /// The new name of a stored link by name, if the record it led to was renamed.
    fn stored_name(&self, written: &str) -> Option<String> {
        let Outcome::Found(target_before) = by_name(written, &self.names_before) else {
            return None;
        };
        let target = *self.relink.expected.get(&target_before)?;
        if !self.relink.renamed.contains(&target) || by_name(written, &self.names_after) == Outcome::Found(target) {
            return None;
        }
        let form = form_of(&[written.to_owned()], &self.relink.before.nodes[target_before]);
        let node = &self.relink.after.nodes[target];
        let new = in_form(&[node.shown_name().to_owned()], form, node)?.pop()?;
        (by_name(&new, &self.names_after) == Outcome::Found(target)).then_some(new)
    }

    /// The form a link to the target is written in now: as it was, but without the extension when a sibling's path
    /// ends in the same text, as `IMG.CR2` for a photo that got a record below it, beside the `IMG.CR2` of its `.xmp`.
    fn form_after(&self, form: Form, target: usize) -> Form {
        let nodes = &self.relink.after.nodes;
        // A folder that turned into a file has no index file any more.
        let form = if form == Form::Index && !nodes[target].has_own_folder() {
            Form::Extension
        } else {
            form
        };
        let (Form::Extension, Some(name), Some(home)) = (form, file_name(&nodes[target]), nodes[target].input.home)
        else {
            return form;
        };
        let key = key_of(&name);
        let is_taken = |&sibling: &usize| sibling != target && key_of(nodes[sibling].shown_name()) == key;
        if nodes[home].children.iter().any(is_taken) {
            Form::Plain
        } else {
            form
        }
    }

    /// Whether a link that led to a record before, and leads (or not) to `target` now, is rewritten.
    fn needs_rewrite(&self, leads: bool, through_alias: bool, target: usize) -> bool {
        !leads || (through_alias && self.relink.through_alias.contains(&target))
    }

    /// The text with its links rewritten, and how many were, or `None` when none was.
    fn rewrite_text(&self, before: usize, after: usize, text: &str) -> Option<(String, usize)> {
        let mut edits: Vec<(Range<usize>, String)> = Vec::new();
        for found in destinations(text, self.forms) {
            let raw = &text[found.span.clone()];
            let new = if found.wiki {
                self.wikilink(&found.dest)
            } else {
                self.markdown(before, after, &found.dest, raw)
            };
            if let Some(new) = new {
                edits.push((found.span, new));
            }
        }
        // A definition used by several links is one destination.
        edits.sort_by_key(|(span, _)| span.start);
        edits.dedup_by_key(|(span, _)| span.start);
        if edits.is_empty() {
            return None;
        }
        let count = edits.len();
        let mut rewritten = text.to_owned();
        for (span, new) in edits.into_iter().rev() {
            rewritten.replace_range(span, &new);
        }
        Some((rewritten, count))
    }

    /// The record a link led to, as it was before and as it is after.
    fn target_of(&self, read: &Read) -> Option<(usize, usize)> {
        let Outcome::Found(before) = read.outcome else {
            return None;
        };
        Some((before, *self.relink.expected.get(&before)?))
    }

    /// The new raw destination of a markdown link or image, anchor included, if it needs one.
    fn markdown(&self, before: usize, after: usize, dest: &str, raw: &str) -> Option<String> {
        let (graph_before, graph_after) = (self.relink.before, self.relink.after);
        let read = graph_before.markdown_target(before, dest)?;
        let (target_before, target) = self.target_of(&read)?;
        let now = graph_after.markdown_target(after, dest)?;
        let leads = now.outcome == Outcome::Found(target);
        // A link in a note under the root may be read from the note's place or from the root, and was read from its
        // place: it stays so, which a viewer reads it as, when the note has moved down and the root still finds it.
        let was_relative = read.way == Way::Relative && now.way != Way::Relative;
        if !was_relative && !self.needs_rewrite(leads, now.way.is_alias(), target) {
            return None;
        }
        let node = &graph_after.nodes[target];
        let node_before = &graph_before.nodes[target_before];
        let form = if read.way == Way::Relative && is_index_file(&read, node_before) {
            Form::Index
        } else {
            form_of(&read.segments, node_before)
        };
        let form = self.form_after(form, target);
        let path = in_form(&path_of(node), form, node)?;
        // A path from the root is read from the text's place first, so a nearer record may now stand in its way; the
        // leading `/` then says where it starts.
        let candidates = if matches!(read.way, Way::Root | Way::RootAlias) {
            let joined = path.join("/");
            let from_root = format!("/{joined}");
            if read.rooted {
                vec![from_root]
            } else {
                vec![joined, from_root]
            }
        } else {
            vec![relative_to(
                &path_of(&graph_after.nodes[graph_after.text_base(after)]),
                &path,
            )]
        };
        let encode_non_ascii = raw.is_ascii() && raw.contains('%');
        let anchor = raw.find('#').map_or("", |at| &raw[at..]);
        candidates
            .iter()
            .map(|decoded| format!("{}{anchor}", encode(decoded, encode_non_ascii)))
            .find(|written| {
                graph_after
                    .markdown_target(after, written)
                    .is_some_and(|found| found.outcome == Outcome::Found(target) && !found.way.is_alias())
            })
    }

    /// The new target of a wikilink, by path or by name, if it needs one.
    fn wikilink(&self, target_text: &str) -> Option<String> {
        let (graph_before, graph_after) = (self.relink.before, self.relink.after);
        let read: Read = graph_before.wikilink_target(target_text, &self.names_before)?;
        let (target_before, target) = self.target_of(&read)?;
        let now = graph_after.wikilink_target(target_text, &self.names_after)?;
        let by_path = target_text.contains('/');
        if by_path {
            if !self.needs_rewrite(now.outcome == Outcome::Found(target), now.way.is_alias(), target) {
                return None;
            }
        } else if !self.relink.renamed.contains(&target) || now.outcome == Outcome::Found(target) {
            return None;
        }
        let node = &graph_after.nodes[target];
        let form = self.form_after(form_of(&read.segments, &graph_before.nodes[target_before]), target);
        let path = if by_path {
            path_of(node)
        } else {
            vec![node.shown_name().to_owned()]
        };
        let written = in_form(&path, form, node)?.join("/");
        let found = graph_after.wikilink_target(&written, &self.names_after)?;
        (found.outcome == Outcome::Found(target) && !found.way.is_alias()).then_some(written)
    }
}

/// The names from the root down to a record.
fn path_of(node: &Node) -> Vec<String> {
    node.path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The record's name with its extension, for a blob that has one.
pub(crate) fn file_name(node: &Node) -> Option<String> {
    let blob = node.input.blob.as_ref().filter(|blob| !blob.extension.is_empty())?;
    Some(format!("{}.{}", node.input.name, blob.extension))
}

/// Whether a relative link, joined to where it is read from, is the path of the record's index file: `Task.md` written
/// in the folder `Task` names it as `Task/Task.md` does.
fn is_index_file(read: &Read, node: &Node) -> bool {
    let (Some(file_name), Some(path)) = (file_name(node), read.reference["path"].as_str()) else {
        return false;
    };
    path.rsplit_once('/').is_some_and(|(folder, last)| {
        key_of(last) == key_of(&file_name) && folder.split('/').count() == path_of(node).len()
    })
}

/// How the written segments named the record: by its name, with its extension, or by its index file.
fn form_of(segments: &[String], node: &Node) -> Form {
    let (Some(file_name), Some(last)) = (file_name(node), segments.last()) else {
        return Form::Plain;
    };
    if key_of(last) != key_of(&file_name) {
        return Form::Plain;
    }
    match segments.len().checked_sub(2).map(|above| &segments[above]) {
        Some(above) if key_of(above) == node.key => Form::Index,
        _ => Form::Extension,
    }
}

/// The path of a record, written as the form says. `None` when the record has no extension to write.
fn in_form(path: &[String], form: Form, node: &Node) -> Option<Vec<String>> {
    let mut path = path.to_vec();
    match form {
        Form::Plain => {}
        Form::Extension => *path.last_mut()? = file_name(node)?,
        Form::Index => path.push(file_name(node)?),
    }
    Some(path)
}

/// The path from a base to a target, going up as far as they share nothing. A record that is its own base is
/// reached through its home, as `../Task`, since an empty destination is no link.
fn relative_to(base: &[String], target: &[String]) -> String {
    if base == target {
        return target
            .last()
            .map_or_else(|| ".".to_owned(), |name| format!("../{name}"));
    }
    let shared = base.iter().zip(target).take_while(|(a, b)| a == b).count();
    let ups = std::iter::repeat_n("..", base.len() - shared);
    let below = target[shared..].iter().map(String::as_str);
    let parts: Vec<&str> = ups.chain(below).collect();
    parts.join("/")
}

/// A path as a markdown destination: space, control characters and `% # ( ) < > \` are always percent-encoded, and
/// the characters outside ASCII are when `non_ascii` says the destination was written that way.
fn encode(path: &str, non_ascii: bool) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        let always = c.is_ascii_control() || matches!(c, ' ' | '%' | '#' | '(' | ')' | '<' | '>' | '\\');
        if always || (non_ascii && !c.is_ascii()) {
            let mut buffer = [0; 4];
            for byte in c.encode_utf8(&mut buffer).bytes() {
                out.push_str(&format!("%{byte:02X}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A destination in a text: where its bytes are, and what the parser read it as.
struct Destination {
    span: Range<usize>,
    /// For a markdown destination, as `get` reads it, anchor included; for a wikilink, its target without an anchor.
    dest: String,
    wiki: bool,
}

/// A link or image the parser has opened.
struct Open {
    link_type: LinkType,
    dest: String,
    label: String,
    /// Where the words of the link begin.
    words: usize,
}

/// The destinations of the links and images in a markdown text, found in its source. A destination that can't be
/// found there, such as one written with an entity, is left out.
fn destinations(text: &str, forms: Forms) -> Vec<Destination> {
    let options = if forms.wikilink {
        Options::ENABLE_WIKILINKS
    } else {
        Options::empty()
    };
    let parser = Parser::new_ext(text, options);
    let definitions: Vec<(String, Range<usize>)> = parser
        .reference_definitions()
        .iter()
        .map(|(label, definition)| (fold(label), definition.span.clone()))
        .collect();
    let mut found = Vec::new();
    let mut open: Vec<Open> = Vec::new();
    // Where the last event inside the open link ended.
    let mut last_end = 0;
    for (event, range) in parser.into_offset_iter() {
        let inside_end = last_end;
        last_end = range.end;
        match event {
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                id,
                ..
            }) => {
                last_end = range.start + 1;
                open.push(Open {
                    link_type,
                    dest: dest_url.into_string(),
                    label: id.into_string(),
                    words: range.start + 1,
                });
            }
            Event::Start(Tag::Image {
                link_type,
                dest_url,
                id,
                ..
            }) => {
                last_end = range.start + 2;
                open.push(Open {
                    link_type,
                    dest: dest_url.into_string(),
                    label: id.into_string(),
                    words: range.start + 2,
                });
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                let Some(link) = open.pop() else {
                    continue;
                };
                let end = inside_end.max(link.words);
                let located = match link.link_type {
                    LinkType::WikiLink { .. } if forms.wikilink => wikilink_span(text, &range, &link.dest),
                    LinkType::Inline if forms.markdown => inline_span(text, end, &link.dest),
                    LinkType::Reference | LinkType::Collapsed | LinkType::Shortcut if forms.markdown => {
                        let label = fold(&link.label);
                        let definition = definitions.iter().find(|(held, _)| *held == label);
                        definition.and_then(|(_, span)| definition_span(text, span, &link.dest))
                    }
                    _ => None,
                };
                let wiki = matches!(link.link_type, LinkType::WikiLink { .. });
                if let Some((span, dest)) = located {
                    found.push(Destination { span, dest, wiki });
                }
            }
            _ => {}
        }
    }
    found
}

/// A reference label as definitions and links are compared: its case folded and its white space collapsed.
fn fold(label: &str) -> String {
    let collapsed: Vec<&str> = label.split_whitespace().collect();
    caseless::default_case_fold_str(&collapsed.join(" "))
}

/// The target of `[[target#anchor|words]]` before its anchor, and its words.
fn wikilink_span(text: &str, range: &Range<usize>, dest: &str) -> Option<(Range<usize>, String)> {
    let source = text.get(range.clone())?;
    let inner = source.strip_prefix("[[")?.strip_suffix("]]")?;
    let target = inner.split('|').next()?.split('#').next()?;
    let wanted = dest.split('#').next()?;
    let start = range.start + 2;
    (target == wanted).then(|| (start..start + target.len(), target.to_owned()))
}

/// The destination of `[words](dest "title")`, which follows the `](` that comes after the words.
fn inline_span(text: &str, words_end: usize, dest: &str) -> Option<(Range<usize>, String)> {
    if !text.get(words_end..)?.starts_with("](") {
        return None;
    }
    let span = destination_span(text, words_end + 2, true)?;
    reads_as(text, span, dest)
}

/// The destination of a definition `[label]: dest "title"`.
fn definition_span(text: &str, span: &Range<usize>, dest: &str) -> Option<(Range<usize>, String)> {
    let source = text.get(span.clone())?;
    let mut chars = source.char_indices().skip(1);
    let label_end = loop {
        match chars.next()? {
            (_, '\\') => {
                chars.next();
            }
            (at, ']') => break at,
            _ => {}
        }
    };
    if !source[label_end..].starts_with("]:") {
        return None;
    }
    let found = destination_span(text, span.start + label_end + 2, false)?;
    if found.end > span.end {
        return None;
    }
    reads_as(text, found, dest)
}

/// The span, if the parser reading the bytes in it gives `dest`.
fn reads_as(text: &str, span: Range<usize>, dest: &str) -> Option<(Range<usize>, String)> {
    (unescape(text.get(span.clone())?) == dest).then(|| (span, dest.to_owned()))
}

/// The destination that starts at `at`, after white space: what is in `<…>`, or up to the next white space, or the
/// `)` that closes the link when `in_parentheses`.
fn destination_span(text: &str, at: usize, in_parentheses: bool) -> Option<Range<usize>> {
    let rest = text.get(at..)?;
    let start = at + (rest.len() - rest.trim_start().len());
    let bytes = text.as_bytes();
    if bytes.get(start) == Some(&b'<') {
        let mut at = start + 1;
        while at < bytes.len() {
            match bytes[at] {
                b'\\' => at += 2,
                b'>' => return Some(start + 1..at),
                b'\n' | b'<' => return None,
                _ => at += 1,
            }
        }
        return None;
    }
    let mut at = start;
    let mut depth = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 2,
            b'(' if in_parentheses => {
                depth += 1;
                at += 1;
            }
            b')' if in_parentheses && depth == 0 => break,
            b')' if in_parentheses => {
                depth -= 1;
                at += 1;
            }
            byte if byte.is_ascii_whitespace() || byte.is_ascii_control() => break,
            _ => at += 1,
        }
    }
    let end = at.min(bytes.len());
    (end > start).then_some(start..end)
}

/// A destination as the parser reads it: a backslash before punctuation goes.
fn unescape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match chars.peek() {
            Some(next) if c == '\\' && next.is_ascii_punctuation() => {}
            _ => out.push(c),
        }
    }
    out
}
