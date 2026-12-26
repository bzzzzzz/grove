//! The graph: records found by path or id, views of them, and the structural problems.

use crate::SERVICE;
use crate::decl::{BlobTypes, ByShape, ChildTypes, Rules};
use crate::declare::{ReadFields, Resolved, declare, field_decls};
use crate::input::{RecordInput, digest};
use crate::key::{key_of, name_defect};
use crate::order::{SortKey, compare};
use crate::scope::Scope;
use crate::view::{
    DeclaredField, DeclaredType, IncompleteEntry, LinkFrom, Place, Problem, RecordRef, RecordView, Report, ReportEntry,
    ResolvedType, TreeNode,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::rc::Rc;

pub(crate) const ROOT: usize = 0;

/// A way to name a record in a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ref {
    /// A graph path from the root; empty for the root.
    Path(String),
    Id(String),
}

impl Ref {
    /// `id:<id>` names a record by id; anything else is a path.
    pub fn parse(text: &str) -> Ref {
        match text.strip_prefix("id:") {
            Some(id) => Ref::Id(id.to_owned()),
            None => Ref::Path(text.to_owned()),
        }
    }
}

impl fmt::Display for Ref {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Ref::Path(path) => f.write_str(path),
            Ref::Id(id) => write!(f, "id:{id}"),
        }
    }
}

/// Why a reference names no single record.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("nothing is named {reference:?}")]
    NotFound { reference: String },
    #[error("{reference:?} names {count} records")]
    Ambiguous { reference: String, count: usize },
    /// A query that doesn't parse, or whose `from` or `under` names no single record.
    #[error("{message}")]
    InvalidQuery { message: String },
    /// A query that asks for what the graph doesn't read yet.
    #[error("{message}")]
    Unsupported { message: String },
}

impl Refusal {
    /// The stable code of the refusal.
    pub fn code(&self) -> &'static str {
        match self {
            Refusal::NotFound { .. } => "not_found",
            Refusal::Ambiguous { .. } => "ambiguous",
            Refusal::InvalidQuery { .. } => "invalid_query",
            Refusal::Unsupported { .. } => "unsupported",
        }
    }
}

pub(crate) struct Node {
    pub input: RecordInput,
    pub key: String,
    pub path: String,
    /// In children order: by the home parent's resolved type's `order`, else by key and then by name as written.
    pub children: Vec<usize>,
    pub problems: Vec<Problem>,
    /// The declarations that hold at the record: its ancestors' and its own.
    pub scope: Rc<Scope>,
    /// The record's own rules, as they hold.
    pub rules: Option<Rules>,
    pub resolved: Resolved,
    pub read: ReadFields,
    /// The links its text holds, each as `{"to": <the Ref as read>}`, in text order, whether it resolves or not.
    pub text_links: Vec<serde_json::Value>,
    /// Links pointing at it, by the inverse's name, each with the record that holds it.
    pub inverses: BTreeMap<String, Vec<(usize, LinkFrom)>>,
    /// The links it holds, stored or in its text, that lead nowhere.
    pub broken: Vec<BrokenLink>,
}

impl Node {
    /// The last segment of its path: its name, with the extension when only that tells it from a sibling.
    pub(crate) fn shown_name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or_default()
    }

    /// Whether its text sits in its own folder, not in its home's: with records below it, or with declarations, or
    /// when the storage says so.
    pub(crate) fn has_own_folder(&self) -> bool {
        !self.children.is_empty() || self.input.declares.is_some() || self.input.own_folder
    }

    /// The key of `name.extension`, for a blob that has an extension and nothing below it: a plain file in a folder.
    fn file_key(&self) -> Option<String> {
        let blob = self.input.blob.as_ref()?;
        let is_file = self.children.is_empty() && !blob.extension.is_empty();
        is_file.then(|| key_of(&format!("{}.{}", self.input.name, blob.extension)))
    }
}

/// A link that leads nowhere, as its record holds it.
pub(crate) struct BrokenLink {
    pub field: String,
    pub note: Option<String>,
    /// The `broken_link` problem's message, which says where the link pointed.
    pub message: String,
}

/// The records of a graph, with their children, ids and problems worked out.
pub struct Graph {
    pub(crate) nodes: Vec<Node>,
    by_id: HashMap<String, Vec<usize>>,
    aliases: Aliases,
}

/// The records by the keys of their aliases, each alias read as a path: its segments' keys joined by `/`.
#[derive(Default)]
struct Aliases {
    /// By the alias.
    plain: HashMap<String, Vec<usize>>,
    /// By the alias with the record's extension on its end, for the records that have one.
    with_extension: HashMap<String, Vec<usize>>,
}

