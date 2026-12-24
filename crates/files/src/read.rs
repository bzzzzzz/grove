//! Walking a graph folder.

use crate::declarations;
use crate::error::ReadError;
use crate::ignore::Ignored;
use crate::metadata::{apply_table, body, front_matter, parse_table};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::io::{self, BufRead};
use std::path::{Path, PathBuf};
use typed_graph_core::{BlobInfo, Level, Problem, RecordInput, SERVICE, key_of};

pub(crate) const GRAPH_FILE: &str = "graph.toml";
pub(crate) const NODE_FILE: &str = ".node.toml";
pub(crate) const TREE_FILE: &str = ".tree.toml";
pub(crate) const MARKDOWN: &str = "text/markdown";
const UNKNOWN_MEDIA: &str = "application/octet-stream";

/// The first folder holding `graph.toml`, from `start` upwards.
pub fn find_root(start: &Path) -> Result<PathBuf, ReadError> {
    let start = fs::canonicalize(start).map_err(io_error(start))?;
    match start.ancestors().find(|dir| dir.join(GRAPH_FILE).is_file()) {
        Some(root) => Ok(root.to_path_buf()),
        None => Err(ReadError::NoGraph { from: start }),
    }
}

/// Where a record's metadata was read from, and so where it is written back to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetadataPlace {
    /// The record has none, or what it has is invalid and read as if it weren't there.
    Absent,
    /// The top of the record's markdown blob.
    FrontMatter,
    /// The `<file>.toml` beside the file.
    Sidecar(PathBuf),
    /// The folder's `.node.toml`.
    NodeToml(PathBuf),
    /// The root's `graph.toml`.
    GraphToml,
}

/// Where a record's parts sit on disk.
#[derive(Debug, Clone)]
pub struct Layout {
    /// Whether the record is a folder; a file is a blob with no children.
    pub is_folder: bool,
    /// The index of the record whose folder holds this one; `None` for the root.
    pub home: Option<usize>,
    /// The folder, or the file.
    pub path: PathBuf,
    /// The file that holds its blob: the file itself, or the folder's index file. `None` for a container.
    pub blob_file: Option<PathBuf>,
    pub metadata: MetadataPlace,
}

/// A graph's records, and where each sits on disk.
#[derive(Debug)]
pub struct ReadFolder {
    /// The root first and each record after its home.
    pub records: Vec<RecordInput>,
    /// One for each record, in the same order.
    pub layout: Vec<Layout>,
}

/// Reads the graph at `root` into records, the root first and each record after its home.
pub fn read_graph(root: &Path) -> Result<Vec<RecordInput>, ReadError> {
    read_folder(root).map(|read| read.records)
}

/// Reads the graph at `root` into records, with the place of each on disk.
pub fn read_folder(root: &Path) -> Result<ReadFolder, ReadError> {
    let root = fs::canonicalize(root).map_err(io_error(root))?;
    let table = read_graph_file(&root)?;

    let mut reader = Reader {
        root: root.clone(),
        ignored: Ignored::read(&root)?,
        records: Vec::new(),
        layout: Vec::new(),
    };
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut record = RecordInput {
        name,
        ..Default::default()
    };
    apply_table(&mut record, table);
    reader.read_declares(&root, &mut record)?;
    reader.records.push(record);
    reader.layout.push(root_layout(&root));
    let folder = reader.read_entries(&root, None)?;
    reader.read_children(&folder, 0)?;
    Ok(ReadFolder {
        records: reader.records,
        layout: reader.layout,
    })
}

/// What is in the `graph.toml` at `root`, without `format`. An error when it isn't a graph this version reads.
pub(crate) fn read_graph_file(root: &Path) -> Result<toml::Table, ReadError> {
    let graph_file = root.join(GRAPH_FILE);
    let text = match fs::read_to_string(&graph_file) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err(ReadError::NoGraph {
                from: root.to_path_buf(),
            });
        }
        Err(source) => {
            return Err(ReadError::Io {
                path: graph_file,
                source,
            });
        }
    };
    let mut table: toml::Table = toml::from_str(&text).map_err(|source| ReadError::GraphToml {
        path: graph_file,
        source,
    })?;
    check_format(table.remove("format"))?;
    Ok(table)
}

