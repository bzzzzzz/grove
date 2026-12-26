//! Suggestions: edits that wait for a person, each a note in the graph's `Inbox/Suggestions`.
//!
//! A suggestion holds the edits of an `apply`, as they were given. What they would change is worked out anew each time it is
//! read, against the graph as it is then; accepting one is one `apply` of its edits and of taking the note away. So a
//! suggestion never writes to what it is about before a person has said yes.

use crate::capture::{self, Capture, find_free_name, stage};
use crate::error::{ApplyError, io_error};
use crate::hashes::Hashes;
use crate::read::{ReadFolder, hex, read_folder_with};
use crate::{Written, apply_locked, journal, write};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;
use typed_graph_core::{ApplyOptions, ApplyRefusal, Edit, EditRef, Graph, Problem, Ref, SUGGESTIONS, Writer, key_of};

/// The field a suggestion's note keeps it in, declared on the folder of the suggestions.
const FIELD: &str = "suggestion";
const INBOX: &str = "Inbox";

/// How a suggestion stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Waits for the person.
    #[default]
    Open,
    /// Waits for who made it, to look again at what the person said.
    Asked,
    /// Nothing usable came of trying to make one.
    Failed,
}

/// A suggestion as its maker gives it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    /// The path of the capture or record it is mainly about.
    pub about: Option<String>,
    pub title: Option<String>,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub edits: Vec<Value>,
    pub sure: Option<bool>,
    #[serde(default)]
    pub state: State,
    /// Who suggests it, when that isn't an extension.
    pub by: Option<String>,
}

/// What the person said about a suggestion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Comment {
    pub at: String,
    pub text: String,
}

/// What the note keeps, under [`FIELD`].
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    by: Option<String>,
    made: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    sure: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    about: Option<Value>,
    /// The digest of what it is about, as that was.
    #[serde(skip_serializing_if = "Option::is_none")]
    of: Option<String>,
    /// As JSON: fields hold no edits.
    edits: String,
    /// The digest of what each edit overwrites, as that was; as JSON, with a null for an edit that overwrites nothing.
    was: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    comments: Vec<Comment>,
}

/// What a suggestion is about, as it is now.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct About {
    /// With the extension of a file, so that it finds this record and no other.
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Whether it is a capture that still waits in the inbox.
    pub in_inbox: bool,
    /// It isn't there any more.
    pub gone: bool,
    /// It has changed since the suggestion was made.
    pub changed: bool,
}

/// What one edit would change.
#[derive(Debug, Clone, Serialize)]
pub struct Change {
    /// The edit, by its place in the list.
    pub edit: usize,
    pub kind: String,
    /// The record it changes, where that will be; where it is now when the suggestion can't be accepted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// What is there now: a value, a text, or the path of what is moved.
    #[serde(skip_serializing_if = "Value::is_null")]
    pub before: Value,
    /// What will be: for `add` and `remove`, the one value.
    #[serde(skip_serializing_if = "Value::is_null")]
    pub after: Value,
    /// What it overwrites isn't what it was when this was suggested.
    pub stale: bool,
    /// A folder to make that is there by now, so nothing is done.
    pub exists: bool,
}

/// A suggestion with what it would change in the graph as it is now.
#[derive(Debug, Clone, Serialize)]
pub struct Suggestion {
    pub id: String,
    pub path: String,
    pub title: String,
    pub state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    pub made: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sure: Option<bool>,
    pub why: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<About>,
    pub edits: Vec<Value>,
    pub changes: Vec<Change>,
    pub comments: Vec<Comment>,
    /// Why it can't be accepted as it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<ApplyRefusal>,
    /// Stands for all that is said here. What acts on a suggestion names it, so that nothing is done to one that the
    /// person hasn't seen.
    pub basis: String,
}