impl Aliases {
    fn build(nodes: &[Node]) -> Aliases {
        let mut aliases = Aliases::default();
        for (idx, node) in nodes.iter().enumerate() {
            let extension = node
                .input
                .blob
                .as_ref()
                .map(|blob| blob.extension.as_str())
                .filter(|extension| !extension.is_empty());
            for alias in node.input.aliases.iter().flatten() {
                let segments: Vec<&str> = alias.split('/').filter(|segment| !segment.is_empty()).collect();
                let Some((last, above)) = segments.split_last() else {
                    continue;
                };
                let key_with = |last: &str| {
                    let keys: Vec<String> = above.iter().copied().chain([last]).map(key_of).collect();
                    keys.join("/")
                };
                aliases.plain.entry(key_with(last)).or_default().push(idx);
                if let Some(extension) = extension {
                    let key = key_with(&format!("{last}.{extension}"));
                    aliases.with_extension.entry(key).or_default().push(idx);
                }
            }
        }
        aliases
    }
}

/// How following path segments ended.
pub(crate) enum Walk {
    Found(usize),
    NotFound,
    /// Several records matched a segment.
    Ambiguous(usize),
    /// A `..` went above the root.
    AboveRoot,
}

/// One way a path segment can match a child, tried in this order.
#[derive(Clone, Copy)]
enum Step {
    /// The last segment of the child's own path, so a path that was shown leads back to its record.
    Shown,
    Name,
    NameWithExtension,
    /// The segment is the record's own `name.extension`: its index file, so the record itself.
    Index,
    ShownKey,
    Key,
    KeyWithExtension,
}

impl Step {
    const ALL: [Step; 7] = [
        Step::Shown,
        Step::Name,
        Step::NameWithExtension,
        Step::Index,
        Step::ShownKey,
        Step::Key,
        Step::KeyWithExtension,
    ];

    /// The steps that read an extension apply to the last segment only.
    fn is_last_only(self) -> bool {
        matches!(self, Step::NameWithExtension | Step::Index | Step::KeyWithExtension)
    }
}

impl Graph {
    /// Builds the graph from its records. The first is the root and the only one without a home; every other
    /// record's home comes before it.
    pub fn load(records: Vec<RecordInput>) -> Graph {
        let mut nodes: Vec<Node> = Vec::with_capacity(records.len());
        for input in records {
            let path = match input.home {
                None => String::new(),
                Some(ROOT) => input.name.clone(),
                Some(home) => format!("{}/{}", nodes[home].path, input.name),
            };
            let key = key_of(&input.name);
            nodes.push(Node {
                input,
                key,
                path,
                children: Vec::new(),
                problems: Vec::new(),
                scope: Rc::default(),
                rules: None,
                resolved: Resolved::generic(false),
                read: ReadFields::default(),
                text_links: Vec::new(),
                inverses: Default::default(),
                broken: Vec::new(),
            });
        }
        for idx in 0..nodes.len() {
            if let Some(home) = nodes[idx].input.home {
                nodes[home].children.push(idx);
            }
        }
        for idx in 0..nodes.len() {
            let mut children = std::mem::take(&mut nodes[idx].children);
            children
                .sort_by(|&a, &b| (&nodes[a].key, &nodes[a].input.name).cmp(&(&nodes[b].key, &nodes[b].input.name)));
            nodes[idx].children = children;
        }
        let mut by_id: HashMap<String, Vec<usize>> = HashMap::new();
        for (idx, node) in nodes.iter().enumerate() {
            if let Some(id) = &node.input.id {
                by_id.entry(id.clone()).or_default().push(idx);
            }
        }
        let aliases = Aliases::build(&nodes);
        let mut graph = Graph { nodes, by_id, aliases };
        graph.find_problems();
        declare(&mut graph.nodes);
        graph.order_children();
        graph.read_links();
        graph
    }

    /// Orders each record's children by the `order` field of its resolved type, when it has one.
    fn order_children(&mut self) {
        for idx in 0..self.nodes.len() {
            let Some(field) = self.nodes[idx]
                .resolved
                .decl
                .as_ref()
                .and_then(|decl| decl.order.clone())
            else {
                continue;
            };
            let mut children = std::mem::take(&mut self.nodes[idx].children);
            let sort_key = |child: usize| -> Option<SortKey> { self.nodes[child].read.sort_keys.get(&field).cloned() };
            children.sort_by(|&a, &b| {
                let (node_a, node_b) = (&self.nodes[a], &self.nodes[b]);
                compare(&sort_key(a), &sort_key(b))
                    .then_with(|| (&node_a.key, &node_a.input.name).cmp(&(&node_b.key, &node_b.input.name)))
            });
            self.nodes[idx].children = children;
        }
    }

    /// The record a reference names.
    pub fn resolve(&self, reference: &Ref) -> Result<usize, Refusal> {
        let hits = match reference {
            Ref::Id(id) => self.by_id.get(id).map_or(&[][..], Vec::as_slice),
            Ref::Path(path) => return self.resolve_path(path, reference),
        };
        match hits {
            [] => Err(Refusal::NotFound {
                reference: reference.to_string(),
            }),
            [only] => Ok(*only),
            many => Err(Refusal::Ambiguous {
                reference: reference.to_string(),
                count: many.len(),
            }),
        }
    }

