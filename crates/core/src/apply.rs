//! Writing: applying a list of edits to a graph's stored records.
//!
//! The edits apply in order to the stored records, and the graph is loaded again after each change so that the next
//! edit's references and declarations read the state the previous edits left. Only the final state is checked: its
//! errors against the graph's errors before. A storage turns the [`Outcome`] into its own writes.

use crate::convert::{convert, convert_one, infer};
use crate::decl::{FieldDecl, FieldKind};
use crate::declare::{FieldDecls, field_decls};
use crate::declares::{self, Change};
use crate::edit::{ApplyOptions, BlobInput, Create, Edit, EditRef};
use crate::front_matter::split_front_matter;
use crate::graph::{Graph, Node, Ref, Refusal};
use crate::input::{BlobInfo, FieldValue, Origin, RecordInput, Writer as Who, digest};
use crate::key::key_of;
use crate::patch::patch;
use crate::relink::{Relink, Rewrite, file_name, relink};
use crate::values::{LinkTarget, Reader, link, plain_link};
use crate::view::{Level, LinkFrom, Problem, RecordView, ReportEntry};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

const MARKDOWN: &str = "text/markdown";
const ROOT: usize = 0;

/// Why an `apply` wrote nothing.
#[derive(Debug, Clone, Serialize, thiserror::Error)]
#[error("{message}")]
pub struct ApplyRefusal {
    pub code: &'static str,
    pub message: String,
    /// The first edit involved, by its place in the list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edit: Option<usize>,
    /// For `adds_error`: the errors the change would add.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<ReportEntry>,
}

impl ApplyRefusal {
    /// A refusal with a code of the representation's own, such as `files.invalid_metadata`.
    pub fn new(code: &'static str, message: String) -> ApplyRefusal {
        ApplyRefusal {
            code,
            message,
            edit: None,
            problems: Vec::new(),
        }
    }

    pub(crate) fn invalid_value(message: String) -> ApplyRefusal {
        ApplyRefusal::new("invalid_value", message)
    }

    /// A part of the specification this version doesn't write yet.
    pub fn unsupported(message: String) -> ApplyRefusal {
        ApplyRefusal::new("unsupported", message)
    }

    fn at(mut self, edit: usize) -> ApplyRefusal {
        self.edit = Some(edit);
        self
    }
}

impl From<Refusal> for ApplyRefusal {
    fn from(refusal: Refusal) -> ApplyRefusal {
        ApplyRefusal::new(refusal.code(), refusal.to_string())
    }
}

/// What an `apply` answers.
#[derive(Debug, Clone, Serialize)]
pub struct Applied {
    /// Every record the edits created or changed, as it reads now, in edit order. Deleted records aren't in it.
    pub changed: Vec<RecordView>,
    /// The links rewritten to keep leading where they did, as their record reads now: the field, `content` for a
    /// text.
    pub rewritten: Vec<LinkFrom>,
    /// Links, stored or in text, that lead nowhere now and didn't before.
    pub broken: Vec<LinkFrom>,
    /// The warnings the change added, each with the record it is on.
    pub problems: Vec<ReportEntry>,
}

/// How a changed record's fields are laid out when written.
#[derive(Debug, Clone, Default)]
pub struct FieldOrder {
    /// The fields its resolved type declares, in declaration order.
    pub declared: Vec<String>,
    /// The fields declared `many` and not `ordered`, which are written sorted.
    pub unordered_many: HashSet<String>,
}

/// The links of a record that were rewritten, by field, a group's as `group.field`: each path or name as it was written
/// before the edits, and as it is now.
pub type Relinked = HashMap<String, HashMap<String, String>>;

/// The result of applying edits: the records as they stand, and what a storage needs to write them.
#[derive(Debug)]
pub struct Outcome {
    /// The records after the edits, the root first and each after its home.
    pub records: Vec<RecordInput>,
    /// For each record, the index it had in the records given, or `None` if an edit created it.
    pub origins: Vec<Option<usize>>,
    /// The indices, in the records given, of the records removed.
    pub deleted: Vec<usize>,
    /// The indices in `records` of those created or changed, in edit order.
    pub changed: Vec<usize>,
    /// The new blob bytes of a record in `changed`, or `None` when its blob was cleared. A changed record not here
    /// keeps its blob.
    pub content: HashMap<usize, Option<Vec<u8>>>,
    /// How to lay out the fields of each record in `changed`.
    pub field_orders: HashMap<usize, FieldOrder>,
    /// For a record a `copy` made, the index in the records given of the record whose blob and declarations it
    /// takes. Its entry in `content` wins over it for the blob.
    pub copied: HashMap<usize, usize>,
    /// The records in `changed`, given by an earlier record, whose stored parts are what they were but for the
    /// text, the place or the declarations: a storage keeps their metadata as it is, byte for byte.
    pub metadata_kept: HashSet<usize>,
    /// The stored links of a record in `changed` that were rewritten to follow what they lead to. So a storage can tell
    /// a link that changed from another link.
    pub relinked: HashMap<usize, Relinked>,
    /// For each edit, the index in `records` of the record it names or creates, or `None` when that was deleted.
    pub targets: Vec<Option<usize>>,
    pub applied: Applied,
}

/// Applies the edits to the records of a graph, as `options` say.
///
/// `new_id` gives the id of a record that `identify` names, each time it is called.
pub fn apply(
    records: Vec<RecordInput>,
    edits: &[Edit],
    options: &ApplyOptions,
    new_id: &mut dyn FnMut() -> String,
) -> Result<Outcome, ApplyRefusal> {
    let before = Graph::load(records.clone());
    check_revisions(&before, options)?;
    let originals: Vec<Value> = records.iter().map(stored_parts).collect();
    let mut session = Session::new(records, options.r#as, new_id);
    for (number, edit) in edits.iter().enumerate() {
        session.edit = number;
        let named = edit.target().map(|target| session.resolve(target)).transpose();
        let named = named.map_err(|refusal| refusal.at(number))?;
        // A new record has the next number.
        let uid = named.map_or(session.next_uid, |idx| session.slots[idx].uid);
        session.targets.push(uid);
        session.apply_edit(edit).map_err(|refusal| refusal.at(number))?;
    }
    session.finish(&before, &originals, edits.len())
}

fn check_revisions(graph: &Graph, options: &ApplyOptions) -> Result<(), ApplyRefusal> {
    for (reference, revision) in &options.revisions {
        let idx = graph.resolve(&Ref::parse(reference))?;
        if graph.revision(idx) != *revision {
            return Err(ApplyRefusal::new(
                "conflict",
                format!("{reference:?} has changed since revision {revision}"),
            ));
        }
    }
    Ok(())
}

/// A record's stored parts as JSON, to tell whether they changed.
fn stored_parts(record: &RecordInput) -> Value {
    let mut parts = serde_json::to_value(record).unwrap_or(Value::Null);
    // As text: the order of types and fields is part of what declarations say, and a JSON map's `==` ignores it.
    if let Some(declares) = parts.get_mut("declares") {
        *declares = Value::String(declares.to_string());
    }
    parts
}

/// The stored parts without what moves or a text edit changes of a record that stays the same: its name, and the
/// size and hash of its blob. Its declarations are left out too: they are a file of their own, which is kept as it
/// is unless they changed.
fn without_place(mut parts: Value) -> Value {
    if let Some(object) = parts.as_object_mut() {
        object.remove("name");
        object.remove("declares");
        if let Some(blob) = object.get_mut("blob").and_then(Value::as_object_mut) {
            blob.remove("size");
            blob.remove("hash");
        }
    }
    parts
}

/// A record being worked on.
struct Slot {
    /// Tells it from the others as records are removed and its index moves.
    uid: usize,
    input: RecordInput,
    /// Its index in the records given, or `None` if an edit created it.
    origin: Option<usize>,
    /// The new bytes of its blob, or `None` inside when the blob was cleared.
    content: Option<Option<Vec<u8>>>,
    /// For a copy: the record given that it takes its declarations, and its blob unless `content` holds one, from.
    copied: Option<usize>,
    /// The snapshot its links were written in and are still to be rewritten from, or `None` when they are written
    /// for the graph as it is.
    links_in: Option<usize>,
    /// Its stored links that were rewritten, as in [`Outcome::relinked`].
    relinked: Relinked,
}

/// The graph as it was before an edit changed its structure, with the uid of each record. Links are rewritten once,
/// from where they led when they were written to where that record is at the end, so the states in between, where two
/// records may share a path, don't matter.
struct Snapshot {
    graph: Graph,
    uids: Vec<usize>,
}

struct Session<'a> {
    slots: Vec<Slot>,
    /// The graph of the slots as they were when it was last loaded: its record `i` is slot `i`. It is loaded again
    /// when the next edit needs the new state, which only a change of structure, type or id does; an edit to
    /// fields and other parts leaves references and declarations as they were.
    graph: Graph,
    /// Whether slots have changed since the graph was loaded.
    stale: bool,
    next_uid: usize,
    /// The edit being applied.
    edit: usize,
    /// Each record an edit created or changed, by uid, with the first edit that did.
    touched: Vec<(usize, usize)>,
    /// The records a `move` gave a place, by uid. Their home isn't among the stored parts.
    moved: HashSet<usize>,
    /// The links rewritten: the uid of the record holding it, the field and the note.
    rewritten: Vec<(usize, String, Option<String>)>,
    /// The graphs that links not yet rewritten were written in (see [`Slot::links_in`]).
    snapshots: Vec<Snapshot>,
    /// Who the edits are written as, for `origin`.
    who: Option<Who>,
    /// The uid of the record each edit names or creates.
    targets: Vec<usize>,
    new_id: &'a mut dyn FnMut() -> String,
}