/// Keeps a suggestion, all or nothing. Refused when its edits couldn't be applied now. With a `file`, a copy of that is put
/// in the inbox in the same step, and the suggestion is about it: its edits name it `Inbox/<its name>`, also when it gets
/// another name there.
pub fn suggest(
    root: &Path,
    mut draft: Draft,
    file: Option<&Path>,
    now: &str,
    hashes: &mut Hashes,
) -> Result<Suggestion, ApplyError> {
    // Copied before the lock is taken, as a capture is.
    let staged = file
        .map(|file| stage(root, &Capture::Path(file.to_path_buf())))
        .transpose()?;
    let _lock = lock(root)?;
    let mut captured = None;
    if let Some(staged) = staged {
        let name = staged.name.clone();
        let path = capture::place_locked(root, staged, None, false, hashes)?;
        let given = format!("{INBOX}/{name}");
        draft.edits.iter_mut().for_each(|edit| rename(edit, &given, &path));
        draft.about = Some(path.clone());
        captured = Some(path);
    }
    let made = suggest_locked(root, draft, now, hashes);
    if let (Err(_), Some(path)) = (&made, captured) {
        // It came with the suggestion, and its original is where it was.
        let _ = capture::remove(&root.join(path));
    }
    made
}

fn lock(root: &Path) -> Result<journal::WriteLock, ApplyError> {
    let lock = journal::WriteLock::take(root)?;
    journal::run_pending(root)?;
    Ok(lock)
}

/// Writes another path wherever an edit names this one.
fn rename(value: &mut Value, from: &str, to: &str) {
    match value {
        Value::Object(entries) => {
            for (key, value) in entries.iter_mut() {
                if key == "path" && value == from {
                    *value = Value::from(to);
                } else {
                    rename(value, from, to);
                }
            }
        }
        Value::Array(values) => values.iter_mut().for_each(|value| rename(value, from, to)),
        _ => {}
    }
}

fn suggest_locked(root: &Path, draft: Draft, now: &str, hashes: &mut Hashes) -> Result<Suggestion, ApplyError> {
    let read = read(root, hashes)?;
    let about = draft
        .about
        .as_deref()
        .map(|about| read.graph.resolve(&Ref::parse(about)));
    let about = about.transpose().map_err(ApplyRefusal::from)?;
    if draft.edits.is_empty() && about.is_none() {
        return Err(ApplyRefusal::new("invalid_value", "it suggests nothing, and is about nothing".to_owned()).into());
    }
    if let Some(about) = about.filter(|&about| read.is_capture(about)) {
        let path = read.path(about);
        // Two would each file the same thing.
        if read.kept().any(|(_, kept)| read.find_about(&kept) == Some(about)) {
            return Err(ApplyRefusal::new("already_suggested", format!("there is a suggestion about {path:?}")).into());
        }
    }
    let kept = read.keep(&draft, about, now.to_owned(), Vec::new())?;
    let title = draft
        .title
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| about.map_or_else(|| "Suggestion".to_owned(), |about| read.graph.view(about, false).title));
    let folder = root.join(SUGGESTIONS);
    let name =
        find_free_name(&folder, &format!("{}.md", capture::title_of(&title)), false).map_err(io_error(&folder))?;
    let id = name.strip_suffix(".md").unwrap_or(&name).to_owned();

    let mut edits = Vec::new();
    let is_there = |path: &str| read.graph.resolve(&Ref::Path(path.to_owned())).is_ok();
    let declaration = json!({"kind": "group", "description": "Edits that wait for a person", "fields": {
        "state": {"kind": "choice", "choices": ["open", "asked", "failed"]},
        "by": {"kind": "text"},
        "made": {"kind": "text"},
        "sure": {"kind": "boolean"},
        "about": {"kind": "link"},
        "of": {"kind": "text", "description": "The digest of what it is about, when this was suggested"},
        "edits": {"kind": "text", "description": "The edits, as JSON"},
        "was": {"kind": "text", "description": "The digests of what the edits overwrite, when this was suggested"},
        "comments": {"kind": "group", "many": true, "ordered": true, "fields": {
            "at": {"kind": "text"}, "text": {"kind": "text"},
        }},
    }});
    if !is_there(INBOX) {
        edits.push(json!({"create": {"under": {"path": ""}, "name": INBOX}}));
    }
    if !is_there(SUGGESTIONS) {
        let (_, name) = SUGGESTIONS.rsplit_once('/').unwrap_or_default();
        edits.push(json!({"create": {"under": {"path": INBOX}, "name": name}}));
    }
    let declared = read
        .graph
        .resolve(&Ref::Path(SUGGESTIONS.to_owned()))
        .ok()
        .and_then(|folder| {
            let declares = read.graph.view(folder, false).declares?;
            declares.fields.contains_key(FIELD).then_some(())
        });
    if declared.is_none() {
        let field = format!("declares.fields.{FIELD}");
        edits.push(json!({"set": {"path": SUGGESTIONS}, "field": field, "value": declaration}));
    }
    edits.push(json!({"create": {
        "under": {"path": SUGGESTIONS}, "name": id, "title": title,
        "fields": {FIELD: kept},
        "content": text(&draft.why),
    }}));
    write_note(root, &edits, hashes)?;
    find(root, &id, hashes)
}

