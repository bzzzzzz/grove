//! Planning the files an `apply` writes: where each record's folder, blob and metadata go, and what is moved,
//! written and removed to get there.
//!
//! Everything on disk is an entry: a name in the folder of a record. A record's folder, its blob's file, its metadata
//! file and, for a folder, its declarations are each an entry. An entry that is the same before and after, the same
//! name in the same record's folder, stays where it is, and goes along when the folder does. Another entry is
//! moved; new bytes are written at the entry they belong to, and the old one is removed when it differs; an entry
//! that is gone is removed. The journal puts it in order (see `journal.rs`).

use crate::declarations;
use crate::error::{ApplyError, WriteError};
use crate::ignore::Ignored;
use crate::journal::Plan;
use crate::metadata::{body, front_matter};
use crate::read::{GRAPH_FILE, Layout, MARKDOWN, MetadataPlace, NODE_FILE, TREE_FILE, beside, hash_of, split_name};
use crate::render::render_metadata;
use crate::tree_file;
use crate::update::update;
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use typed_graph_core::{ApplyRefusal, Declarations, Outcome, Problem, RecordInput};

/// What is to be written, and what the blobs it writes are.
#[derive(Debug, Default)]
pub struct Planned {
    pub plan: Plan,
    /// The records whose blob file is written, with the size and hash of the file as it will be. For a markdown
    /// note with its metadata at the top, that is the file with the block, not the text the edit gave.
    pub blobs: Vec<(usize, u64, String)>,
}

/// The plan, and the paths it fills, which are checked at the end.
#[derive(Default)]
struct Draft {
    planned: Planned,
    /// The paths a new folder, a moved entry or a new file is put at.
    fills: Vec<PathBuf>,
    /// The paths a write replaces the file at, which nothing else may be put at.
    replaced: Vec<PathBuf>,
}

impl Draft {
    fn write(&mut self, target: PathBuf, bytes: Vec<u8>, replaces: bool) {
        if replaces {
            self.replaced.push(target.clone());
        } else {
            self.fills.push(target.clone());
        }
        self.planned.plan.writes.push((target, bytes));
    }

    fn move_entry(&mut self, from: PathBuf, to: PathBuf) {
        self.fills.push(to.clone());
        self.planned.plan.moves.push((from, to));
    }

    fn folder(&mut self, path: PathBuf) {
        self.fills.push(path.clone());
        self.planned.plan.folders.push(path);
    }
}

/// The files to write, move and remove for an outcome that changes something. `layout` is where the records the
/// edits started from sit on disk, and `root` the graph's folder.
pub fn plan(root: &Path, outcome: &Outcome, layout: &[Layout], read: &[Vec<Problem>]) -> Result<Planned, ApplyError> {
    refuse_unreadable_metadata(outcome, layout, read)?;
    let planner = Planner {
        root,
        outcome,
        layout,
        changed: outcome.changed.iter().copied().collect(),
        placed: Vec::new(),
    };
    let planner = Planner {
        placed: planner.place_records()?,
        ..planner
    };
    planner.refuse_ignored(&Ignored::read(root)?)?;
    let mut draft = Draft::default();
    for idx in 0..outcome.records.len() {
        planner.plan_record(idx, &mut draft)?;
    }
    planner.plan_deletions(&mut draft.planned.plan);
    refuse_taken(&draft)?;
    Ok(draft.planned)
}