impl<'a> Session<'a> {
    fn new(records: Vec<RecordInput>, who: Option<Who>, new_id: &'a mut dyn FnMut() -> String) -> Session<'a> {
        let graph = Graph::load(records.clone());
        let slots: Vec<Slot> = records
            .into_iter()
            .enumerate()
            .map(|(idx, input)| Slot {
                uid: idx,
                input,
                origin: Some(idx),
                content: None,
                copied: None,
                links_in: None,
                relinked: HashMap::new(),
            })
            .collect();
        Session {
            next_uid: slots.len(),
            slots,
            graph,
            stale: false,
            edit: 0,
            touched: Vec::new(),
            moved: HashSet::new(),
            rewritten: Vec::new(),
            snapshots: Vec::new(),
            who,
            targets: Vec::new(),
            new_id,
        }
    }

    fn reload(&mut self) {
        self.replace_graph();
    }

    /// Loads the graph again, and gives the one it was before.
    fn replace_graph(&mut self) -> Graph {
        let graph = Graph::load(self.slots.iter().map(|slot| slot.input.clone()).collect());
        self.stale = false;
        std::mem::replace(&mut self.graph, graph)
    }

    fn touch(&mut self, idx: usize) {
        let uid = self.slots[idx].uid;
        if !self.touched.iter().any(|(touched, _)| *touched == uid) {
            self.touched.push((uid, self.edit));
        }
    }

    fn resolve(&self, target: &EditRef) -> Result<usize, ApplyRefusal> {
        match target {
            EditRef::Ref(reference) => Ok(self.graph.resolve(reference)?),
            EditRef::Unsupported(what) => Err(ApplyRefusal::unsupported(format!("{what} isn't written yet"))),
        }
    }

    fn apply_edit(&mut self, edit: &Edit) -> Result<(), ApplyRefusal> {
        match edit {
            Edit::Create(create) => self.create(create),
            Edit::Set { target, field, value } => {
                self.write(target, changes_scope(field, true), Some(field), |writer| {
                    writer.set(field, value)
                })
            }
            Edit::Unset { target, field } => self.write(target, changes_scope(field, true), Some(field), |writer| {
                writer.unset(field)
            }),
            Edit::Add { target, field, value } => {
                self.write(target, changes_scope(field, false), Some(field), |writer| {
                    writer.add(field, value)
                })
            }
            Edit::Remove { target, field, value } => {
                self.write(target, changes_scope(field, false), Some(field), |writer| {
                    writer.remove(field, value)
                })
            }
            // A blob's media type may give the record another type, which later edits are checked against.
            Edit::Content { target, blob } => {
                self.write(target, true, Some("content"), |writer| writer.content(blob.as_ref()))
            }
            Edit::Patch { target, field, diff } => {
                let part = field.as_deref().unwrap_or("content");
                let reload = field.as_deref().is_none_or(|field| changes_scope(field, true));
                self.write(target, reload, Some(part), |writer| {
                    writer.patch(field.as_deref(), diff)
                })
            }
            // A reference by id finds the record by what this gives it. It is the tool's, and marks nothing.
            Edit::Identify { target } => self.write(target, true, None, |writer| writer.identify()),
            Edit::Confirm { target, field } => self.confirm(target, field.as_deref()),
            Edit::Move { target, to, name } => self.move_record(target, to, name.as_deref()),
            Edit::Delete { target, subtree } => self.delete(target, *subtree),
            Edit::Copy { target, to, name } => self.copy(target, to, name.as_deref()),
        }
    }

    /// Changes the record a reference names, and marks `part` in its origin when there is one. The graph is loaded
    /// again at once when `reload` says the next edit needs the change, else at the end.
    fn write(
        &mut self,
        target: &EditRef,
        reload: bool,
        part: Option<&str>,
        change: impl FnOnce(&mut Writer) -> Result<bool, ApplyRefusal>,
    ) -> Result<(), ApplyRefusal> {
        let idx = self.resolve(target)?;
        // What is written next to them is written for the graph as it is.
        self.settle_links(&[idx]);
        let node = &self.graph.nodes[idx];
        let extension = node.input.blob.as_ref().map(|blob| blob.extension.clone());
        let had_own_folder = node.has_own_folder();
        let mut writer = Writer {
            slot: &mut self.slots[idx],
            node,
            guard_unchangeable: is_unchangeable(node),
            new_id: &mut *self.new_id,
        };
        let changed = change(&mut writer)?;
        let marked = part.is_some_and(|part| mark(&mut self.slots[idx].input, self.who, part, changed));
        if changed || marked {
            self.touch(idx);
            self.stale = true;
        }
        let has_new_extension = self.slots[idx].input.blob.as_ref().map(|blob| &blob.extension) != extension.as_ref();
        // Declarations change where its text's links are read from.
        let input = &self.slots[idx].input;
        let has_own_folder = !self.graph.nodes[idx].children.is_empty() || input.declares.is_some() || input.own_folder;
        if has_new_extension || has_own_folder != had_own_folder {
            // Links may name the record by its extension, as its path does beside a file of the same name.
            let uids = self.uids();
            let before = self.replace_graph();
            self.keep_snapshot(before, uids);
        } else if changed && reload {
            self.reload();
        }
        Ok(())
    }

    /// Takes a part of a record, or all of them, out of its unconfirmed ones.
    fn confirm(&mut self, target: &EditRef, field: Option<&str>) -> Result<(), ApplyRefusal> {
        if self.who != Some(Who::Person) {
            return Err(writes_origin("confirm is a person's: apply `as` a person"));
        }
        let idx = self.resolve(target)?;
        // Settling them later would take the record from the graph as it was before this.
        self.settle_links(&[idx]);
        let input = &mut self.slots[idx].input;
        let mut origin = input.origin.take().unwrap_or_default();
        let changed = match field {
            Some(field) => {
                let was_listed = origin.clear(field);
                let is_part = CONFIRMED_PARTS.contains(&field)
                    || field_decls(&self.graph.nodes[idx]).contains_key(field)
                    || (declares::is_path(field) && declares::holds(input.declares.as_ref(), field));
                // A misspelt part would leave the one meant unconfirmed, and nobody would know.
                if !was_listed && !is_part {
                    return Err(unknown_field(field));
                }
                was_listed
            }
            None => !std::mem::take(&mut origin.unconfirmed).is_empty(),
        };
        input.origin = (!origin.is_empty()).then_some(origin);
        if changed {
            self.touch(idx);
            self.stale = true;
        }
        Ok(())
    }

    fn create(&mut self, create: &Create) -> Result<(), ApplyRefusal> {
        let home = self.resolve(&create.under)?;
        let mut input = RecordInput {
            home: Some(home),
            name: create.name.clone(),
            r#type: create.r#type.clone(),
            title: create.title.clone(),
            ..Default::default()
        };
        let mut content = None;
        if let Some(blob) = &create.content {
            let (info, text) = blob_info(blob, None)?;
            input.blob = Some(info);
            input.text = text;
            content = Some(Some(blob.bytes.clone()));
        }
        let parent = &self.graph.nodes[home];
        let key = key_of(&create.name);
        let file_key = input
            .blob
            .as_ref()
            .map(|blob| key_of(&format!("{}.{}", create.name, blob.extension)));
        let takes = |other: &str| other == key || file_key.as_deref() == Some(other);
        // A new record may take over a link that led to another: by path, to one whose name or file name has the key of
        // either of its own, at any depth, or through an alias with one in a segment. A first child changes where its
        // home's text reads from. Any other new record leaves every link where it led.
        let changes_links = (parent.input.blob.is_some() && !parent.has_own_folder())
            || self
                .graph
                .nodes
                .iter()
                .any(|node| takes(&node.key) || file_name(node).is_some_and(|name| takes(&key_of(&name))))
            || self.graph.alias_has_segment(&key)
            || file_key.is_some_and(|key| self.graph.alias_has_segment(&key));
        let uids = self.uids();
        let idx = self.slots.len();
        self.slots.push(Slot {
            uid: self.next_uid,
            input,
            origin: None,
            content,
            copied: None,
            links_in: None,
            relinked: HashMap::new(),
        });
        self.next_uid += 1;
        self.touch(idx);
        // The new record's own place gives the declarations its fields are checked against.
        let before = self.replace_graph();
        if changes_links {
            self.keep_snapshot(before, uids);
        }
        let node = &self.graph.nodes[idx];
        let mut writer = Writer {
            slot: &mut self.slots[idx],
            node,
            guard_unchangeable: false,
            new_id: &mut *self.new_id,
        };
        for (field, value) in &create.fields {
            writer.set(field, value)?;
        }
        if let Some(who) = self.who {
            let given = create
                .r#type
                .iter()
                .map(|_| "type")
                .chain(create.title.iter().map(|_| "title"));
            let given = given.chain(create.fields.keys().map(String::as_str));
            let given = given.chain(create.content.iter().map(|_| "content"));
            self.slots[idx].input.origin = Some(created_by(who, given));
        }
        self.stale = true;
        if create.fields.contains_key("type") || create.fields.keys().any(|field| declares::is_path(field)) {
            self.reload();
        }
        Ok(())
    }

    fn delete(&mut self, target: &EditRef, subtree: bool) -> Result<(), ApplyRefusal> {
        let idx = self.resolve(target)?;
        if idx == ROOT {
            return Err(ApplyRefusal::invalid_value("the root can't be deleted".to_owned()));
        }
        let mut doomed = vec![idx];
        self.collect_below(idx, &mut doomed);
        if doomed.len() > 1 && !subtree {
            let message = format!(
                "{:?} has records below it; delete with `subtree` to remove them too",
                self.graph.nodes[idx].path
            );
            return Err(ApplyRefusal::new("has_children", message));
        }
        if let Some(&fixed) = doomed.iter().find(|&&i| is_unchangeable(&self.graph.nodes[i])) {
            let message = format!(
                "{:?} is unchangeable and can't be deleted",
                self.graph.nodes[fixed].path
            );
            return Err(ApplyRefusal::new("unchangeable", message));
        }
        let uids = self.uids();
        self.drop_parent_links(&doomed);
        let mut moved: Vec<Option<usize>> = Vec::with_capacity(self.slots.len());
        let mut kept = 0;
        for position in 0..self.slots.len() {
            if doomed.contains(&position) {
                moved.push(None);
            } else {
                moved.push(Some(kept));
                kept += 1;
            }
        }
        let slots = std::mem::take(&mut self.slots);
        self.slots = slots
            .into_iter()
            .enumerate()
            .filter(|(position, _)| moved[*position].is_some())
            .map(|(_, mut slot)| {
                slot.input.home = slot.input.home.and_then(|home| moved[home]);
                slot
            })
            .collect();
        let before = self.replace_graph();
        self.keep_snapshot(before, uids);
        Ok(())
    }

    /// Moves a record, with the records below it, to a new home and name, leaving its old path as an alias. The links
    /// to it and to what is below it, and its own relative ones, are rewritten at the end.
    fn move_record(&mut self, target: &EditRef, to: &EditRef, name: Option<&str>) -> Result<(), ApplyRefusal> {
        let idx = self.resolve(target)?;
        let home = self.resolve(to)?;
        if idx == ROOT {
            return Err(ApplyRefusal::invalid_value("the root can't be moved".to_owned()));
        }
        let mut subtree = vec![idx];
        self.collect_below(idx, &mut subtree);
        if subtree.contains(&home) {
            let message = format!(
                "{:?} can't be moved to {:?}, which is itself or below it",
                self.graph.nodes[idx].path, self.graph.nodes[home].path
            );
            return Err(ApplyRefusal::new("adds_error", message));
        }
        let node = &self.graph.nodes[idx];
        let name = name.unwrap_or(&node.input.name).to_owned();
        if node.input.home == Some(home) && node.input.name == name {
            return Ok(());
        }
        let old_path = node.path.clone();
        let changes_home = node.input.home != Some(home);
        let uids = self.uids();
        let slot = &mut self.slots[idx];
        slot.input.home = Some(home);
        slot.input.name = name;
        if changes_home {
            mark(&mut slot.input, self.who, "parent", true);
        }
        let aliases = slot.input.aliases.get_or_insert_default();
        if !aliases.contains(&old_path) {
            aliases.push(old_path);
        }
        self.moved.insert(slot.uid);
        self.touch(idx);
        self.order_slots();
        let before = self.replace_graph();
        self.keep_snapshot(before, uids);
        Ok(())
    }

    /// Adds a copy of a record and of the records whose home is below it under `to`.
    fn copy(&mut self, target: &EditRef, to: &EditRef, name: Option<&str>) -> Result<(), ApplyRefusal> {
        let source = self.resolve(target)?;
        let home = self.resolve(to)?;
        if source == ROOT {
            return Err(ApplyRefusal::invalid_value("the root can't be copied".to_owned()));
        }
        // What is below is taken before the copies are added, so a record can be copied under itself.
        let mut original = vec![source];
        self.collect_below(source, &mut original);
        self.settle_links(&original);
        let uids = self.uids();
        let mut copy_of: HashMap<usize, usize> = HashMap::new();
        for &old in &original {
            let idx = self.slots.len();
            let mut input = self.slots[old].input.clone();
            input.id = None;
            input.parent = None;
            input.aliases = None;
            input.problems.clear();
            input.origin = self.who.map(|who| created_by(who, held_parts(&input)));
            input.home = Some(match input.home {
                _ if old == source => home,
                Some(above) => copy_of[&above],
                None => ROOT,
            });
            if let (true, Some(name)) = (old == source, name) {
                input.name = name.to_owned();
            }
            let held = &self.slots[old];
            // The declarations are read from where the original is, and its blob too unless an edit of this `apply`
            // gave it new bytes, which `content` then holds for the copy.
            let copied = held.copied.or(held.origin);
            let slot = Slot {
                uid: self.next_uid,
                input,
                origin: None,
                content: held.content.clone(),
                copied,
                links_in: None,
                relinked: HashMap::new(),
            };
            self.next_uid += 1;
            self.slots.push(slot);
            self.touch(idx);
            copy_of.insert(old, idx);
        }
        let before = self.replace_graph();
        let pairs: Vec<(usize, usize)> = original.iter().map(|&old| (old, copy_of[&old])).collect();
        let rewrites = relink(&Relink {
            before: &before,
            after: &self.graph,
            sources: &pairs,
            expected: &copy_of,
            through_alias: &HashSet::new(),
            renamed: &HashSet::new(),
            copies: true,
        });
        self.keep_rewrites(rewrites);
        self.keep_snapshot(before, uids);
        Ok(())
    }

    fn uids(&self) -> Vec<usize> {
        self.slots.iter().map(|slot| slot.uid).collect()
    }

    /// Keeps the graph from before a change of structure for the links that were written for it.
    fn keep_snapshot(&mut self, graph: Graph, uids: Vec<usize>) {
        let held: HashSet<usize> = uids.iter().copied().collect();
        let number = self.snapshots.len();
        let mut is_needed = false;
        for slot in &mut self.slots {
            if slot.links_in.is_none() && held.contains(&slot.uid) {
                slot.links_in = Some(number);
                is_needed = true;
            }
        }
        if is_needed {
            self.snapshots.push(Snapshot { graph, uids });
        }
    }

    /// Rewrites the links of the records that are still written for an earlier graph, so that they lead to the same
    /// records in the graph as it is.
    fn settle_links(&mut self, records: &[usize]) {
        let mut by_snapshot: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &idx in records {
            if let Some(number) = self.slots[idx].links_in.take() {
                by_snapshot.entry(number).or_default().push(idx);
            }
        }
        if by_snapshot.is_empty() {
            return;
        }
        let now: HashMap<usize, usize> = self
            .slots
            .iter()
            .enumerate()
            .map(|(idx, slot)| (slot.uid, idx))
            .collect();
        for (number, records) in by_snapshot {
            let Snapshot { graph: before, uids } = &self.snapshots[number];
            let expected: HashMap<usize, usize> = uids
                .iter()
                .enumerate()
                .filter_map(|(old, uid)| Some((old, *now.get(uid)?)))
                .collect();
            let wanted: HashSet<usize> = records.into_iter().collect();
            let mut sources: Vec<(usize, usize)> = expected
                .iter()
                .map(|(&old, &new)| (old, new))
                .filter(|(_, new)| wanted.contains(new))
                .collect();
            sources.sort_unstable_by_key(|&(_, new)| new);
            let differ = |is_other: fn(&Node, &Node) -> bool| -> HashSet<usize> {
                expected
                    .iter()
                    .filter(|&(&old, &new)| is_other(&before.nodes[old], &self.graph.nodes[new]))
                    .map(|(_, &new)| new)
                    .collect()
            };
            let rewrites = relink(&Relink {
                before,
                after: &self.graph,
                sources: &sources,
                expected: &expected,
                through_alias: &differ(|old, new| old.path != new.path),
                renamed: &differ(|old, new| old.shown_name() != new.shown_name() || file_name(old) != file_name(new)),
                copies: false,
            });
            self.keep_rewrites(rewrites);
        }
    }

    fn keep_rewrites(&mut self, rewrites: Vec<Rewrite>) {
        for Rewrite {
            source,
            input,
            links,
            text_changed,
        } in rewrites
        {
            let slot = &mut self.slots[source];
            slot.input = input;
            if text_changed && let (Some(text), Some(blob)) = (slot.input.text.as_ref(), slot.input.blob.as_mut()) {
                blob.size = text.len() as u64;
                blob.hash = digest(text.as_bytes());
                slot.content = Some(Some(text.clone().into_bytes()));
            }
            let uid = slot.uid;
            let mut written = Relinked::new();
            for link in &links {
                if let Some((old, new)) = &link.written {
                    let field = written.entry(link.field.clone()).or_default();
                    field.insert(old.clone(), new.clone());
                }
            }
            for (field, written) in written {
                let held = slot.relinked.entry(field).or_default();
                for now in held.values_mut() {
                    if let Some(new) = written.get(now) {
                        now.clone_from(new);
                    }
                }
                for (old, new) in written {
                    held.entry(old).or_insert(new);
                }
            }
            self.rewritten
                .extend(links.into_iter().map(|link| (uid, link.field, link.note)));
            self.touch(source);
            self.stale = true;
        }
    }

    /// Puts the slots in order again, each after its home, from the root down.
    fn order_slots(&mut self) {
        let mut below: Vec<Vec<usize>> = vec![Vec::new(); self.slots.len()];
        for (idx, slot) in self.slots.iter().enumerate() {
            if let Some(home) = slot.input.home {
                below[home].push(idx);
            }
        }
        let mut order = Vec::with_capacity(self.slots.len());
        let mut pending = vec![ROOT];
        while let Some(idx) = pending.pop() {
            order.push(idx);
            pending.extend(below[idx].iter().rev());
        }
        let mut place = vec![0; self.slots.len()];
        for (new, &old) in order.iter().enumerate() {
            place[old] = new;
        }
        let mut slots: Vec<Option<Slot>> = std::mem::take(&mut self.slots).into_iter().map(Some).collect();
        self.slots = order.iter().filter_map(|&old| slots[old].take()).collect();
        for slot in &mut self.slots {
            slot.input.home = slot.input.home.map(|home| place[home]);
        }
    }

    /// Takes the records about to be deleted out of the secondary parents of the records that stay.
    fn drop_parent_links(&mut self, doomed: &[usize]) {
        // A parent link may still be written for an earlier graph, and is read for the one it leads in.
        let with_parent: Vec<usize> = (0..self.slots.len())
            .filter(|&idx| self.slots[idx].input.parent.is_some())
            .collect();
        self.settle_links(&with_parent);
        if self.stale {
            self.reload();
        }
        for idx in 0..self.slots.len() {
            let Some(parents) = &self.slots[idx].input.parent else {
                continue;
            };
            let leads_to_doomed = |parent: &FieldValue| {
                let target = link(parent).and_then(|plain| plain_link(&plain, "parent", None, None));
                let reference = match target.map(|link| link.target) {
                    Some(LinkTarget::Path(path)) => Ref::Path(path),
                    Some(LinkTarget::Id(id)) => Ref::Id(id),
                    _ => return false,
                };
                self.graph
                    .resolve(&reference)
                    .is_ok_and(|found| doomed.contains(&found))
            };
            let kept: Vec<FieldValue> = parents
                .iter()
                .filter(|parent| !leads_to_doomed(parent))
                .cloned()
                .collect();
            if kept.len() == parents.len() || doomed.contains(&idx) {
                continue;
            }
            self.slots[idx].input.parent = (!kept.is_empty()).then_some(kept);
            self.touch(idx);
        }
    }

    fn collect_below(&self, idx: usize, out: &mut Vec<usize>) {
        for &child in &self.graph.nodes[idx].children {
            out.push(child);
            self.collect_below(child, out);
        }
    }

    /// The end of the `apply`: the check, and the outcome.
    fn finish(mut self, before: &Graph, originals: &[Value], edits: usize) -> Result<Outcome, ApplyRefusal> {
        if self.stale {
            self.reload();
        }
        let all: Vec<usize> = (0..self.slots.len()).collect();
        self.settle_links(&all);
        if self.stale {
            self.reload();
        }
        self.check_built_in_parts()?;
        let origins: Vec<Option<usize>> = self.slots.iter().map(|slot| slot.origin).collect();
        let after = &self.graph;
        let added = added_problems(before, after, &origins, Level::Error);
        if !added.is_empty() {
            return Err(self.adds_error(added, edits));
        }
        self.check_declarations(before, originals, edits)?;
        let after = &self.graph;
        let changed: Vec<usize> = self
            .touched
            .iter()
            .filter_map(|(uid, _)| self.slots.iter().position(|slot| slot.uid == *uid))
            .filter(|&idx| match self.slots[idx].origin {
                None => true,
                Some(origin) => {
                    self.moved.contains(&self.slots[idx].uid)
                        || stored_parts(&self.slots[idx].input) != originals[origin]
                }
            })
            .collect();
        let rewritten = self
            .rewritten
            .iter()
            .filter_map(|(uid, field, note)| {
                let idx = self.slots.iter().position(|slot| slot.uid == *uid)?;
                Some(LinkFrom {
                    from: after.record_ref(idx),
                    field: field.clone(),
                    note: note.clone(),
                })
            })
            .collect();
        let applied = Applied {
            changed: changed.iter().map(|&idx| after.view(idx, true)).collect(),
            rewritten,
            broken: added_broken(before, after, &origins),
            problems: added_problems(before, after, &origins, Level::Warning)
                .into_iter()
                .map(|(idx, problem)| ReportEntry {
                    record: after.record_ref(idx),
                    problem,
                })
                .collect(),
        };
        let field_orders = changed
            .iter()
            .map(|&idx| (idx, field_order(&after.nodes[idx])))
            .collect();
        let content = changed
            .iter()
            .filter_map(|&idx| Some((idx, self.slots[idx].content.clone()?)))
            .collect();
        let copied = changed
            .iter()
            .filter_map(|&idx| Some((idx, self.slots[idx].copied?)))
            .collect();
        let metadata_kept = changed
            .iter()
            .copied()
            .filter(|&idx| {
                self.slots[idx].origin.is_some_and(|origin| {
                    without_place(stored_parts(&self.slots[idx].input)) == without_place(originals[origin].clone())
                })
            })
            .collect();
        let relinked = changed
            .iter()
            .filter(|&&idx| !self.slots[idx].relinked.is_empty())
            .map(|&idx| (idx, self.slots[idx].relinked.clone()))
            .collect();
        let targets = self
            .targets
            .iter()
            .map(|uid| self.slots.iter().position(|slot| slot.uid == *uid))
            .collect();
        let kept: HashSet<usize> = self.slots.iter().filter_map(|slot| slot.origin).collect();
        let deleted = (0..originals.len()).filter(|origin| !kept.contains(origin)).collect();
        Ok(Outcome {
            origins,
            records: self.slots.into_iter().map(|slot| slot.input).collect(),
            deleted,
            changed,
            content,
            field_orders,
            copied,
            metadata_kept,
            relinked,
            targets,
            applied,
        })
    }

    /// A touched record that holds a built-in part and has a field of the same name is refused: the file would hold
    /// the key twice. The field is somebody's, so it isn't dropped; a malformed part that no edit writes blocks
    /// nothing.
    fn check_built_in_parts(&self) -> Result<(), ApplyRefusal> {
        for &(uid, edit) in &self.touched {
            let Some(idx) = self.slots.iter().position(|slot| slot.uid == uid) else {
                continue;
            };
            let input = &self.slots[idx].input;
            let held = [
                ("id", input.id.is_some()),
                ("type", input.r#type.is_some()),
                ("title", input.title.is_some()),
                ("aliases", input.aliases.is_some()),
                ("sources", input.sources.is_some()),
                ("related", input.related.is_some()),
                ("replaces", input.replaces.is_some()),
                ("parent", input.parent.is_some()),
                ("origin", input.origin.is_some()),
            ];
            let clash = held.iter().find(|(key, held)| *held && input.fields.contains_key(*key));
            if let Some((key, _)) = clash {
                let message = format!(
                    "the {key:?} stored on {:?} isn't a valid one, and the edit would write a second; fix it by hand",
                    self.graph.nodes[idx].path
                );
                return Err(ApplyRefusal::invalid_value(message).at(edit));
            }
        }
        Ok(())
    }

    /// The first edit that touched a record.
    fn first_touch(&self, idx: usize) -> Option<usize> {
        let uid = self.slots[idx].uid;
        self.touched
            .iter()
            .find(|(touched, _)| *touched == uid)
            .map(|(_, edit)| *edit)
    }

    /// A record whose declarations the edits wrote is refused when they are invalid in a way they weren't before.
    /// What they do to other records is reported, not refused.
    fn check_declarations(&self, before: &Graph, originals: &[Value], edits: usize) -> Result<(), ApplyRefusal> {
        // A copy has the declarations of the record it was made from, to be told from the ones it was given.
        let sources: Vec<Option<usize>> = self.slots.iter().map(|slot| slot.origin.or(slot.copied)).collect();
        let written = |idx: usize| {
            let now = stored_parts(&self.slots[idx].input);
            let was = sources[idx].map(|source| &originals[source]);
            now.get("declares") != was.and_then(|parts| parts.get("declares"))
        };
        let added = added_problems(before, &self.graph, &sources, Level::Warning);
        let refused = added
            .into_iter()
            .find(|(idx, problem)| problem.code == "invalid_declaration" && written(*idx));
        let Some((idx, problem)) = refused else {
            return Ok(());
        };
        let edit = self.first_touch(idx).unwrap_or(edits.saturating_sub(1));
        Err(ApplyRefusal::invalid_value(problem.message).at(edit))
    }

    /// The refusal for errors the edits added, naming the first edit that touched a record among them.
    fn adds_error(&self, added: Vec<(usize, Problem)>, edits: usize) -> ApplyRefusal {
        let edit = added
            .iter()
            .filter_map(|(idx, _)| self.first_touch(*idx))
            .min()
            .unwrap_or(edits.saturating_sub(1));
        let problems: Vec<ReportEntry> = added
            .into_iter()
            .map(|(idx, problem)| ReportEntry {
                record: self.graph.record_ref(idx),
                problem,
            })
            .collect();
        let codes: Vec<&str> = problems.iter().map(|entry| entry.problem.code.as_str()).collect();
        let mut refusal = ApplyRefusal::new(
            "adds_error",
            format!("the edits would add errors to the graph: {}", codes.join(", ")),
        );
        refusal.problems = problems;
        refusal.at(edit)
    }
}

/// What identifies a problem across two loads of the graph: the record's index in the records given, then the
/// problem's parts. A record that an edit created has no such index, so everything on it is new.
type ProblemKey = (usize, String, Option<String>, String);

fn problem_key(origin: usize, problem: &Problem) -> ProblemKey {
    (
        origin,
        problem.code.clone(),
        problem.field.clone(),
        problem.message.clone(),
    )
}

/// The problems of a level, each with the index of the record it is on.
fn problems_of(graph: &Graph, level: Level) -> impl Iterator<Item = (usize, &Problem)> {
    let nodes = graph.nodes.iter().enumerate();
    nodes
        .flat_map(|(idx, node)| node.problems.iter().map(move |problem| (idx, problem)))
        .filter(move |(_, problem)| problem.level == level)
}

/// The problems of a level the graph has now and didn't have before, with the index of the record each is on.
/// `origins` says, for each record of the graph now, which record given it is.
fn added_problems(before: &Graph, after: &Graph, origins: &[Option<usize>], level: Level) -> Vec<(usize, Problem)> {
    let had: HashSet<ProblemKey> = problems_of(before, level)
        .map(|(idx, problem)| problem_key(idx, problem))
        .collect();
    problems_of(after, level)
        .filter(|(idx, problem)| !origins[*idx].is_some_and(|origin| had.contains(&problem_key(origin, problem))))
        .map(|(idx, problem)| (idx, problem.clone()))
        .collect()
}

/// The links that lead nowhere now and didn't before.
fn added_broken(before: &Graph, after: &Graph, origins: &[Option<usize>]) -> Vec<LinkFrom> {
    let key = |origin: usize, field: &str, message: &str| (origin, field.to_owned(), message.to_owned());
    let had: HashSet<(usize, String, String)> = before
        .nodes
        .iter()
        .enumerate()
        .flat_map(|(idx, node)| node.broken.iter().map(move |link| (idx, link)))
        .map(|(idx, link)| key(idx, &link.field, &link.message))
        .collect();
    after
        .nodes
        .iter()
        .enumerate()
        .flat_map(|(idx, node)| node.broken.iter().map(move |link| (idx, link)))
        .filter(|(idx, link)| {
            !origins[*idx].is_some_and(|origin| had.contains(&key(origin, &link.field, &link.message)))
        })
        .map(|(idx, link)| LinkFrom {
            from: after.record_ref(idx),
            field: link.field.clone(),
            note: link.note.clone(),
        })
        .collect()
}

fn field_order(node: &Node) -> FieldOrder {
    FieldOrder {
        declared: node
            .resolved
            .decl
            .as_ref()
            .map(|decl| decl.fields.keys().cloned().collect())
            .unwrap_or_default(),
        unordered_many: field_decls(node)
            .into_iter()
            .filter(|(_, decl)| decl.many && !decl.ordered)
            .map(|(name, _)| name.to_owned())
            .collect(),
    }
}

/// Whether an edit of this field can change what later edits are checked against: the type, the aliases that
/// references go by, and declarations. `with_type` is for the edits that may name the type.
fn changes_scope(field: &str, with_type: bool) -> bool {
    (with_type && field == "type") || field == "aliases" || declares::is_path(field)
}

pub(crate) fn is_unchangeable(node: &Node) -> bool {
    node.resolved.decl.as_ref().and_then(|decl| decl.unchangeable) == Some(true)
}

/// The extensions people write for common media types. `mime_guess` lists them alphabetically, which makes
/// `text/plain` `asm` and `image/jpeg` `jfif`.
const USUAL_EXTENSIONS: [(&str, &str); 9] = [
    ("text/markdown", "md"),
    ("text/plain", "txt"),
    ("image/jpeg", "jpg"),
    ("text/html", "html"),
    ("application/json", "json"),
    ("image/png", "png"),
    ("application/pdf", "pdf"),
    ("text/csv", "csv"),
    ("image/svg+xml", "svg"),
];

/// The extension a media type is usually written with.
fn usual_extension(media_type: &str) -> String {
    if let Some((_, extension)) = USUAL_EXTENSIONS.iter().find(|(media, _)| *media == media_type) {
        return (*extension).to_owned();
    }
    mime_guess::get_mime_extensions_str(media_type)
        .and_then(|extensions| extensions.first())
        .map(|extension| (*extension).to_owned())
        .unwrap_or_default()
}

/// The extension a blob gets when none is named: the record's current one while it still fits the media type, so
/// that links to `receipt.jpg` keep leading to it, else the media type's usual one.
fn default_extension(media_type: &str, current: Option<&BlobInfo>) -> String {
    let fits = |current: &BlobInfo| {
        !current.extension.is_empty()
            && (current.media_type == media_type
                || mime_guess::from_ext(&current.extension)
                    .iter()
                    .any(|guess| guess.essence_str() == media_type))
    };
    match current {
        Some(current) if fits(current) => current.extension.clone(),
        _ => usual_extension(media_type),
    }
}

/// A blob's description from the bytes it is given, and its text when it is markdown that is UTF-8. `current` is
/// the blob the record has now, if any.
fn blob_info(blob: &BlobInput, current: Option<&BlobInfo>) -> Result<(BlobInfo, Option<String>), ApplyRefusal> {
    let extension = match blob.extension.as_deref() {
        // The file keeps its name on disk, so `pdf` named for `scan.PDF` stays `PDF`.
        Some(extension) if current.is_some_and(|c| c.extension.eq_ignore_ascii_case(extension)) => {
            current.map(|c| c.extension.clone()).unwrap_or_default()
        }
        Some(extension) if !extension.is_empty() => extension.to_owned(),
        _ => default_extension(&blob.media_type, current),
    };
    if extension.contains(['.', '/', '\\']) {
        let message = format!("the extension {extension:?} has a dot or a slash in it");
        return Err(ApplyRefusal::invalid_value(message));
    }
    let info = BlobInfo {
        media_type: blob.media_type.clone(),
        extension,
        size: blob.bytes.len() as u64,
        hash: digest(&blob.bytes),
    };
    let text = blob
        .media_type
        .starts_with("text/")
        .then(|| String::from_utf8(blob.bytes.clone()).ok())
        .flatten();
    let is_markdown = blob.media_type == MARKDOWN;
    if text
        .as_deref()
        .filter(|_| is_markdown)
        .and_then(split_front_matter)
        .is_some()
    {
        return Err(ApplyRefusal::invalid_value(
            "the content starts with a metadata block; set its fields instead".to_owned(),
        ));
    }
    Ok((info, text))
}

/// Which part of a record a `FieldPath` names.
enum Part {
    Type,
    Title,
    Aliases,
    Sources,
    Related,
    Replaces,
    Parent,
    /// A field, declared or not.
    Field,
    /// `declares`, or a piece of it.
    Declares,
}

impl Part {
    /// The declaration one value of an array part is read by.
    fn element(&self) -> FieldDecl {
        match self {
            Part::Sources => FieldDecl::of_kind(FieldKind::Source),
            Part::Related | Part::Replaces | Part::Parent => FieldDecl::of_kind(FieldKind::Link),
            Part::Type | Part::Title | Part::Aliases | Part::Field | Part::Declares => {
                FieldDecl::of_kind(FieldKind::Text)
            }
        }
    }
}

/// The refusal of `set` or `unset` for `parent`.
fn parent_is_moved() -> ApplyRefusal {
    ApplyRefusal::invalid_value("parent takes add and remove; the home changes by move".to_owned())
}

/// One record being changed by one edit.
struct Writer<'a> {
    slot: &'a mut Slot,
    node: &'a Node,
    /// Whether the record is unchangeable and the edit is one that is refused for it.
    guard_unchangeable: bool,
    new_id: &'a mut dyn FnMut() -> String,
}

impl Writer<'_> {
    fn set(&mut self, field: &str, value: &Value) -> Result<bool, ApplyRefusal> {
        let decls = field_decls(self.node);
        match self.part(field, &decls)? {
            Part::Type => {
                self.guard()?;
                Ok(replace(&mut self.slot.input.r#type, Some(text(value, field)?)))
            }
            Part::Title => Ok(replace(&mut self.slot.input.title, Some(text(value, field)?))),
            Part::Aliases => {
                let items = self.checked_many(&Part::Aliases, value, field)?;
                let aliases = items.into_iter().filter_map(|item| match item {
                    FieldValue::Text(alias) => Some(alias),
                    _ => None,
                });
                Ok(replace(&mut self.slot.input.aliases, Some(aliases.collect())))
            }
            Part::Sources => {
                let items = self.checked_many(&Part::Sources, value, field)?;
                Ok(replace(&mut self.slot.input.sources, Some(items)))
            }
            Part::Related => {
                let items = self.checked_many(&Part::Related, value, field)?;
                Ok(replace(&mut self.slot.input.related, Some(items)))
            }
            Part::Replaces => {
                let items = self.checked_many(&Part::Replaces, value, field)?;
                Ok(replace(&mut self.slot.input.replaces, Some(items)))
            }
            Part::Parent => Err(parent_is_moved()),
            Part::Declares => self.declares(field, Change::Set(value)),
            Part::Field => {
                self.guard()?;
                let decl = declared(&decls, field)?;
                let converted = convert(decl, value, field)?;
                self.check_read(decl, &converted, field)?;
                Ok(match self.slot.input.fields.get(field) {
                    Some(stored) if *stored == converted => false,
                    _ => {
                        self.slot.input.fields.insert(field.to_owned(), converted);
                        true
                    }
                })
            }
        }
    }

    fn unset(&mut self, field: &str) -> Result<bool, ApplyRefusal> {
        let decls = field_decls(self.node);
        match self.part(field, &decls)? {
            Part::Type => {
                self.guard()?;
                Ok(self.slot.input.r#type.take().is_some())
            }
            Part::Title => Ok(self.slot.input.title.take().is_some()),
            Part::Aliases => Ok(self.slot.input.aliases.take().is_some()),
            Part::Sources => Ok(self.slot.input.sources.take().is_some()),
            Part::Related => Ok(self.slot.input.related.take().is_some()),
            Part::Replaces => Ok(self.slot.input.replaces.take().is_some()),
            Part::Parent => Err(parent_is_moved()),
            Part::Declares => self.declares(field, Change::Unset),
            Part::Field => {
                self.guard()?;
                Ok(self.slot.input.fields.shift_remove(field).is_some())
            }
        }
    }

    fn add(&mut self, field: &str, value: &Value) -> Result<bool, ApplyRefusal> {
        let decls = field_decls(self.node);
        let part = self.part(field, &decls)?;
        match part {
            Part::Type | Part::Title => Err(not_many(field)),
            Part::Aliases | Part::Sources | Part::Related | Part::Replaces | Part::Parent => {
                let item = self.checked_one(&part, value, field)?;
                Ok(self.add_to_part(&part, item))
            }
            Part::Declares => self.declares(field, Change::Add(value)),
            Part::Field => {
                self.guard()?;
                let decl = declared(&decls, field)?;
                if !decl.many {
                    return Err(not_many(field));
                }
                let one = FieldDecl {
                    many: false,
                    ..decl.clone()
                };
                let item = convert_one(&one, value, field)?;
                self.check_read(&one, &item, field)?;
                match self.slot.input.fields.get_mut(field) {
                    None => {
                        self.slot
                            .input
                            .fields
                            .insert(field.to_owned(), FieldValue::Many(vec![item]));
                        Ok(true)
                    }
                    Some(FieldValue::Many(items)) => Ok(insert_item(items, item)),
                    Some(_) => Err(not_an_array(field)),
                }
            }
        }
    }

    fn remove(&mut self, field: &str, value: &Value) -> Result<bool, ApplyRefusal> {
        let decls = field_decls(self.node);
        let part = self.part(field, &decls)?;
        match part {
            Part::Type | Part::Title => Err(not_many(field)),
            Part::Aliases | Part::Sources | Part::Related | Part::Replaces | Part::Parent => {
                let item = convert_one(&part.element(), value, field)?;
                Ok(self.remove_from_part(&part, &item))
            }
            Part::Declares => self.declares(field, Change::Remove(value)),
            Part::Field => {
                self.guard()?;
                let item = match decls.get(field) {
                    Some(decl) if !decl.many => return Err(not_many(field)),
                    Some(decl) => convert_one(decl, value, field)?,
                    None => infer(value, field)?,
                };
                match self.slot.input.fields.get_mut(field) {
                    None => Ok(false),
                    Some(FieldValue::Many(items)) => Ok(remove_item(items, &item)),
                    Some(_) => Err(not_an_array(field)),
                }
            }
        }
    }

    fn content(&mut self, blob: Option<&BlobInput>) -> Result<bool, ApplyRefusal> {
        if self.node.input.home.is_none() {
            return Err(ApplyRefusal::invalid_value("the root holds no content".to_owned()));
        }
        self.guard()?;
        let input = &mut self.slot.input;
        let Some(blob) = blob else {
            if input.blob.is_none() {
                return Ok(false);
            }
            if self.node.children.is_empty() {
                return Err(ApplyRefusal::invalid_value(
                    "a file without content can't be kept; delete it instead".to_owned(),
                ));
            }
            input.blob = None;
            input.text = None;
            self.slot.content = Some(None);
            return Ok(true);
        };
        let (info, text) = blob_info(blob, input.blob.as_ref())?;
        let is_same = input.blob.as_ref().is_some_and(|held| {
            // A storage may keep a note's metadata in its file, and the size and hash are then not the text's.
            let same_text = text.is_some() && text == input.text;
            *held == info || (same_text && held.media_type == info.media_type && held.extension == info.extension)
        });
        if is_same {
            return Ok(false);
        }
        input.blob = Some(info);
        input.text = text;
        self.slot.content = Some(Some(blob.bytes.clone()));
        Ok(true)
    }

    fn patch(&mut self, field: Option<&str>, diff: &str) -> Result<bool, ApplyRefusal> {
        let input = &self.slot.input;
        let held = match field {
            None => input.text.as_deref(),
            Some("title") => input.title.as_deref(),
            Some(field) => match input.fields.get(field) {
                Some(FieldValue::Text(text)) => Some(text.as_str()),
                _ => None,
            },
        };
        let failed = |why: String| ApplyRefusal::new("patch_failed", why);
        let held = held.ok_or_else(|| failed("there is no text to change".to_owned()))?;
        let text = patch(held, diff).map_err(failed)?;
        match (field, &input.blob) {
            (Some(field), _) => self.set(field, &Value::from(text)),
            (None, blob) => {
                let blob = BlobInput {
                    media_type: blob.as_ref().map_or(MARKDOWN, |blob| &blob.media_type).to_owned(),
                    extension: blob.as_ref().map(|blob| blob.extension.clone()),
                    bytes: text.into_bytes(),
                };
                self.content(Some(&blob))
            }
        }
    }

    fn declares(&mut self, path: &str, change: Change) -> Result<bool, ApplyRefusal> {
        self.guard()?;
        match declares::edit(self.slot.input.declares.as_ref(), path, change)? {
            None => Ok(false),
            Some(new) => {
                self.slot.input.declares = new;
                Ok(true)
            }
        }
    }

    fn identify(&mut self) -> Result<bool, ApplyRefusal> {
        if self.slot.input.id.is_some() {
            return Ok(false);
        }
        self.slot.input.id = Some((self.new_id)());
        Ok(true)
    }

    /// The part a `FieldPath` names, or why it can't be written.
    fn part(&self, field: &str, decls: &FieldDecls) -> Result<Part, ApplyRefusal> {
        if field == "origin" || field.starts_with("origin.") {
            return Err(writes_origin("origin is written by `apply` itself, from `as`"));
        }
        if declares::is_path(field) {
            return Ok(Part::Declares);
        }
        if field.contains('.') {
            return Err(ApplyRefusal::unsupported(format!(
                "{field:?} goes below a field; only whole fields and parts are written"
            )));
        }
        match field {
            "type" => Ok(Part::Type),
            "title" => Ok(Part::Title),
            "aliases" => Ok(Part::Aliases),
            "sources" => Ok(Part::Sources),
            "related" => Ok(Part::Related),
            "replaces" => Ok(Part::Replaces),
            "parent" => Ok(Part::Parent),
            "trait" | "view" | "mount" | "settings" => {
                Err(ApplyRefusal::unsupported(format!("{field:?} isn't written yet")))
            }
            "id" | "name" | "path" | "key" | "children" | "content" | "extension" => Err(ApplyRefusal::invalid_value(
                format!("{field:?} isn't a field that can be written; `identify` gives an id"),
            )),
            "media" if !decls.contains_key("media") => Err(ApplyRefusal::invalid_value(
                "\"media\" isn't a field that can be written".to_owned(),
            )),
            _ => Ok(Part::Field),
        }
    }

    fn guard(&self) -> Result<(), ApplyRefusal> {
        if self.guard_unchangeable {
            let message = format!("{:?} is unchangeable", self.node.path);
            return Err(ApplyRefusal::new("unchangeable", message));
        }
        Ok(())
    }

    /// An array part's values from JSON, each read back against its declaration.
    fn checked_many(&self, part: &Part, value: &Value, field: &str) -> Result<Vec<FieldValue>, ApplyRefusal> {
        let decl = FieldDecl {
            many: true,
            ..part.element()
        };
        let FieldValue::Many(items) = convert(&decl, value, field)? else {
            return Err(ApplyRefusal::invalid_value(format!("{field} takes an array")));
        };
        for item in &items {
            self.check_read(&part.element(), item, field)?;
        }
        Ok(items)
    }

    fn checked_one(&self, part: &Part, value: &Value, field: &str) -> Result<FieldValue, ApplyRefusal> {
        let decl = part.element();
        let item = convert_one(&decl, value, field)?;
        self.check_read(&decl, &item, field)?;
        Ok(item)
    }

    fn add_to_part(&mut self, part: &Part, item: FieldValue) -> bool {
        let input = &mut self.slot.input;
        match (part, item) {
            (Part::Aliases, FieldValue::Text(alias)) => {
                let aliases = input.aliases.get_or_insert_default();
                let present = aliases.contains(&alias);
                if !present {
                    aliases.push(alias);
                }
                !present
            }
            (Part::Sources, item) => insert_item(input.sources.get_or_insert_default(), item),
            (Part::Related, item) => insert_item(input.related.get_or_insert_default(), item),
            (Part::Replaces, item) => insert_item(input.replaces.get_or_insert_default(), item),
            (Part::Parent, item) => insert_item(input.parent.get_or_insert_default(), item),
            (Part::Type | Part::Title | Part::Aliases | Part::Field | Part::Declares, _) => false,
        }
    }

    fn remove_from_part(&mut self, part: &Part, item: &FieldValue) -> bool {
        let input = &mut self.slot.input;
        match part {
            Part::Aliases => {
                let FieldValue::Text(alias) = item else {
                    return false;
                };
                input.aliases.as_mut().is_some_and(|aliases| {
                    let before = aliases.len();
                    aliases.retain(|held| held != alias);
                    aliases.len() != before
                })
            }
            Part::Sources => input.sources.as_mut().is_some_and(|items| remove_item(items, item)),
            Part::Related => input.related.as_mut().is_some_and(|items| remove_item(items, item)),
            Part::Replaces => input.replaces.as_mut().is_some_and(|items| remove_item(items, item)),
            Part::Parent => input.parent.as_mut().is_some_and(|items| remove_item(items, item)),
            Part::Type | Part::Title | Part::Field | Part::Declares => false,
        }
    }

    /// Reads the value back as reading the record would: a value invalid for its declaration is refused, and so is
    /// an invalid or unknown entry of a group. Other problems are warnings and come out of the loaded graph.
    fn check_read(&self, decl: &FieldDecl, value: &FieldValue, field: &str) -> Result<(), ApplyRefusal> {
        let mut reader = Reader {
            source_kinds: &self.node.scope.source_kinds,
            problems: Vec::new(),
        };
        let read = reader.read(decl, value, field);
        let refusing = reader
            .problems
            .iter()
            .find(|problem| matches!(problem.code.as_str(), "invalid_value" | "unknown_field"));
        if let Some(problem) = refusing {
            let code = if problem.code == "unknown_field" {
                "unknown_field"
            } else {
                "invalid_value"
            };
            return Err(ApplyRefusal::new(code, problem.message.clone()));
        }
        match read {
            Some(_) => Ok(()),
            None => Err(ApplyRefusal::invalid_value(format!(
                "the value of {field:?} is invalid for it"
            ))),
        }
    }
}

fn declared<'d>(decls: &'d FieldDecls, field: &str) -> Result<&'d FieldDecl, ApplyRefusal> {
    decls.get(field).map(|decl| &**decl).ok_or_else(|| unknown_field(field))
}

fn unknown_field(field: &str) -> ApplyRefusal {
    ApplyRefusal::new(
        "unknown_field",
        format!("the field {field:?} is neither built in nor declared here"),
    )
}

fn text(value: &Value, field: &str) -> Result<String, ApplyRefusal> {
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| ApplyRefusal::invalid_value(format!("{field} takes a string")))
}