fn text(text: &str) -> Value {
    let bytes = STANDARD.encode(text);
    json!({"mediaType": "text/markdown", "extension": "md", "bytes": bytes})
}

/// Writes to the note alone, without a commit: only what comes of a suggestion is the graph's history.
fn write_note(root: &Path, edits: &[Value], hashes: &mut Hashes) -> Result<(), ApplyError> {
    let edits = parse(edits)?;
    apply_locked(root, &edits, &ApplyOptions::default(), false, hashes).map(|_| ())
}

fn parse(edits: &[Value]) -> Result<Vec<Edit>, ApplyRefusal> {
    let parsed = edits.iter().enumerate().map(|(number, edit)| {
        serde_json::from_value(edit.clone()).map_err(|error| {
            let mut refusal = ApplyRefusal::new("invalid_edits", format!("the edits are not valid: {error}"));
            refusal.edit = Some(number);
            refusal
        })
    });
    parsed.collect()
}

/// All suggestions, the oldest first.
pub fn suggestions(root: &Path, hashes: &mut Hashes) -> Result<Vec<Suggestion>, ApplyError> {
    let read = read(root, hashes)?;
    let mut found: Vec<Suggestion> = read.kept().map(|(note, kept)| read.show(note, kept)).collect();
    found.sort_by(|a, b| (&a.made, &a.id).cmp(&(&b.made, &b.id)));
    Ok(found)
}

/// The suggestion of this id.
pub fn find(root: &Path, id: &str, hashes: &mut Hashes) -> Result<Suggestion, ApplyError> {
    let read = read(root, hashes)?;
    let note = read.find_note(id)?;
    let kept = read.read_note(note);
    Ok(read.show(note, kept))
}

/// Makes the suggested edits as the person's and takes the suggestion away, in one `apply`.
pub fn accept(
    root: &Path,
    id: &str,
    basis: &str,
    options: &ApplyOptions,
    hashes: &mut Hashes,
) -> Result<Written, ApplyError> {
    let _lock = lock(root)?;
    let read = read(root, hashes)?;
    let suggestion = read.seen(id, basis)?;
    if let Some(problem) = suggestion.problem {
        return Err(problem.into());
    }
    let (_, mut edits) = read.edits_to_make(&suggestion.edits)?;
    edits.extend(parse(&[json!({"delete": {"path": suggestion.path}})])?);
    let options = ApplyOptions {
        r#as: Some(Writer::Person),
        reason: options
            .reason
            .clone()
            .or_else(|| Some(format!("Accept: {}", suggestion.title))),
        ..options.clone()
    };
    apply_locked(root, &edits, &options, true, hashes)
}