    fn resolve_path(&self, path: &str, reference: &Ref) -> Result<usize, Refusal> {
        let trimmed = path.trim_matches('/');
        if trimmed.is_empty() {
            return Ok(ROOT);
        }
        let segments: Vec<&str> = trimmed.split('/').collect();
        match self.walk_from_root(&segments).0 {
            Walk::Found(found) => Ok(found),
            Walk::Ambiguous(count) => Err(Refusal::Ambiguous {
                reference: reference.to_string(),
                count,
            }),
            Walk::NotFound | Walk::AboveRoot => Err(Refusal::NotFound {
                reference: reference.to_string(),
            }),
        }
    }

    /// Whether some record's alias has a segment of this key, with or without an extension.
    pub(crate) fn alias_has_segment(&self, key: &str) -> bool {
        let with_extension = format!("{key}.");
        self.aliases
            .plain
            .keys()
            .chain(self.aliases.with_extension.keys())
            .flat_map(|alias| alias.split('/'))
            .any(|segment| segment == key || segment.starts_with(&with_extension))
    }

    /// Follows path segments down from the root, and when that finds nothing, through the aliases (see
    /// [`Graph::walk_through_alias`]). A path that leads somewhere directly never reads an alias. The flag is
    /// whether an alias was read.
    pub(crate) fn walk_from_root(&self, segments: &[&str]) -> (Walk, bool) {
        match self.walk(ROOT, segments, false) {
            Walk::NotFound => (self.walk_through_alias(segments), true),
            other => (other, false),
        }
    }

    /// The longest beginning of the path that is some record's alias, compared by key segment by segment, stands for
    /// that record, and the rest is followed from there. An alias also matches with the record's extension on its
    /// end when it is the whole path. When the rest isn't below that record any more, because what was there moved
    /// on, the record's current path put before the rest is tried the same way, through its aliases, so a record
    /// moved twice is found by its first path. Each record stands in for a beginning once, which ends a loop: a
    /// record below its own old path would otherwise make the path longer every time.
    pub(crate) fn walk_through_alias(&self, segments: &[&str]) -> Walk {
        self.walk_through_alias_once(segments, &mut HashSet::new())
    }

    fn walk_through_alias_once(&self, segments: &[&str], used: &mut HashSet<usize>) -> Walk {
        for length in (1..=segments.len()).rev() {
            let keys: Vec<String> = segments[..length].iter().map(|segment| key_of(segment)).collect();
            let key = keys.join("/");
            let mut hits: Vec<usize> = self.aliases.plain.get(&key).cloned().unwrap_or_default();
            if length == segments.len() {
                hits.extend(self.aliases.with_extension.get(&key).into_iter().flatten());
            }
            hits.sort_unstable();
            hits.dedup();
            match hits.as_slice() {
                [] => {}
                [only] => {
                    let rest = &segments[length..];
                    return match self.walk(*only, rest, false) {
                        Walk::NotFound if !rest.is_empty() && used.insert(*only) => {
                            let path = self.nodes[*only].path.clone();
                            let now: Vec<&str> = path
                                .split('/')
                                .filter(|segment| !segment.is_empty())
                                .chain(rest.iter().copied())
                                .collect();
                            self.walk_through_alias_once(&now, used)
                        }
                        found => found,
                    };
                }
                many => return Walk::Ambiguous(many.len()),
            }
        }
        Walk::NotFound
    }

    /// Follows path segments down from a record. With `relative`, `.` stays and `..` goes up to the home parent.
    pub(crate) fn walk(&self, start: usize, segments: &[&str], relative: bool) -> Walk {
        let mut current = start;
        for (position, segment) in segments.iter().enumerate() {
            if relative && (segment.is_empty() || *segment == ".") {
                continue;
            }
            if relative && *segment == ".." {
                match self.nodes[current].input.home {
                    Some(home) => current = home,
                    None => return Walk::AboveRoot,
                }
                continue;
            }
            let is_last = position + 1 == segments.len();
            current = match self.match_segment(current, segment, is_last) {
                Ok(Some(found)) => found,
                Ok(None) => return Walk::NotFound,
                Err(count) => return Walk::Ambiguous(count),
            };
        }
        Walk::Found(current)
    }

    /// The child a segment names: the first step with any match wins, and `Err` is the count when it has several.
    fn match_segment(&self, parent: usize, segment: &str, is_last: bool) -> Result<Option<usize>, usize> {
        let segment_key = key_of(segment);
        for step in Step::ALL {
            if step.is_last_only() && !is_last {
                continue;
            }
            if matches!(step, Step::Index) {
                if self.is_index_name(parent, segment) {
                    return Ok(Some(parent));
                }
                continue;
            }
            let hits: Vec<usize> = self.nodes[parent]
                .children
                .iter()
                .copied()
                .filter(|&child| self.matches(child, step, segment, &segment_key))
                .collect();
            match hits.as_slice() {
                [] => {}
                [only] => return Ok(Some(*only)),
                many => return Err(many.len()),
            }
        }
        Ok(None)
    }