pub(crate) fn not_many(field: &str) -> ApplyRefusal {
    ApplyRefusal::invalid_value(format!("{field:?} holds one value; use set"))
}

fn not_an_array(field: &str) -> ApplyRefusal {
    ApplyRefusal::invalid_value(format!("{field:?} is stored as something other than an array"))
}

/// The built-in parts an origin lists, besides `declares` and what is below it.
const CONFIRMED_PARTS: [&str; 12] = [
    "type", "title", "aliases", "sources", "related", "replaces", "parent", "content", "trait", "view", "mount",
    "settings",
];

fn writes_origin(message: &str) -> ApplyRefusal {
    ApplyRefusal::new("writes_origin", message.to_owned())
}

/// Records in the origin of a record that its part `part` was written as `who`, if the `apply` has a writer; whether
/// the origin changed. An agent lists the part when `changed` it. A person takes it out whether or not the value was
/// already that, since they wrote it. An import lists nothing.
fn mark(input: &mut RecordInput, who: Option<Who>, part: &str, changed: bool) -> bool {
    let Some(who) = who else {
        return false;
    };
    let mut origin = input.origin.take().unwrap_or_default();
    let marked = match who {
        Who::Agent => changed && origin.add(part),
        Who::Person => origin.clear(part),
        Who::Import => false,
    };
    input.origin = (!origin.is_empty()).then_some(origin);
    marked
}