fn root_layout(root: &Path) -> Layout {
    Layout {
        is_folder: true,
        home: None,
        path: root.to_path_buf(),
        blob_file: None,
        metadata: MetadataPlace::GraphToml,
    }
}

/// The records of the service tree alone, after a root that holds nothing; only the root when there is none.
pub(crate) fn read_service(root: &Path) -> Result<Vec<RecordInput>, ReadError> {
    let mut reader = Reader {
        root: root.to_path_buf(),
        ignored: Ignored::default(),
        records: vec![RecordInput::default()],
        layout: vec![root_layout(root)],
    };
    let path = root.join(SERVICE);
    // Not through a symlink, as in the rest of the graph.
    if fs::symlink_metadata(&path).is_ok_and(|found| found.is_dir()) {
        let name = SERVICE.to_owned();
        reader.add_folder(
            &Entry {
                name,
                path,
                is_dir: true,
            },
            0,
        )?;
    }
    Ok(reader.records)
}

/// The `format` a new graph's graph.toml holds.
pub(crate) const FORMAT: &str = "0.1";

fn check_format(format: Option<toml::Value>) -> Result<(), ReadError> {
    let Some(toml::Value::String(found)) = format else {
        return Err(ReadError::FormatMissing);
    };
    match found.split('.').next() {
        Some("0") => Ok(()),
        _ => Err(ReadError::FormatUnsupported { found }),
    }
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> ReadError {
    let path = path.to_path_buf();
    move |source| ReadError::Io { path, source }
}

struct Entry {
    name: String,
    path: PathBuf,
    is_dir: bool,
}

/// What of a record sits in files: the blob's file, and the file holding its metadata beside or in its folder.
struct Parts<'a> {
    blob_file: Option<&'a Entry>,
    /// In the order they are read.
    metadata_files: Vec<PathBuf>,
}

/// The entries of a folder, and which of them are not records of their own.
struct Folder {
    entries: Vec<Entry>,
    /// Positions of the `<file>.toml` entries beside a file named `<file>`.
    sidecars: HashSet<usize>,
    /// The position of the first file, by name in byte order, named like the folder; none for the root.
    index: Option<usize>,
}

impl Folder {
    /// `name` is the folder's own name, or `None` for the root, which has no index file.
    fn new(entries: Vec<Entry>, name: Option<&str>) -> Folder {
        let files: HashSet<&str> = entries.iter().filter(|e| !e.is_dir).map(|e| e.name.as_str()).collect();
        let sidecars: HashSet<usize> = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.is_dir && e.name.strip_suffix(".toml").is_some_and(|stem| files.contains(stem)))
            .map(|(position, _)| position)
            .collect();
        let index = name.and_then(|name| {
            let key = key_of(name);
            entries
                .iter()
                .enumerate()
                .find(|(position, e)| !e.is_dir && !sidecars.contains(position) && key_of(split_name(&e.name).0) == key)
                .map(|(position, _)| position)
        });
        Folder {
            entries,
            sidecars,
            index,
        }
    }
}

struct Reader {
    root: PathBuf,
    ignored: Ignored,
    records: Vec<RecordInput>,
    layout: Vec<Layout>,
}