    /// Whether a segment is the record's own `name.extension`, which names its index file.
    fn is_index_name(&self, idx: usize, segment: &str) -> bool {
        let node = &self.nodes[idx];
        let Some(blob) = node.input.blob.as_ref().filter(|blob| !blob.extension.is_empty()) else {
            return false;
        };
        format!("{}.{}", node.input.name, blob.extension) == segment
    }

    fn matches(&self, child: usize, step: Step, segment: &str, segment_key: &str) -> bool {
        let node = &self.nodes[child];
        let with_extension = || {
            let blob = node.input.blob.as_ref()?;
            (!blob.extension.is_empty()).then(|| format!("{}.{}", node.input.name, blob.extension))
        };
        match step {
            Step::Shown => node.shown_name() == segment,
            Step::Name => node.input.name == segment,
            Step::NameWithExtension => with_extension().is_some_and(|full| full == segment),
            // Matches the parent itself, not a child; `match_segment` handles it.
            Step::Index => false,
            Step::ShownKey => key_of(node.shown_name()) == segment_key,
            Step::Key => node.key == segment_key,
            Step::KeyWithExtension => with_extension().is_some_and(|full| key_of(&full) == segment_key),
        }
    }

    /// The view of a record. With `service` false, the root's `.service` child is left out of its children.
    pub fn view(&self, idx: usize, service: bool) -> RecordView {
        let node = &self.nodes[idx];
        let input = &node.input;
        let home = input.home.map(|home| {
            let home_node = &self.nodes[home];
            match &home_node.input.id {
                Some(id) => json!({"to": {"id": id}}),
                None => json!({"to": {"path": home_node.path}}),
            }
        });
        let parent = home
            .into_iter()
            .chain(node.read.parent.iter().flatten().cloned())
            .collect();
        RecordView {
            parent,
            name: input.name.clone(),
            key: node.key.clone(),
            id: input.id.clone(),
            r#type: input.r#type.clone(),
            title: self.title_of(idx),
            aliases: input.aliases.clone(),
            sources: node.read.sources.clone(),
            related: node.read.related.clone(),
            replaces: node.read.replaces.clone(),
            origin: input.origin.clone().filter(|origin| !origin.is_empty()),
            fields: node.read.fields.clone(),
            declares: input.declares.clone(),
            r#trait: input.r#trait.clone(),
            view: input.view.clone(),
            mount: input.mount.clone(),
            settings: input.settings.clone(),
            content: input.blob.clone(),
            path: node.path.clone(),
            paths: vec![node.path.clone()],
            revision: self.revision(idx),
            resolved: ResolvedType {
                name: node.resolved.name.clone(),
                from: node.resolved.from,
                declared_at: node.resolved.declared_at.map(|at| self.nodes[at].path.clone()),
            },
            children: self
                .shown_children(idx, service)
                .map(|child| self.record_ref(child))
                .collect(),
            defaulted: node.read.defaulted.clone(),
            text_links: node.text_links.clone(),
            inverses: node
                .inverses
                .iter()
                .map(|(name, links)| (name.clone(), links.iter().map(|(_, from)| from.clone()).collect()))
                .collect(),
            from_above: Default::default(),
            traits: Default::default(),
            missing: node.read.missing.clone(),
            problems: node.problems.clone(),
        }
    }

    /// The record's revision: `sha256:` and the hex digest of its stored parts and its home's path. It changes when,
    /// and only when, a stored part or the home changes; a change to another record never changes it.
    ///
    /// The order of a record's fields, and of the values of an unordered array, is not a stored part: a storage
    /// writes them in its own order, and the revision of what it wrote must be the one the `apply` answered.
    pub fn revision(&self, idx: usize) -> String {
        let node = &self.nodes[idx];
        let home = node.input.home.map(|home| &self.nodes[home].path);
        // A record is plain data, so it always serialises.
        let mut record = serde_json::to_value(&node.input).unwrap_or_default();
        let unordered: Vec<&str> = field_decls(node)
            .iter()
            .filter(|(_, decl)| decl.many && !decl.ordered)
            .map(|(name, _)| *name)
            .collect();
        sort_unordered(&mut record, &unordered);
        let stored = json!({"home": home, "record": sorted_keys(record)});
        digest(stored.to_string().as_bytes())
    }

    /// The record and the records below it, down to `depth` levels below it (`None` for all).
    pub fn tree(&self, idx: usize, depth: Option<usize>, service: bool) -> TreeNode {
        let children = match depth {
            Some(0) => Vec::new(),
            _ => self
                .shown_children(idx, service)
                .map(|child| self.tree(child, depth.map(|d| d - 1), service))
                .collect(),
        };
        TreeNode {
            record: self.view(idx, service),
            children,
        }
    }