/// Deletes the suggestion, and the capture it is about when that still waits in the inbox. For good.
pub fn reject(root: &Path, id: &str, basis: &str, hashes: &mut Hashes) -> Result<Suggestion, ApplyError> {
    let _lock = lock(root)?;
    let suggestion = read(root, hashes)?.seen(id, basis)?;
    let mut edits = vec![json!({"delete": {"path": suggestion.path}})];
    if let Some(about) = suggestion.about.as_ref().filter(|about| about.in_inbox) {
        edits.push(json!({"delete": {"path": about.path}, "subtree": true}));
    }
    write_note(root, &edits, hashes)?;
    Ok(suggestion)
}

/// Puts other edits in the suggestion's place, and the reason when one is given. The comments stay.
pub fn revise(root: &Path, id: &str, basis: &str, draft: Draft, hashes: &mut Hashes) -> Result<Suggestion, ApplyError> {
    let _lock = lock(root)?;
    let read = read(root, hashes)?;
    let suggestion = read.seen(id, basis)?;
    let note = read.find_note(id)?;
    let before = read.read_note(note);
    let about = read.find_about(&before);
    let mut kept = read.keep(&draft, about, before.made, before.comments)?;
    kept.by = before.by;
    kept.sure = draft.sure.or(before.sure);
    if about.is_none() {
        kept.about = before.about;
    }
    let note = json!({"path": suggestion.path});
    let mut edits = vec![json!({"set": note, "field": FIELD, "value": kept})];
    if !draft.why.is_empty() {
        edits.push(json!({"content": note, "blob": text(&draft.why)}));
    }
    if let Some(title) = draft.title {
        edits.push(json!({"set": note, "field": "title", "value": title}));
    }
    write_note(root, &edits, hashes)?;
    find(root, id, hashes)
}

/// Adds what the person says, if anything, and has who made the suggestion look at it again.
pub fn comment(root: &Path, id: &str, said: &str, now: &str, hashes: &mut Hashes) -> Result<Suggestion, ApplyError> {
    let _lock = lock(root)?;
    let read = read(root, hashes)?;
    let note = read.find_note(id)?;
    let mut kept = read.read_note(note);
    kept.state = State::Asked;
    if !said.trim().is_empty() {
        kept.comments.push(Comment {
            at: now.to_owned(),
            text: said.trim().to_owned(),
        });
    }
    let note = json!({"path": read.path(note)});
    write_note(root, &[json!({"set": note, "field": FIELD, "value": kept})], hashes)?;
    find(root, id, hashes)
}

/// The graph as it was read.
struct Read {
    folder: ReadFolder,
    graph: Graph,
    storage_problems: Vec<Vec<Problem>>,
}

fn read(root: &Path, hashes: &mut Hashes) -> Result<Read, ApplyError> {
    let folder = read_folder_with(root, hashes)?;
    Ok(Read {
        graph: Graph::load(folder.records.clone()),
        storage_problems: folder.records.iter().map(|record| record.problems.clone()).collect(),
        folder,
    })
}

fn digest(value: &Value) -> String {
    hex(&Sha256::digest(value.to_string().as_bytes()))
}

impl Read {
    /// The path of a record, with the extension of a file.
    fn path(&self, idx: usize) -> String {
        path_of(&self.graph, idx)
    }

    fn is_capture(&self, idx: usize) -> bool {
        let path = key_path(&self.path(idx));
        let inbox = format!("{}/", key_of(INBOX));
        path.strip_prefix(&inbox)
            .is_some_and(|rest| !rest.contains('/') && path != key_path(SUGGESTIONS))
    }

    /// The notes of the suggestions.
    fn notes(&self) -> Vec<usize> {
        let folder = self.graph.resolve(&Ref::Path(SUGGESTIONS.to_owned())).ok();
        let folder = folder.filter(|&folder| key_path(&self.path(folder)) == key_path(SUGGESTIONS));
        let records = self.folder.records.iter().enumerate();
        records
            .filter(|(_, record)| folder.is_some() && record.home == folder && record.fields.contains_key(FIELD))
            .map(|(idx, _)| idx)
            .collect()
    }