impl Reader {
    /// Reads a folder, without what the settings ignore. The metadata beside an ignored file goes with it.
    fn read_entries(&self, dir: &Path, name: Option<&str>) -> Result<Folder, ReadError> {
        let (ignored, mut entries): (Vec<Entry>, Vec<Entry>) =
            list_entries(dir, name.is_none())?.into_iter().partition(|entry| {
                let path = entry.path.strip_prefix(&self.root).unwrap_or(&entry.path);
                self.ignored.matches(path)
            });
        let files: HashSet<PathBuf> = ignored.iter().filter(|e| !e.is_dir).map(|e| beside(&e.path)).collect();
        entries.retain(|entry| entry.is_dir || !files.contains(&entry.path));
        Ok(Folder::new(entries, name))
    }

    /// Adds the records below a folder, whose own record is at `home`.
    fn read_children(&mut self, folder: &Folder, home: usize) -> Result<(), ReadError> {
        for (position, entry) in folder.entries.iter().enumerate() {
            if folder.sidecars.contains(&position) || folder.index == Some(position) {
                continue;
            }
            if entry.is_dir {
                self.add_folder(entry, home)?;
            } else {
                self.add_file(entry, home)?;
            }
        }
        Ok(())
    }

    fn add_folder(&mut self, entry: &Entry, home: usize) -> Result<(), ReadError> {
        let folder = self.read_entries(&entry.path, Some(&entry.name))?;
        let parts = Parts {
            blob_file: folder.index.map(|i| &folder.entries[i]),
            metadata_files: [
                Some(entry.path.join(NODE_FILE)),
                folder.index.map(|i| beside(&folder.entries[i].path)),
            ]
            .into_iter()
            .flatten()
            .collect(),
        };

        let mut record = RecordInput {
            home: Some(home),
            name: entry.name.clone(),
            ..Default::default()
        };
        let metadata = self.read_record(&mut record, &parts)?;
        self.read_declares(&entry.path, &mut record)?;
        self.records.push(record);
        self.layout.push(Layout {
            is_folder: true,
            home: Some(home),
            path: entry.path.clone(),
            blob_file: parts.blob_file.map(|file| file.path.clone()),
            metadata,
        });
        let idx = self.records.len() - 1;
        self.read_children(&folder, idx)?;
        self.records[idx].own_folder = !self.turns_back(idx)?;
        Ok(())
    }