    /// The problems of the record and the records below it, in tree order, and which of them are incomplete.
    pub fn check(&self, idx: usize, service: bool) -> Report {
        let mut report = Report {
            problems: Vec::new(),
            incomplete: Vec::new(),
        };
        self.collect_report(idx, service, &mut report);
        report
    }

    fn collect_report(&self, idx: usize, service: bool, out: &mut Report) {
        for problem in &self.nodes[idx].problems {
            out.problems.push(ReportEntry {
                record: self.record_ref(idx),
                problem: problem.clone(),
            });
        }
        let missing = &self.nodes[idx].read.missing;
        if !missing.is_empty() {
            out.incomplete.push(IncompleteEntry {
                record: self.record_ref(idx),
                missing: missing.clone(),
            });
        }
        for child in self.shown_children(idx, service) {
            self.collect_report(child, service, out);
        }
    }

    /// What may go under a record: the declarations that hold there, and what a new child would be.
    pub fn describe(&self, idx: usize) -> Place {
        let node = &self.nodes[idx];
        let types = node
            .scope
            .types
            .iter()
            .map(|(name, declared)| {
                let declared_at = self.nodes[declared.at].path.clone();
                (
                    name.clone(),
                    DeclaredType {
                        declared_at,
                        r#type: (*declared.value).clone(),
                    },
                )
            })
            .collect();
        let fields = node
            .scope
            .fields
            .iter()
            .map(|(name, declared)| {
                let declared_at = self.nodes[declared.at].path.clone();
                (
                    name.clone(),
                    DeclaredField {
                        declared_at,
                        field: declared.value.clone(),
                    },
                )
            })
            .collect();
        let source_kinds = node
            .scope
            .source_kinds
            .iter()
            .map(|(name, declared)| (name.clone(), declared.value.clone()))
            .collect();
        let mut rules = Vec::new();
        let mut at = Some(idx);
        while let Some(current) = at {
            rules.extend(
                self.nodes[current]
                    .rules
                    .iter()
                    .flat_map(|r| r.match_rules.iter().cloned()),
            );
            at = self.nodes[current].input.home;
        }
        Place {
            node: self.record_ref(idx),
            types,
            fields,
            imports: Vec::new(),
            source_kinds,
            children: self.children_by_shape(idx),
            rules,
        }
    }

    /// The type a new child would get with no type named: the record's type's `children`, else its `rules.children`.
    fn children_by_shape(&self, idx: usize) -> ByShape {
        let node = &self.nodes[idx];
        let sources: Vec<&ChildTypes> = [
            node.resolved.decl.as_ref().and_then(|decl| decl.children.as_ref()),
            node.rules.as_ref().and_then(|rules| rules.children.as_ref()),
        ]
        .into_iter()
        .flatten()
        .collect();
        let container = sources.iter().find_map(|children| match children {
            ChildTypes::Name(name) => Some(name.clone()),
            ChildTypes::ByShape(by_shape) => by_shape.container.clone(),
        });
        let blob = sources.iter().find_map(|children| match children {
            ChildTypes::Name(name) => Some(BlobTypes::Name(name.clone())),
            ChildTypes::ByShape(by_shape) => by_shape.blob.clone(),
        });
        ByShape {
            container: Some(container.unwrap_or_else(|| "container".to_owned())),
            blob: Some(blob.unwrap_or_else(|| BlobTypes::Name("blob".to_owned()))),
        }
    }