    fn kept(&self) -> impl Iterator<Item = (usize, Kept)> {
        self.notes().into_iter().map(|note| (note, self.read_note(note)))
    }

    fn find_note(&self, id: &str) -> Result<usize, ApplyRefusal> {
        let found = self
            .notes()
            .into_iter()
            .find(|&note| self.folder.records[note].name == id);
        found.ok_or_else(|| ApplyRefusal::new("not_found", format!("there is no suggestion {id:?}")))
    }

    /// What a note keeps. One that somebody has changed so that it can't be read suggests nothing any more.
    fn read_note(&self, note: usize) -> Kept {
        let fields = self.graph.view(note, false).fields;
        let held = fields.get(FIELD).cloned().unwrap_or_default();
        serde_json::from_value(held).unwrap_or_default()
    }

    fn find_about(&self, kept: &Kept) -> Option<usize> {
        let path = kept.about.as_ref()?["to"]["path"].as_str()?;
        self.graph.resolve(&Ref::Path(path.to_owned())).ok()
    }

    /// Stands for a record and all below it.
    fn state_of(&self, idx: usize) -> String {
        let mut revisions = vec![self.graph.revision(idx)];
        let mut within = vec![false; self.folder.records.len()];
        within[idx] = true;
        // Each record comes after its home.
        for (below, record) in self.folder.records.iter().enumerate().skip(idx + 1) {
            if record.home.is_some_and(|home| within[home]) {
                within[below] = true;
                revisions.push(self.graph.revision(below));
            }
        }
        digest(&json!(revisions))
    }

    /// What to keep of a draft, refused when it couldn't be accepted now.
    fn keep(
        &self,
        draft: &Draft,
        about: Option<usize>,
        made: String,
        comments: Vec<Comment>,
    ) -> Result<Kept, ApplyRefusal> {
        let preview = self.preview(&draft.edits, &[]);
        if let Some(problem) = preview.problem.filter(|_| !draft.edits.is_empty()) {
            return Err(problem);
        }
        let was: Vec<Option<String>> = preview.changes.iter().map(overwritten).collect();
        Ok(Kept {
            state: draft.state,
            by: draft.by.clone(),
            made,
            sure: draft.sure,
            about: about.map(|about| json!({"to": {"path": self.path(about)}})),
            of: about.map(|about| self.state_of(about)),
            edits: Value::from(draft.edits.clone()).to_string(),
            was: json!(was).to_string(),
            comments,
        })
    }

    /// The edits still to be made, each with its place among those suggested. A folder that is there by now isn't made again.
    fn edits_to_make(&self, edits: &[Value]) -> Result<(Vec<usize>, Vec<Edit>), ApplyRefusal> {
        let edits = parse(edits)?;
        let left = edits.into_iter().enumerate().filter(|(_, edit)| !self.is_made(edit));
        Ok(left.unzip())
    }

    fn is_made(&self, edit: &Edit) -> bool {
        let Edit::Create(create) = edit else {
            return false;
        };
        let EditRef::Ref(under) = &create.under else {
            return false;
        };
        let Ok(home) = self.graph.resolve(under) else {
            return false;
        };
        let key = key_of(&create.name);
        create.content.is_none()
            && self
                .folder
                .records
                .iter()
                .any(|record| record.home == Some(home) && record.blob.is_none() && key_of(&record.name) == key)
    }