    /// Whether the folder is there only for the records in it, and turns into a file when the last one goes: it has an
    /// index file, and holds nothing but that, its metadata and those records. A `.tree.toml` or anything else keeps it
    /// a folder, as does having none in it now, which is how the person left it.
    fn turns_back(&self, idx: usize) -> Result<bool, ReadError> {
        let folder = &self.layout[idx];
        let mut children = self.layout[idx + 1..]
            .iter()
            .filter(|other| other.home == Some(idx))
            .peekable();
        let (true, Some(index)) = (children.peek().is_some(), folder.blob_file.as_deref()) else {
            return Ok(false);
        };
        let metadata: Vec<PathBuf> = [folder.path.join(NODE_FILE), beside(index)]
            .into_iter()
            .filter(|path| path.exists())
            .collect();
        // Two files of metadata would be one file's.
        if metadata.len() > 1 {
            return Ok(false);
        }
        let mut allowed: HashSet<PathBuf> = metadata.into_iter().collect();
        allowed.insert(index.to_path_buf());
        for child in children {
            allowed.insert(child.path.clone());
            allowed.insert(beside(&child.path));
        }
        for entry in fs::read_dir(&folder.path).map_err(io_error(&folder.path))? {
            if !allowed.contains(&entry.map_err(io_error(&folder.path))?.path()) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn add_file(&mut self, entry: &Entry, home: usize) -> Result<(), ReadError> {
        let (name, _) = split_name(&entry.name);
        let parts = Parts {
            blob_file: Some(entry),
            metadata_files: vec![beside(&entry.path)],
        };

        let mut record = RecordInput {
            home: Some(home),
            name: name.to_owned(),
            ..Default::default()
        };
        let metadata = self.read_record(&mut record, &parts)?;
        self.records.push(record);
        self.layout.push(Layout {
            is_folder: false,
            home: Some(home),
            path: entry.path.clone(),
            blob_file: Some(entry.path.clone()),
            metadata,
        });
        Ok(())
    }

    /// Reads a record's blob and metadata. Metadata may sit at the top of a markdown blob and in the files of
    /// `parts.metadata_files`; the first place that holds any is read, and a second is `files.metadata_twice`.
    /// Returns the place the metadata that is read came from.
    fn read_record(&self, record: &mut RecordInput, parts: &Parts) -> Result<MetadataPlace, ReadError> {
        let mut tables = Vec::new();
        for path in &parts.metadata_files {
            if let Some(table) = self.read_metadata_file(path, record)? {
                let place = if path.file_name().is_some_and(|name| name == NODE_FILE) {
                    MetadataPlace::NodeToml(path.clone())
                } else {
                    MetadataPlace::Sidecar(path.clone())
                };
                tables.push((place, self.shown(path), table));
            }
        }
        if let Some(file) = parts.blob_file {
            let extension = split_name(&file.name).1;
            // The place that is read holds the media type; a place that is ignored, as the second of two, doesn't.
            let media_type = media_type(extension, tables.first().map(|(_, _, table)| table));
            let is_markdown = media_type == MARKDOWN;
            let (size, hash, text) = if media_type.starts_with("text/") {
                let bytes = fs::read(&file.path).map_err(io_error(&file.path))?;
                (bytes.len() as u64, hash_of(&bytes), Some(bytes))
            } else {
                let (size, hash) = stream_hash(&file.path)?;
                (size, hash, None)
            };
            if let Some(text) = text.and_then(|bytes| String::from_utf8(bytes).ok()) {
                if is_markdown {
                    record.text = Some(body(&text).to_owned());
                    if let Some(front) = self.read_front_matter(&file.path, &text, record) {
                        tables.insert(0, (MetadataPlace::FrontMatter, "the top of the file".to_owned(), front));
                    }
                } else {
                    record.text = Some(text);
                }
            }
            record.blob = Some(BlobInfo {
                media_type,
                extension: extension.to_owned(),
                size,
                hash,
            });
        }
        if tables.len() > 1 {
            let places: Vec<&str> = tables.iter().map(|(_, shown, _)| shown.as_str()).collect();
            record.problems.push(warning(
                "files.metadata_twice",
                format!("metadata is in {}; the first is read", places.join(" and ")),
            ));
        }
        let Some((place, _, table)) = tables.into_iter().next() else {
            return Ok(MetadataPlace::Absent);
        };
        apply_table(record, table);
        Ok(place)
    }

    /// The table in a metadata file, if the file is there and valid; if invalid, a problem on the record.
    fn read_metadata_file(&self, path: &Path, record: &mut RecordInput) -> Result<Option<toml::Table>, ReadError> {
        let Some(bytes) = read_if_present(path)? else {
            return Ok(None);
        };
        Ok(self.table_or_problem(path, &bytes, record))
    }

    fn read_front_matter(&self, path: &Path, text: &str, record: &mut RecordInput) -> Option<toml::Table> {
        let block = front_matter(text)?;
        self.table_or_problem(path, block.as_bytes(), record)
    }

    fn table_or_problem(&self, path: &Path, bytes: &[u8], record: &mut RecordInput) -> Option<toml::Table> {
        match parse_table(&self.shown(path), bytes) {
            Ok(table) => Some(table),
            Err(problem) => {
                record.problems.push(problem);
                None
            }
        }
    }

    /// A folder's `.tree.toml`, read as its `declares`. A part that doesn't fit is left out with an
    /// `invalid_declaration` warning; a file that isn't valid TOML is `files.invalid_metadata` and not read.
    fn read_declares(&self, dir: &Path, record: &mut RecordInput) -> Result<(), ReadError> {
        let path = dir.join(TREE_FILE);
        let Some(bytes) = read_if_present(&path)? else {
            return Ok(());
        };
        let Some(table) = self.table_or_problem(&path, &bytes, record) else {
            // The problem is about the declarations, which writing a record's metadata never touches.
            if let Some(problem) = record.problems.last_mut() {
                problem.field = Some("declares".to_owned());
            }
            return Ok(());
        };
        let read = declarations::read(&table);
        let shown = self.shown(&path);
        for message in read.left_out {
            record
                .problems
                .push(warning("invalid_declaration", format!("{shown}: {message}")));
        }
        record.declares = Some(read.declarations);
        Ok(())
    }

    /// A path relative to the root, with `/` between its parts.
    fn shown(&self, path: &Path) -> String {
        let relative = path.strip_prefix(&self.root).unwrap_or(path);
        relative
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/")
    }
}

/// The entries of a folder that may be records, by name in byte order: no symlinks, no dot names but the service
/// tree under the root, no `graph.toml` in the root.
fn list_entries(dir: &Path, is_root: bool) -> Result<Vec<Entry>, ReadError> {
    let mut entries = Vec::new();
    for item in fs::read_dir(dir).map_err(io_error(dir))? {
        let item = item.map_err(io_error(dir))?;
        let file_type = item.file_type().map_err(io_error(&item.path()))?;
        let name = item.file_name().to_string_lossy().into_owned();
        let hidden = name.starts_with('.') && !(is_root && name == SERVICE);
        let is_graph_file = is_root && name == GRAPH_FILE;
        if file_type.is_symlink() || hidden || is_graph_file || !(file_type.is_dir() || file_type.is_file()) {
            continue;
        }
        entries.push(Entry {
            name,
            path: item.path(),
            is_dir: file_type.is_dir(),
        });
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(entries)
}

fn read_if_present(path: &Path) -> Result<Option<Vec<u8>>, ReadError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(ReadError::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// A file name as its name and extension, split at the last dot; no dot is an empty extension.
pub(crate) fn split_name(file_name: &str) -> (&str, &str) {
    file_name.rsplit_once('.').unwrap_or((file_name, ""))
}

/// The `<file>.toml` beside a file.
pub fn beside(file: &Path) -> PathBuf {
    let mut path = file.to_path_buf().into_os_string();
    path.push(".toml");
    path.into()
}

/// The metadata's `media_type` if a string; failing that, from the extension; failing that, unknown bytes.
pub(crate) fn media_type(extension: &str, metadata: Option<&toml::Table>) -> String {
    if let Some(toml::Value::String(declared)) = metadata.and_then(|table| table.get("media_type")) {
        return declared.clone();
    }
    media_type_of_extension(extension)
}

/// The media type an extension gives, which a record's metadata names only when it differs.
pub(crate) fn media_type_of_extension(extension: &str) -> String {
    match mime_guess::from_ext(extension).first() {
        Some(guess) => guess.essence_str().to_owned(),
        None => UNKNOWN_MEDIA.to_owned(),
    }
}

pub(crate) fn hash_of(bytes: &[u8]) -> String {
    format!("sha256:{}", hex(&Sha256::digest(bytes)))
}

/// The size and hash of a file, read in a stream so a large blob isn't held in memory.
fn stream_hash(path: &Path) -> Result<(u64, String), ReadError> {
    let file = fs::File::open(path).map_err(io_error(path))?;
    let mut reader = io::BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut size = 0;
    loop {
        let chunk = reader.fill_buf().map_err(io_error(path))?;
        if chunk.is_empty() {
            break;
        }
        hasher.update(chunk);
        let read = chunk.len();
        reader.consume(read);
        size += read as u64;
    }
    Ok((size, format!("sha256:{}", hex(&hasher.finalize()))))
}

fn hex(digest: &[u8]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn warning(code: &str, message: String) -> Problem {
    Problem {
        level: Level::Warning,
        code: code.to_owned(),
        message,
        field: None,
    }
}