    pub(crate) fn shown_children(&self, idx: usize, service: bool) -> impl Iterator<Item = usize> + '_ {
        self.nodes[idx]
            .children
            .iter()
            .copied()
            .filter(move |&child| service || idx != ROOT || self.nodes[child].input.name != SERVICE)
    }

    pub(crate) fn title_of(&self, idx: usize) -> String {
        let input = &self.nodes[idx].input;
        input.title.clone().unwrap_or_else(|| input.name.clone())
    }

    pub(crate) fn record_ref(&self, idx: usize) -> RecordRef {
        RecordRef {
            path: self.nodes[idx].path.clone(),
            id: self.nodes[idx].input.id.clone(),
            title: self.title_of(idx),
        }
    }

    fn find_problems(&mut self) {
        self.show_extensions();
        self.find_invalid_names();
        self.find_duplicate_keys();
        self.find_named_like_parent();
        self.find_duplicate_ids();
        for node in &mut self.nodes {
            let passed_in = node.input.problems.clone();
            node.problems.extend(passed_in);
        }
    }

    fn find_invalid_names(&mut self) {
        for node in self.nodes.iter_mut().skip(1) {
            if let Some(defect) = name_defect(&node.input.name) {
                let message = format!("the name {:?} {defect}", node.input.name);
                node.problems.push(Problem::error("invalid_name", message));
            }
        }
    }

    /// Puts the extension in the path of each file that only it tells from a sibling: `clip.3mf` beside `clip.stl`,
    /// and `IMG.CR2` beside `IMG.CR2.xmp`, whose name is the other's with its extension. So no two good siblings have
    /// one path.
    fn show_extensions(&mut self) {
        let mut shown = Vec::new();
        for node in &self.nodes {
            let by_key = self.children_by_key(node);
            let mut told_apart: HashSet<usize> = HashSet::new();
            for &child in &node.children {
                let Some(file_key) = self.nodes[child].file_key() else {
                    continue;
                };
                let same_key = &by_key[self.nodes[child].key.as_str()];
                if same_key.len() > 1 && !self.clashes(child, same_key) {
                    told_apart.insert(child);
                }
                // The sibling's name is this one's file name: both are told apart.
                let named_so = by_key.get(file_key.as_str()).into_iter().flatten();
                for &other in named_so.filter(|&&other| other != child) {
                    told_apart.insert(child);
                    if self.nodes[other].file_key().is_some() {
                        told_apart.insert(other);
                    }
                }
            }
            shown.extend(told_apart);
        }
        for child in shown {
            let node = &mut self.nodes[child];
            if let Some(blob) = &node.input.blob {
                // Nothing is below it, so no other path holds this one.
                node.path = format!("{}.{}", node.path, blob.extension);
            }
        }
    }

    /// The children of `node` under each key.
    fn children_by_key(&self, node: &Node) -> HashMap<&str, Vec<usize>> {
        let mut by_key: HashMap<&str, Vec<usize>> = HashMap::new();
        for &child in &node.children {
            by_key.entry(&self.nodes[child].key).or_default().push(child);
        }
        by_key
    }

    /// Whether a record clashes with one of its siblings of the same key: with any, but for two files that differ in
    /// their extension.
    fn clashes(&self, child: usize, same_key: &[usize]) -> bool {
        let file_key = self.nodes[child].file_key();
        same_key.iter().filter(|&&other| other != child).any(|&other| {
            let other = self.nodes[other].file_key();
            file_key.is_none() || other.is_none() || file_key == other
        })
    }

    fn find_duplicate_keys(&mut self) {
        let mut flagged = Vec::new();
        for node in &self.nodes {
            let by_key = self.children_by_key(node);
            let clashing = |child: &usize| self.clashes(*child, &by_key[self.nodes[*child].key.as_str()]);
            flagged.extend(node.children.iter().copied().filter(clashing));
        }
        for child in flagged {
            let node = &mut self.nodes[child];
            let message = format!(
                "the name {:?} has the same key {:?} as a sibling",
                node.input.name, node.key
            );
            node.problems.push(Problem::error("duplicate_key", message));
        }
    }

    fn find_named_like_parent(&mut self) {
        let flagged: Vec<usize> = (1..self.nodes.len())
            .filter(|&idx| match self.nodes[idx].input.home {
                Some(ROOT) | None => false,
                Some(home) => self.nodes[home].key == self.nodes[idx].key,
            })
            .collect();
        for idx in flagged {
            let node = &mut self.nodes[idx];
            let message = format!("the name {:?} has the key of its parent", node.input.name);
            node.problems.push(Problem::error("named_like_parent", message));
        }
    }

    fn find_duplicate_ids(&mut self) {
        for (id, holders) in &self.by_id {
            if holders.len() < 2 {
                continue;
            }
            for &idx in holders {
                let message = format!("the id {id:?} is held by {} records", holders.len());
                self.nodes[idx].problems.push(Problem::error("duplicate_id", message));
            }
        }
    }
}

/// A value with the keys of every object in order, so that equal objects serialise alike.
fn sorted_keys(value: Value) -> Value {
    match value {
        Value::Object(entries) => {
            let sorted: BTreeMap<String, Value> = entries
                .into_iter()
                .map(|(key, value)| (key, sorted_keys(value)))
                .collect();
            Value::Object(sorted.into_iter().collect())
        }
        Value::Array(items) => Value::Array(items.into_iter().map(sorted_keys).collect()),
        other => other,
    }
}