    fn preview(&self, given: &[Value], was: &[Option<String>]) -> Preview {
        let mut changes: Vec<Change> = given
            .iter()
            .enumerate()
            .map(|(edit, given)| describe(edit, given))
            .collect();
        let (numbers, edits) = match self.edits_to_make(given) {
            Ok(edits) => edits,
            Err(problem) => return Preview::refused(changes, problem),
        };
        let options = ApplyOptions {
            r#as: Some(Writer::Person),
            dry_run: true,
            ..Default::default()
        };
        let applied = typed_graph_core::apply(self.folder.records.clone(), &edits, &options, &mut || "new".to_owned())
            .map_err(ApplyError::from)
            .and_then(|outcome| {
                let layout = &self.folder.layout;
                write::plan(&layout[0].path, &outcome, layout, &self.storage_problems).map(|_| outcome)
            });
        let mut problem = None;
        let outcome = match applied {
            Ok(outcome) => Some(outcome),
            Err(ApplyError::Refused(mut refusal)) => {
                refusal.edit = refusal.edit.and_then(|edit| numbers.get(edit).copied());
                problem = Some(refusal);
                None
            }
            Err(other) => {
                problem = Some(ApplyRefusal::new("files.unwritable", other.to_string()));
                None
            }
        };
        let after = outcome.as_ref().map(|outcome| Graph::load(outcome.records.clone()));
        for change in &mut changes {
            let made = numbers.iter().position(|&number| number == change.edit);
            change.exists = made.is_none();
            let Some(made) = made else {
                continue;
            };
            let edit = &edits[made];
            let target = outcome.as_ref().and_then(|outcome| outcome.targets[made]);
            let origin = match (&outcome, target) {
                (Some(outcome), Some(target)) => outcome.origins[target],
                // Deleted, or nothing could be applied.
                _ => match edit.target() {
                    Some(EditRef::Ref(target)) => self.graph.resolve(target).ok(),
                    _ => None,
                },
            };
            match (&after, target, origin) {
                (Some(after), Some(target), _) => {
                    change.path = Some(path_of(after, target));
                    change.title = Some(after.view(target, false).title);
                }
                (_, _, Some(origin)) => {
                    change.path = Some(self.path(origin));
                    change.title = Some(self.graph.view(origin, false).title);
                }
                _ => {}
            }
            let text_after = || Some(after.as_ref()?.text(target?)?.to_owned());
            match edit {
                Edit::Content { .. } | Edit::Patch { field: None, .. } => {
                    change.before = origin
                        .and_then(|origin| self.graph.text(origin))
                        .map_or(Value::Null, Value::from);
                    if change.before.is_null() {
                        // A file that is no text: at least that it is another one shows.
                        let blob = origin.and_then(|origin| self.graph.blob(origin));
                        change.before = json!(blob);
                    }
                    if let Some(text) = text_after() {
                        change.after = Value::from(text);
                    }
                }
                Edit::Patch { field: Some(field), .. } => {
                    change.before = origin.map_or(Value::Null, |origin| value_of(&self.graph, origin, field));
                    if let (Some(after), Some(target)) = (&after, target) {
                        change.after = value_of(after, target, field);
                    }
                }
                Edit::Set { field, .. } | Edit::Unset { field, .. } => {
                    change.before = origin.map_or(Value::Null, |origin| value_of(&self.graph, origin, field));
                }
                Edit::Move { .. } => {
                    change.before = origin.map_or(Value::Null, |origin| Value::from(self.path(origin)));
                    if let Some(path) = change.path.as_ref().filter(|_| after.is_some()) {
                        change.after = Value::from(path.as_str());
                    }
                }
                _ => {}
            }
            let was = was.get(change.edit).cloned().flatten();
            change.stale = was.is_some() && was != overwritten(change);
        }
        Preview { changes, problem }
    }