/// A record whose metadata didn't parse reads as having none, and writing it would replace what is in the file.
/// The person fixes the file first. Deleting such a record loses nothing a person kept, so it is allowed, and so is
/// moving what is below a changed record: only the records the edits changed are written. A record whose metadata
/// the edits leave as it is, and which keeps it in a file of its own, is no exception to that. A copy has the
/// original's block and declarations, so an original that doesn't read, a `.tree.toml` too, can't be copied, even
/// when the edits delete it. A `.tree.toml` that doesn't parse reads as no declarations, so a record given some
/// would have it replaced: that is refused too.
fn refuse_unreadable_metadata(outcome: &Outcome, layout: &[Layout], read: &[Vec<Problem>]) -> Result<(), ApplyError> {
    let broken = |origin: usize, declarations: bool| {
        read[origin].iter().find(|problem| {
            problem.code == "files.invalid_metadata" && (declarations || problem.field.as_deref() != Some("declares"))
        })
    };
    let refuse = |problem: &Problem| -> Result<(), ApplyError> {
        let message = format!("{}; fix it before writing to this record", problem.message);
        Err(ApplyRefusal::new("files.invalid_metadata", message).into())
    };
    for &idx in &outcome.changed {
        let Some(origin) = outcome.origins[idx] else {
            continue;
        };
        let unreadable_tree = read[origin]
            .iter()
            .find(|problem| problem.code == "files.invalid_metadata" && problem.field.as_deref() == Some("declares"));
        if let (Some(problem), true) = (unreadable_tree, outcome.records[idx].declares.is_some()) {
            return refuse(problem);
        }
        let Some(problem) = broken(origin, false) else {
            continue;
        };
        let in_note = layout[origin]
            .blob_file
            .as_ref()
            .is_some_and(|file| fs::read_to_string(file).is_ok_and(|text| front_matter(&text).is_some()));
        if in_note || !outcome.metadata_kept.contains(&idx) {
            return refuse(problem);
        }
    }
    for &origin in outcome.copied.values() {
        if let Some(problem) = broken(origin, true) {
            return refuse(problem);
        }
    }
    Ok(())
}

/// A path to be filled that something is at already, such as a symlink the graph ignores, is refused: the rename
/// would fail halfway and every later command would stop at the journal. Unless the plan vacates the path, which on
/// a file system that ignores case may be the same one under another spelling. So is a path two records would be
/// written at, or one that a write replaces, and one inside a moved folder where the folder holds something already:
/// it is checked at the path it had before the move too.
fn refuse_taken(draft: &Draft) -> Result<(), ApplyError> {
    let plan = &draft.planned.plan;
    let removed: Vec<PathBuf> = plan
        .removed_files
        .iter()
        .chain(&plan.removed_folders)
        .chain(&plan.removed_empty_folders)
        .map(|path| lowercase(path))
        .collect();
    let vacated: Vec<PathBuf> = plan
        .moves
        .iter()
        .map(|(from, _)| lowercase(from))
        .chain(removed.iter().cloned())
        .collect();
    let taken = |path: &Path| {
        ApplyRefusal::new(
            "files.path_taken",
            format!("{} is there already, and isn't part of the graph", path.display()),
        )
    };
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let replaced: HashSet<PathBuf> = draft.replaced.iter().map(|path| lowercase(path)).collect();
    for path in &draft.fills {
        let folded = lowercase(path);
        if !seen.insert(folded.clone()) || replaced.contains(&folded) {
            let message = format!("two records would be written at {}", path.display());
            return Err(ApplyRefusal::new("files.path_taken", message).into());
        }
        let exists = |path: &Path| match fs::symlink_metadata(path) {
            Ok(_) => Ok(true),
            // A file where a folder is to be is vacated by the plan too, or refused when it is that one.
            Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => Ok(false),
            Err(source) => Err(ApplyError::from(WriteError::Io {
                path: path.to_path_buf(),
                source,
            })),
        };
        if exists(path)? && !vacated.iter().any(|gone| folded.starts_with(gone)) {
            return Err(taken(path).into());
        }
        // Inside a moved folder: what the folder holds at the same place goes along with it.
        for (from, to) in &plan.moves {
            let Ok(rest) = path.strip_prefix(to) else {
                continue;
            };
            if rest.as_os_str().is_empty() {
                continue;
            }
            let old = from.join(rest);
            let old_folded = lowercase(&old);
            let carried_away = removed.iter().any(|gone| old_folded.starts_with(gone))
                || plan.moves.iter().any(|(inner, _)| {
                    let inner = lowercase(inner);
                    old_folded.starts_with(&inner) && inner != lowercase(from) && inner.starts_with(lowercase(from))
                });
            if exists(&old)? && !carried_away {
                return Err(taken(&old).into());
            }
        }
    }
    Ok(())
}

fn lowercase(path: &Path) -> PathBuf {
    PathBuf::from(path.to_string_lossy().to_lowercase())
}

struct Planner<'a> {
    root: &'a Path,
    outcome: &'a Outcome,
    layout: &'a [Layout],
    changed: HashSet<usize>,
    /// Where each record is after the edits.
    placed: Vec<Placed>,
}

/// Where a record sits on disk after the edits.
struct Placed {
    is_folder: bool,
    /// The folder, or the file.
    path: PathBuf,
    /// The file that holds its blob: the file itself, or the folder's index file.
    blob_file: Option<PathBuf>,
}