/// The origin of a record `who` created: `by`, and for an agent every part it gave.
fn created_by<'a>(who: Who, parts: impl IntoIterator<Item = &'a str>) -> Origin {
    let mut origin = Origin {
        by: Some(who),
        ..Default::default()
    };
    if who == Who::Agent {
        origin.unconfirmed.extend(parts.into_iter().map(str::to_owned));
    }
    origin
}

/// The parts a copy holds that an agent wrote by copying: not its name or home, and not the aliases, secondary
/// parents and id a copy doesn't take.
fn held_parts(input: &RecordInput) -> impl Iterator<Item = &str> {
    let parts = [
        ("type", input.r#type.is_some()),
        ("title", input.title.is_some()),
        ("sources", input.sources.is_some()),
        ("related", input.related.is_some()),
        ("replaces", input.replaces.is_some()),
    ];
    let held = parts.into_iter().filter(|(_, held)| *held).map(|(part, _)| part);
    let fields = input.fields.keys().map(String::as_str);
    let rest = [
        ("content", input.blob.is_some()),
        ("declares", input.declares.is_some()),
        ("trait", input.r#trait.is_some()),
        ("view", input.view.is_some()),
        ("mount", input.mount.is_some()),
        ("settings", input.settings.is_some()),
    ];
    held.chain(fields)
        .chain(rest.into_iter().filter(|(_, held)| *held).map(|(part, _)| part))
}

/// Sets a value, and whether it was a change.
fn replace<T: PartialEq>(held: &mut T, new: T) -> bool {
    if *held == new {
        return false;
    }
    *held = new;
    true
}

fn insert_item(items: &mut Vec<FieldValue>, item: FieldValue) -> bool {
    if items.contains(&item) {
        return false;
    }
    items.push(item);
    true
}

fn remove_item(items: &mut Vec<FieldValue>, item: &FieldValue) -> bool {
    let before = items.len();
    items.retain(|held| held != item);
    items.len() != before
}