/// Puts the values of the arrays that have no order in the order of their text: the built-in arrays, and the
/// declared fields that are many and not ordered.
fn sort_unordered(record: &mut Value, unordered_fields: &[&str]) {
    for part in ["aliases", "sources", "related", "replaces", "parent"] {
        if let Some(Value::Array(items)) = record.get_mut(part) {
            items.sort_by_cached_key(Value::to_string);
        }
    }
    let Some(Value::Object(fields)) = record.get_mut("fields") else {
        return;
    };
    for name in unordered_fields {
        if let Some(Value::Object(kept)) = fields.get_mut(*name)
            && let Some(Value::Array(items)) = kept.get_mut("value")
        {
            items.sort_by_cached_key(Value::to_string);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{BlobInfo, FieldValue, Number};
    use googletest::prelude::*;
    use indexmap::IndexMap;
    use serde_json::Value;

    fn record(home: usize, name: &str) -> RecordInput {
        RecordInput {
            home: Some(home),
            name: name.to_owned(),
            ..Default::default()
        }
    }

    fn file(home: usize, name: &str, extension: &str) -> RecordInput {
        let blob = BlobInfo {
            media_type: "text/markdown".into(),
            extension: extension.into(),
            size: 0,
            hash: String::new(),
        };
        RecordInput {
            blob: Some(blob),
            ..record(home, name)
        }
    }

    fn with_id(mut input: RecordInput, id: &str) -> RecordInput {
        input.id = Some(id.to_owned());
        input
    }

    fn root() -> RecordInput {
        RecordInput {
            name: "things".into(),
            ..Default::default()
        }
    }

    fn path_ref(path: &str) -> Ref {
        Ref::parse(path)
    }

    fn codes(graph: &Graph, idx: usize) -> Vec<String> {
        graph.nodes[idx].problems.iter().map(|p| p.code.clone()).collect()
    }

    fn ambiguous(reference: &str, count: usize) -> Refusal {
        Refusal::Ambiguous {
            reference: reference.into(),
            count,
        }
    }

    fn not_found(reference: &str) -> Refusal {
        Refusal::NotFound {
            reference: reference.into(),
        }
    }

    #[gtest]
    fn path_resolution_prefers_exact_then_key() {
        let graph = Graph::load(vec![root(), record(0, "Notes"), record(0, "notes"), record(0, "Other")]);

        expect_eq!(graph.resolve(&path_ref("Notes")), Ok(1));
        expect_eq!(graph.resolve(&path_ref("notes")), Ok(2));
        expect_eq!(graph.resolve(&path_ref("NOTES")), Err(ambiguous("NOTES", 2)));
        expect_eq!(graph.resolve(&path_ref("OTHER")), Ok(3));
        expect_eq!(graph.resolve(&path_ref("Missing")), Err(not_found("Missing")));
    }

    #[gtest]
    fn the_root_is_the_empty_path() {
        let graph = Graph::load(vec![root(), record(0, "A")]);

        expect_eq!(graph.resolve(&path_ref("")), Ok(0));
        expect_eq!(graph.resolve(&path_ref("/")), Ok(0));
        expect_eq!(graph.resolve(&path_ref("/A/")), Ok(1));
    }

    #[gtest]
    fn the_last_segment_may_carry_the_extension() {
        let graph = Graph::load(vec![root(), record(0, "Books"), file(1, "Meyer", "md")]);

        expect_eq!(graph.resolve(&path_ref("Books/Meyer")), Ok(2));
        expect_eq!(graph.resolve(&path_ref("Books/Meyer.md")), Ok(2));
        expect_eq!(graph.resolve(&path_ref("Books/MEYER.MD")), Ok(2));
        expect_eq!(
            graph.resolve(&path_ref("Books/Meyer.md/x")),
            Err(not_found("Books/Meyer.md/x"))
        );
    }

    #[gtest]
    fn ids_are_found_ambiguous_or_missing() {
        let graph = Graph::load(vec![
            root(),
            with_id(record(0, "A"), "one"),
            with_id(record(0, "B"), "two"),
            with_id(record(0, "C"), "two"),
        ]);

        expect_eq!(graph.resolve(&Ref::parse("id:one")), Ok(1));
        expect_eq!(graph.resolve(&Ref::parse("id:two")), Err(ambiguous("id:two", 2)));
        expect_eq!(graph.resolve(&Ref::parse("id:zero")), Err(not_found("id:zero")));
        expect_eq!(codes(&graph, 2), vec!["duplicate_id"]);
        expect_eq!(codes(&graph, 1), Vec::<String>::new());
    }

    #[gtest]
    fn structural_problems_are_found() {
        let graph = Graph::load(vec![
            root(),
            record(0, "Foo"),
            record(1, "Foo"),
            record(0, "Notes"),
            record(0, "notes"),
            record(0, ".bad"),
        ]);

        expect_eq!(codes(&graph, 0), Vec::<String>::new());
        expect_eq!(codes(&graph, 1), Vec::<String>::new());
        expect_eq!(codes(&graph, 2), vec!["named_like_parent"]);
        expect_eq!(codes(&graph, 3), vec!["duplicate_key"]);
        expect_eq!(codes(&graph, 4), vec!["duplicate_key"]);
        expect_eq!(codes(&graph, 5), vec!["invalid_name"]);
    }

    #[gtest]
    fn files_that_differ_in_their_extension_are_siblings_told_apart_by_it() {
        let graph = Graph::load(vec![
            root(),
            record(0, "Parts"),
            file(1, "clip", "3mf"),
            file(1, "clip", "stl"),
            file(1, "alone", "stl"),
        ]);

        for idx in 0..5 {
            expect_eq!(codes(&graph, idx), Vec::<String>::new());
        }
        expect_eq!(graph.view(2, false).path, "Parts/clip.3mf");
        expect_eq!(graph.view(3, false).path, "Parts/clip.stl");
        expect_eq!(graph.view(3, false).name, "clip");
        expect_eq!(graph.view(3, false).title, "clip");
        expect_eq!(graph.view(4, false).path, "Parts/alone");
        expect_eq!(graph.resolve(&path_ref("Parts/clip.3mf")), Ok(2));
        expect_eq!(graph.resolve(&path_ref("Parts/clip.stl")), Ok(3));
        expect_eq!(
            graph.resolve(&path_ref("Parts/clip")),
            Err(Refusal::Ambiguous {
                reference: "Parts/clip".into(),
                count: 2
            })
        );
    }

    #[gtest]
    fn a_file_name_finds_its_file_though_a_siblings_name_is_the_same_text() {
        // `IMG.CR2`, the photo editor's `IMG.CR2.xmp` for it, and that one's backup; then with `IMG.jpg` too.
        let mut records = vec![
            root(),
            file(0, "IMG", "CR2"),
            file(0, "IMG.CR2", "xmp"),
            file(0, "IMG.CR2.xmp", "bak"),
        ];
        for count in [4, 5] {
            let graph = Graph::load(records.clone());

            expect_eq!(graph.nodes.len(), count);
            let written = ["IMG.CR2", "IMG.CR2.xmp", "IMG.CR2.xmp.bak", "IMG.jpg"];
            for idx in 1..count {
                expect_eq!(graph.view(idx, false).path, written[idx - 1]);
                expect_eq!(graph.resolve(&path_ref(written[idx - 1])), Ok(idx));
                expect_eq!(graph.resolve(&path_ref(&written[idx - 1].to_lowercase())), Ok(idx));
                expect_eq!(codes(&graph, idx), Vec::<String>::new());
            }
            records.push(file(0, "IMG", "jpg"));
        }
    }

    #[gtest]
    fn siblings_of_one_key_clash_when_an_extension_does_not_tell_them_apart() {
        let graph = Graph::load(vec![
            root(),
            file(0, "clip", "3mf"),
            file(0, "clip", "stl"),
            file(0, "Clip", "STL"),
            file(0, "poster", "psd"),
            record(0, "poster"),
            file(0, "note", "md"),
            file(0, "note", "pdf"),
            record(6, "below"),
        ]);

        let clashing: Vec<usize> = (0..9)
            .filter(|&idx| codes(&graph, idx) == vec!["duplicate_key"])
            .collect();

        // The same extension in another case; a folder beside a file; a file with a record below it.
        expect_eq!(clashing, vec![2, 3, 4, 5, 6, 7]);
        expect_eq!(graph.view(1, false).path, "clip.3mf");
        expect_eq!(graph.view(8, false).path, "note/below");
    }

    #[gtest]
    fn children_are_ordered_by_key_then_name() {
        let graph = Graph::load(vec![
            root(),
            record(0, "b"),
            record(0, "B"),
            record(0, "a"),
            record(0, "C"),
        ]);

        let names: Vec<&str> = graph.nodes[0]
            .children
            .iter()
            .map(|&c| graph.nodes[c].input.name.as_str())
            .collect();

        expect_eq!(names, vec!["a", "B", "b", "C"]);
    }

    #[gtest]
    fn the_service_tree_is_shown_only_when_asked() {
        let graph = Graph::load(vec![
            root(),
            record(0, ".service"),
            record(0, "A"),
            record(1, "settings"),
        ]);

        let hidden = graph.tree(0, None, false);
        let shown = graph.tree(0, Some(1), true);

        expect_eq!(hidden.children.len(), 1);
        expect_eq!(shown.children.len(), 2);
        expect_eq!(shown.children[0].children.len(), 0);
        expect_eq!(graph.resolve(&path_ref(".service/settings")), Ok(3));
    }

    #[gtest]
    fn the_view_names_the_home_first() {
        let graph = Graph::load(vec![with_id(root(), "r"), record(0, "A"), record(1, "B")]);

        expect_eq!(graph.view(2, false).parent, vec![json!({"to": {"path": "A"}})]);
        expect_eq!(graph.view(1, false).parent, vec![json!({"to": {"id": "r"}})]);
        expect_eq!(graph.view(0, false).parent, Vec::<Value>::new());
        expect_eq!(graph.view(2, false).path, "A/B");
    }

    #[gtest]
    fn kept_values_serialise_by_kind_and_nest() {
        let mut group = IndexMap::new();
        group.insert("n".to_owned(), FieldValue::Number(Number::Float(1.5)));
        let value = FieldValue::Many(vec![
            FieldValue::Text("a".into()),
            FieldValue::Group(group),
            FieldValue::Date("2026-01-02".into()),
        ]);

        let serialised = serde_json::to_value(&value);

        expect_eq!(
            serialised.ok(),
            Some(json!({"kept": "many", "value": [
                {"kept": "text", "value": "a"},
                {"kept": "group", "value": {"n": {"kept": "number", "value": 1.5}}},
                {"kept": "date", "value": "2026-01-02"},
            ]}))
        );
    }
}