/// `name.extension` of a record's blob, or its name when the blob has no extension.
fn file_name(record: &RecordInput) -> String {
    match record.blob.as_ref().map(|blob| blob.extension.as_str()) {
        Some(extension) if !extension.is_empty() => format!("{}.{extension}", record.name),
        _ => record.name.clone(),
    }
}

/// The last part of a path, as text.
fn last_part(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl Planner<'_> {
    /// Where each record is after the edits, each after its home. A file with children is a folder, and a folder
    /// whose last child went turns back into a file when nothing else is in it.
    fn place_records(&self) -> Result<Vec<Placed>, ApplyError> {
        let records = &self.outcome.records;
        let mut below = vec![0usize; records.len()];
        for record in records {
            if let Some(home) = record.home {
                below[home] += 1;
            }
        }
        let mut placed: Vec<Placed> = Vec::with_capacity(records.len());
        for (idx, record) in records.iter().enumerate() {
            let Some(home) = record.home else {
                placed.push(Placed {
                    is_folder: true,
                    path: self.root.to_path_buf(),
                    blob_file: None,
                });
                continue;
            };
            let old = self.outcome.origins[idx].map(|origin| &self.layout[origin]);
            let is_folder = below[idx] > 0 || record.declares.is_some() || record.own_folder || record.blob.is_none();
            let blob_name = record.blob.as_ref().map(|blob| {
                let kept = old.and_then(|old| self.kept_file_name(old, record, blob.extension.as_str(), is_folder));
                kept.unwrap_or_else(|| file_name(record))
            });
            let folder = &placed[home].path;
            let path = match (&blob_name, is_folder) {
                (Some(name), false) => folder.join(name),
                _ => folder.join(&record.name),
            };
            let blob_file = blob_name.map(|name| if is_folder { path.join(name) } else { path.clone() });
            placed.push(Placed {
                is_folder,
                path,
                blob_file,
            });
        }
        Ok(placed)
    }

    /// A record put where the settings ignore what is there would be gone from the graph once written. Judged by the
    /// settings on disk: an edit of `ignore` itself may well match records that are there.
    fn refuse_ignored(&self, ignored: &Ignored) -> Result<(), ApplyError> {
        for (idx, new) in self.placed.iter().enumerate() {
            let old = self.outcome.origins[idx].map(|origin| &self.layout[origin]);
            let put = [
                (old.map(|old| &old.path) != Some(&new.path)).then_some(&new.path),
                (old.and_then(|old| old.blob_file.as_ref()) != new.blob_file.as_ref())
                    .then_some(new.blob_file.as_ref())
                    .flatten(),
            ];
            for path in put.into_iter().flatten() {
                let shown = path.strip_prefix(self.root).unwrap_or(path);
                if ignored.matches(shown) {
                    let message = format!("{} is ignored by the graph's settings", shown.display());
                    return Err(ApplyRefusal::new("files.path_ignored", message).into());
                }
            }
        }
        Ok(())
    }

    /// The name the blob's file has on disk already, when it stays: the record's name and the extension, compared
    /// without case, haven't changed. A folder that keeps its name keeps its index file's, which may differ from it
    /// in case.
    fn kept_file_name(&self, old: &Layout, record: &RecordInput, extension: &str, is_folder: bool) -> Option<String> {
        let file = last_part(old.blob_file.as_deref()?);
        let (stem, old_extension) = split_name(&file);
        let folder_keeps_its_name = old.is_folder && is_folder && last_part(&old.path) == record.name;
        let same_extension = old_extension.eq_ignore_ascii_case(extension);
        (same_extension && (stem == record.name || folder_keeps_its_name)).then_some(file)
    }

    /// The record whose folder holds this record's own entry after the edits.
    fn new_container(&self, idx: usize) -> Option<usize> {
        self.outcome.records[idx]
            .home
            .and_then(|home| self.outcome.origins[home])
    }

    /// Whether the record's own folder or file is the same entry after as before: the same name in the same
    /// record's folder.
    fn same_own_entry(&self, idx: usize, old: &Layout) -> bool {
        old.home.is_some()
            && old.home == self.new_container(idx)
            && last_part(&old.path) == last_part(&self.placed[idx].path)
    }

    /// Whether a file of the record, its blob's or its metadata's, is the same entry after as before: the same name
    /// in the folder of the record if it is a folder, else of its home.
    fn same_entry(&self, idx: usize, old: &Layout, old_path: &Path, new_path: &Path) -> bool {
        let same_container = match (old.is_folder, self.placed[idx].is_folder) {
            (true, true) => true,
            (false, false) => old.home.is_some() && old.home == self.new_container(idx),
            _ => false,
        };
        same_container && last_part(old_path) == last_part(new_path)
    }

    fn plan_record(&self, idx: usize, draft: &mut Draft) -> Result<(), ApplyError> {
        let new = &self.placed[idx];
        let old = self.outcome.origins[idx].map(|origin| &self.layout[origin]);
        let changed = self.changed.contains(&idx);
        if idx == 0 {
            return self.plan_root(draft, changed);
        }

        // The folder, or for a file the file itself, which is the blob's entry below.
        match old.map(|old| (old, old.is_folder, new.is_folder)) {
            None if new.is_folder => draft.folder(new.path.clone()),
            Some((old, true, true)) if !self.same_own_entry(idx, old) => {
                draft.move_entry(old.path.clone(), new.path.clone());
            }
            // A folder that turned back into a file, once what was in it has been taken out.
            Some((old, true, false)) => draft.planned.plan.removed_empty_folders.push(old.path.clone()),
            // A file that gained a child: the file goes into the new folder as its index file.
            Some((_, false, true)) => draft.folder(new.path.clone()),
            _ => {}
        }

        let place = self.metadata_place(idx, old);
        // Metadata the edits leave as it is is kept as it is: a person's comments stay.
        let rewritten = changed && !self.outcome.metadata_kept.contains(&idx);
        let metadata = if rewritten { self.render(idx)? } else { String::new() };
        let old_blob = old.and_then(|old| old.blob_file.clone());
        let blob_same_entry = match (old, &old_blob, &new.blob_file) {
            (Some(old), Some(old_blob), Some(new_blob)) => self.same_entry(idx, old, old_blob, new_blob),
            _ => false,
        };

        let bytes = if changed {
            self.blob_bytes(idx, old, &place, &metadata, rewritten)?
        } else {
            None
        };
        match (&new.blob_file, bytes) {
            (Some(target), Some(bytes)) => {
                draft.planned.blobs.push((idx, bytes.len() as u64, hash_of(&bytes)));
                draft.write(target.clone(), bytes, blob_same_entry);
                if let Some(old_blob) = old_blob.filter(|_| !blob_same_entry) {
                    draft.planned.plan.removed_files.push(old_blob);
                }
            }
            (Some(target), None) => {
                if let Some(old_blob) = old_blob.filter(|_| !blob_same_entry) {
                    draft.move_entry(old_blob, target.clone());
                }
            }
            (None, _) => draft.planned.plan.removed_files.extend(old_blob),
        }

        self.plan_metadata(idx, old, &place, metadata, draft);
        self.plan_declarations(idx, draft)
    }

    /// The bytes the blob's file gets, or `None` when it stays as it is: new content, a copy's bytes, or the same
    /// text under a block that changed or moved to a sidecar.
    fn blob_bytes(
        &self,
        idx: usize,
        old: Option<&Layout>,
        place: &MetadataPlace,
        metadata: &str,
        rewritten: bool,
    ) -> Result<Option<Vec<u8>>, ApplyError> {
        let record = &self.outcome.records[idx];
        let Some(blob) = &record.blob else {
            return Ok(None);
        };
        let keeps_front_matter = *place == MetadataPlace::FrontMatter;
        let was_in_front_matter = old.is_some_and(|old| old.metadata == MetadataPlace::FrontMatter);
        let mut bytes = match (self.outcome.content.get(&idx), self.outcome.copied.get(&idx)) {
            (Some(Some(bytes)), _) => bytes.clone(),
            (Some(None), _) => return Ok(None),
            (None, Some(&origin)) => match &self.layout[origin].blob_file {
                Some(file) => {
                    let bytes = fs::read(file).map_err(io_error(file))?;
                    if blob.media_type == MARKDOWN {
                        body_of(&bytes).to_vec()
                    } else {
                        bytes
                    }
                }
                None => return Ok(None),
            },
            (None, None) if !rewritten => return Ok(None),
            (None, None) if keeps_front_matter || was_in_front_matter => {
                // Only the block changes; the text stays as it is, byte for byte.
                let Some(file) = old.and_then(|old| old.blob_file.as_ref()) else {
                    return Ok(None);
                };
                let bytes = fs::read(file).map_err(io_error(file))?;
                body_of(&bytes).to_vec()
            }
            (None, None) => return Ok(None),
        };
        if keeps_front_matter && !metadata.is_empty() {
            let end = if metadata.contains("\r\n") { "\r\n" } else { "\n" };
            let mut with_block = format!("+++{end}{metadata}+++{end}").into_bytes();
            with_block.append(&mut bytes);
            bytes = with_block;
        } else if keeps_front_matter && !rewritten && was_in_front_matter {
            // The block stays as it was, byte for byte, above the text.
            if let Some(file) = old.and_then(|old| old.blob_file.as_ref()) {
                let old_bytes = fs::read(file).map_err(io_error(file))?;
                let mut with_block = old_bytes[..old_bytes.len() - body_of(&old_bytes).len()].to_vec();
                with_block.append(&mut bytes);
                bytes = with_block;
            }
        }
        Ok(Some(bytes))
    }

    /// The root's `graph.toml`, which is rewritten when the root changed in more than its declarations, and its
    /// `.tree.toml`.
    fn plan_root(&self, draft: &mut Draft, changed: bool) -> Result<(), ApplyError> {
        if !changed {
            return Ok(());
        }
        if !self.outcome.metadata_kept.contains(&0) {
            let metadata = self.render(0)?;
            draft.write(self.root.join(GRAPH_FILE), metadata.into_bytes(), true);
        }
        self.plan_declarations(0, draft)
    }

    /// A changed folder's `.tree.toml`. The base is the original's file for a copy, else the record's own. A file
    /// with the declarations it holds is left as it is, or copied byte for byte; one that differs is edited in
    /// place, or written new in the canonical form; one the declarations no longer need is removed.
    fn plan_declarations(&self, idx: usize, draft: &mut Draft) -> Result<(), ApplyError> {
        if !self.changed.contains(&idx) {
            return Ok(());
        }
        let copied = self.outcome.copied.get(&idx).copied();
        let base = copied.or(self.outcome.origins[idx]).map(|origin| &self.layout[origin]);
        let old_path = base.filter(|base| base.is_folder).map(|base| base.path.join(TREE_FILE));
        let held = match &old_path {
            Some(path) => match fs::read_to_string(path) {
                Ok(text) => Some(text),
                Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                Err(source) => {
                    return Err(WriteError::Io {
                        path: path.clone(),
                        source,
                    }
                    .into());
                }
            },
            None => None,
        };
        let new = self.outcome.records[idx].declares.as_ref();
        let target = self.placed[idx].path.join(TREE_FILE);
        let (Some(text), Some(old_path)) = (held, old_path) else {
            if let (Some(new), true) = (new, self.placed[idx].is_folder) {
                let bytes = tree_file::render(new).map_err(|e| self.refuse_file(&target, &e.to_string()))?;
                draft.write(target, bytes.to_string().into_bytes(), false);
            }
            return Ok(());
        };
        // A file that doesn't parse reads as nothing, and is only ever replaced when it is refused above.
        let Ok(table) = toml::from_str::<toml::Table>(&text) else {
            return Ok(());
        };
        let old = declarations::read(&table).declarations;
        let is_own_file = copied.is_none();
        let none = Declarations::default();
        let new = new.unwrap_or(&none);
        let bytes = if tree_file::is_same(&old, new) {
            if is_own_file {
                return Ok(());
            }
            text.into_bytes()
        } else {
            let updated = tree_file::update(&text, &old, new).map_err(|e| self.refuse_file(&target, &e.to_string()))?;
            // A file that would hold nothing goes. What reading left out is something a person wrote, and stays.
            let left = declarations::read(&toml::from_str(&updated).unwrap_or_default());
            if left.left_out.is_empty() && tree_file::is_same(&left.declarations, &none) {
                if is_own_file {
                    draft.planned.plan.removed_files.push(old_path);
                }
                return Ok(());
            }
            updated.into_bytes()
        };
        let replaces = match (base, is_own_file) {
            (Some(base), true) => self.same_entry(idx, base, &old_path, &target),
            _ => false,
        };
        draft.write(target, bytes, replaces);
        Ok(())
    }

    fn refuse_file(&self, path: &Path, why: &str) -> ApplyError {
        let shown = path.strip_prefix(self.root).unwrap_or(path).display();
        ApplyRefusal::new(
            "files.invalid_metadata",
            format!("{shown}: {why}; fix it before writing to this record"),
        )
        .into()
    }

    /// Where the record's metadata goes: where it was read from, moved with its blob or folder, else by the
    /// record's kind: `graph.toml` for the root, `.node.toml` for a folder, the top of a markdown file, a sidecar
    /// for any other file. A file that became a folder has its sidecar's place at `.node.toml`.
    fn metadata_place(&self, idx: usize, old: Option<&Layout>) -> MetadataPlace {
        let record = &self.outcome.records[idx];
        let new = &self.placed[idx];
        let is_markdown = record.blob.as_ref().is_some_and(|blob| blob.media_type == MARKDOWN);
        let by_kind = || {
            if new.is_folder {
                MetadataPlace::NodeToml(new.path.join(NODE_FILE))
            } else if is_markdown {
                MetadataPlace::FrontMatter
            } else {
                new.blob_file
                    .as_ref()
                    .map_or(MetadataPlace::Absent, |file| MetadataPlace::Sidecar(beside(file)))
            }
        };
        match old.map(|old| (old, &old.metadata)) {
            Some((_, MetadataPlace::NodeToml(_))) => self.metadata_file(idx, old, true).map_or_else(by_kind, place_of),
            Some((_, MetadataPlace::Sidecar(_))) => self.metadata_file(idx, old, false).map_or_else(by_kind, place_of),
            Some((_, MetadataPlace::FrontMatter)) if is_markdown => MetadataPlace::FrontMatter,
            _ => by_kind(),
        }
    }

    /// The metadata file of a record after the edits, for a file that was its `.node.toml` (`node`) or beside a
    /// file. In a folder that stays one, a sidecar of the index file stays beside the index file.
    fn metadata_file(&self, idx: usize, old: Option<&Layout>, node: bool) -> Option<PathBuf> {
        let new = &self.placed[idx];
        if !new.is_folder {
            return new.blob_file.as_deref().map(beside);
        }
        let beside_index = !node && old.is_some_and(|old| old.is_folder);
        match (&new.blob_file, beside_index) {
            (Some(file), true) => Some(beside(file)),
            _ => Some(new.path.join(NODE_FILE)),
        }
    }

    /// The metadata files: the one that is read is replaced by what the record's metadata is now, when it was
    /// changed; every other one is moved with the record.
    fn plan_metadata(
        &self,
        idx: usize,
        old: Option<&Layout>,
        place: &MetadataPlace,
        metadata: String,
        draft: &mut Draft,
    ) {
        let changed = self.changed.contains(&idx) && !self.outcome.metadata_kept.contains(&idx);
        let new_path = self.metadata_path(place);
        let read = old.and_then(|old| self.metadata_path(&old.metadata));
        let written = changed && !metadata.is_empty() && new_path.is_some();
        if let (true, Some(target)) = (written, &new_path) {
            let replaces = match (old, &read) {
                (Some(old), Some(read)) => self.same_entry(idx, old, read, target),
                _ => false,
            };
            draft.write(target.clone(), metadata.into_bytes(), replaces);
        }
        let Some(old) = old else {
            return;
        };
        for (file, node) in self.metadata_files(old) {
            if changed && Some(&file) == read.as_ref() {
                // What is written takes the place of the file that was read; it goes unless it is that very entry.
                let replaced = new_path
                    .as_ref()
                    .is_some_and(|target| written && self.same_entry(idx, old, &file, target));
                if !replaced {
                    draft.planned.plan.removed_files.push(file);
                }
            } else if let Some(target) = self.metadata_file(idx, Some(old), node)
                && !self.same_entry(idx, old, &file, &target)
            {
                draft.move_entry(file, target);
            }
        }
    }

    /// The metadata files that are on disk for a record: its `.node.toml`, and the `<file>.toml` beside its file or
    /// its index file, whether it is read or not. With `true` for the `.node.toml`.
    fn metadata_files(&self, old: &Layout) -> Vec<(PathBuf, bool)> {
        let mut files = Vec::new();
        if old.is_folder {
            files.push((old.path.join(NODE_FILE), true));
        }
        if let Some(file) = &old.blob_file {
            files.push((beside(file), false));
        }
        files.retain(|(path, _)| path.exists());
        files
    }

    /// The file a metadata place is, if it is a file of its own.
    fn metadata_path(&self, place: &MetadataPlace) -> Option<PathBuf> {
        match place {
            MetadataPlace::Sidecar(path) | MetadataPlace::NodeToml(path) => Some(path.clone()),
            MetadataPlace::GraphToml => Some(self.root.join(GRAPH_FILE)),
            MetadataPlace::Absent | MetadataPlace::FrontMatter => None,
        }
    }

    /// A record's metadata as it is to be written: what is there with the changes made in it, else in the canonical form.
    /// Empty when there is nothing to keep, not even a comment.
    fn render(&self, idx: usize) -> Result<String, WriteError> {
        let record = &self.outcome.records[idx];
        let order = self.outcome.field_orders.get(&idx).cloned().unwrap_or_default();
        let format = if idx == 0 { Some(self.format()?) } else { None };
        let relinked = self.outcome.relinked.get(&idx).cloned().unwrap_or_default();
        let updated = self
            .held_metadata(idx)?
            .and_then(|text| update(&text, record, &order, format.as_deref(), &relinked));
        Ok(match updated {
            Some(text) if text.trim().is_empty() => String::new(),
            Some(text) => text,
            None => render_metadata(record, &order, format.as_deref()),
        })
    }

    /// The text of the metadata a record has now, if it has any.
    fn held_metadata(&self, idx: usize) -> Result<Option<String>, WriteError> {
        let Some(old) = self.outcome.origins[idx].map(|origin| &self.layout[origin]) else {
            return Ok(None);
        };
        if old.metadata == MetadataPlace::FrontMatter {
            let Some(file) = &old.blob_file else {
                return Ok(None);
            };
            let text = fs::read_to_string(file).map_err(io_error(file))?;
            return Ok(front_matter(&text).map(str::to_owned));
        }
        self.metadata_path(&old.metadata)
            .map(|path| fs::read_to_string(&path).map_err(io_error(&path)))
            .transpose()
    }

    /// The `format` the root's `graph.toml` holds now, which a rewrite keeps.
    fn format(&self) -> Result<String, WriteError> {
        let path = self.root.join(GRAPH_FILE);
        let text = fs::read_to_string(&path).map_err(io_error(&path))?;
        let table: toml::Table = toml::from_str(&text).unwrap_or_default();
        Ok(table
            .get("format")
            .and_then(toml::Value::as_str)
            .unwrap_or_default()
            .to_owned())
    }

    /// Removes what the deleted records were on disk: a folder with everything in it, or a file with its sidecar,
    /// the one that isn't read too. A record below a deleted folder goes with it.
    fn plan_deletions(&self, plan: &mut Plan) {
        let folders: Vec<&Path> = self
            .outcome
            .deleted
            .iter()
            .map(|&origin| &self.layout[origin])
            .filter(|old| old.is_folder)
            .map(|old| old.path.as_path())
            .collect();
        for &origin in &self.outcome.deleted {
            let old = &self.layout[origin];
            if folders
                .iter()
                .any(|folder| old.path.starts_with(folder) && old.path != *folder)
            {
                continue;
            }
            if old.is_folder {
                plan.removed_folders.push(old.path.clone());
                continue;
            }
            plan.removed_files.extend(old.blob_file.clone());
            plan.removed_files
                .extend(self.metadata_files(old).into_iter().map(|(file, _)| file));
        }
    }
}

/// The metadata place a file is.
fn place_of(path: PathBuf) -> MetadataPlace {
    if path.file_name().is_some_and(|name| name == NODE_FILE) {
        MetadataPlace::NodeToml(path)
    } else {
        MetadataPlace::Sidecar(path)
    }
}

/// A markdown file's bytes after its front matter, or all of them when there is none or they aren't UTF-8.
fn body_of(bytes: &[u8]) -> &[u8] {
    match std::str::from_utf8(bytes) {
        Ok(text) => &bytes[bytes.len() - body(text).len()..],
        Err(_) => bytes,
    }
}

fn io_error(path: &Path) -> impl FnOnce(std::io::Error) -> WriteError {
    let path = path.to_path_buf();
    move |source| WriteError::Io { path, source }
}