    fn show(&self, note: usize, kept: Kept) -> Suggestion {
        let record = self.graph.view(note, false);
        let edits: Vec<Value> = serde_json::from_str(&kept.edits).unwrap_or_default();
        let was: Vec<Option<String>> = serde_json::from_str(&kept.was).unwrap_or_default();
        let mut preview = self.preview(&edits, &was);
        if edits.is_empty() {
            let message = "it suggests nothing yet".to_owned();
            preview.problem = Some(ApplyRefusal::new("nothing_suggested", message));
        }
        let found = self.find_about(&kept);
        let about = kept
            .about
            .as_ref()
            .and_then(|about| about["to"]["path"].as_str())
            .map(|path| About {
                path: found.map_or_else(|| path.to_owned(), |found| self.path(found)),
                title: found.map(|found| self.graph.view(found, false).title),
                in_inbox: found.is_some_and(|found| self.is_capture(found)),
                gone: found.is_none(),
                changed: found.is_some_and(|found| Some(self.state_of(found)) != kept.of),
            });
        let seen = json!([
            record.revision,
            preview.changes,
            preview.problem,
            about,
            found.map(|found| self.state_of(found))
        ]);
        Suggestion {
            id: record.name,
            path: self.path(note),
            title: record.title,
            state: kept.state,
            by: kept.by,
            made: kept.made,
            sure: kept.sure,
            why: self.graph.text(note).unwrap_or_default().trim().to_owned(),
            about,
            edits,
            changes: preview.changes,
            comments: kept.comments,
            problem: preview.problem,
            basis: digest(&seen),
        }
    }

    /// The suggestion, refused when it or what it would change isn't what the caller saw.
    fn seen(&self, id: &str, basis: &str) -> Result<Suggestion, ApplyRefusal> {
        let note = self.find_note(id)?;
        let suggestion = self.show(note, self.read_note(note));
        if suggestion.basis == basis {
            return Ok(suggestion);
        }
        let message = format!("{id:?}, or what it would change, isn't what it was when it was read: look at it again");
        Err(ApplyRefusal::new("conflict", message))
    }
}

struct Preview {
    changes: Vec<Change>,
    problem: Option<ApplyRefusal>,
}

impl Preview {
    fn refused(changes: Vec<Change>, problem: ApplyRefusal) -> Preview {
        Preview {
            changes,
            problem: Some(problem),
        }
    }
}

/// What the edit itself says of what it changes.
fn describe(edit: usize, given: &Value) -> Change {
    let kind = given
        .as_object()
        .and_then(|given| given.keys().next().cloned())
        .unwrap_or_default();
    let after = match kind.as_str() {
        "create" => given["create"].clone(),
        "move" | "copy" => given["to"].clone(),
        "patch" => given["diff"].clone(),
        _ => given["value"].clone(),
    };
    Change {
        edit,
        kind,
        path: None,
        title: None,
        field: given["field"].as_str().map(str::to_owned),
        before: Value::Null,
        after,
        stale: false,
        exists: false,
    }
}

/// The digest of what an edit takes the place of. A patch says itself what has to be there.
fn overwritten(change: &Change) -> Option<String> {
    let overwrites = ["set", "unset", "content"].contains(&change.kind.as_str());
    overwrites.then(|| digest(&change.before))
}

fn path_of(graph: &Graph, idx: usize) -> String {
    let record = graph.view(idx, false);
    match graph.blob(idx) {
        Some(blob) if record.children.is_empty() && !blob.extension.is_empty() => {
            format!("{}.{}", record.path, blob.extension)
        }
        _ => record.path,
    }
}

fn key_path(path: &str) -> String {
    path.split('/').map(key_of).collect::<Vec<_>>().join("/")
}

/// What a record holds for a field path, as it is stored.
fn value_of(graph: &Graph, idx: usize, field: &str) -> Value {
    let record = graph.view(idx, false);
    if let Some(value) = record.fields.get(field) {
        return value.clone();
    }
    if field == "title" && record.title == record.name {
        return Value::Null;
    }
    let is_part = ["type", "title", "aliases", "sources", "related", "replaces"].contains(&field);
    let below = field.strip_prefix("declares.");
    let record = serde_json::to_value(record).unwrap_or_default();
    match below {
        Some(below) => below
            .split('.')
            .fold(record["declares"].clone(), |at, name| at[name].clone()),
        None if is_part => record[field].clone(),
        None => Value::Null,
    }
}
