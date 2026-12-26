# The files representation

How a graph of the [data model](model-design.md) is kept as a folder of plain files: which files and folders are
records, where metadata and declarations are written, how links look on disk, and how tools write files so that
people can edit them by hand and git can merge them. What the data is, what is derived, how types are found, how
links resolve and what each problem means is in the [specification](model-spec.md); this doc says only how each part
of it looks on disk, and what a folder adds.

**Status:** aligned with the specification, with no open layout decisions.

## What it must give

- **A person needs no metadata to add a record.** Creating a folder or dropping a file into one is enough. Metadata
  is added later, where it helps, by the person, a tool or an agent.
- **Nearly everything converts as it is.** Everything the model stores can be written here and read back unchanged,
  except the few records a folder can't hold as they stand, which a conversion names first (see "Converting"). Once
  they are settled, the export of a folder converted to a database and back is the export it started with.
- **Git merges it.** Edits to different records touch different files, and the files are written so that most edits
  to one record merge line by line.
- **Fast once open.** Every operation costs what the specification says, through an index the tools keep beside the
  folder and rebuild from it at will.
- **It reads as an ordinary folder.** Without any tool, a person browsing it sees their own files with their own
  names; the graph's files are few and plain TOML.

## The folder at a glance

```
Things/                              the graph's root
  graph.toml                         makes the folder a graph: the format, and the root's own record
  .tree.toml                         declarations for the whole graph, if any
  .service/                          the service tree
    settings/.node.toml              the graph's settings
    extensions/
      upheap/                        an installed extension
        .tree.toml                   its declarations
        workable/.node.toml          a trait
  Purchases/                         a tree
    .tree.toml                       declares purchases and agreements, imports Upheap
    Sofa from Ikea/                  a purchase: a container
      contract.pdf                   an agreement: a blob named contract, application/pdf
      contract.pdf.toml              the agreement's metadata, written later
      receipt.jpg                    an agreement too, by the rule; incomplete, no metadata yet
  Books/                             another tree
    Meyer-1570/                      a blob with children: its text is its index file
      Meyer-1570.md                  the index file
      .tree.toml                     declares passages, notes and the quotes link
      Wiktenauer Version/
        0034_I.1v.4+I.2r.1.md        a passage; its metadata at its top
      Fighting/
        Fight Timeline.md            a note
  .obsidian/                         ignored: a name starting with a dot is never a record's, but .service
```

## Records on disk

1. **The root** is the folder holding `graph.toml`. A tool finds it by walking up from any file.
2. **Every folder below the root is a record,** and so is every file, except these, which belong to a record:
   - `graph.toml` at the root and `.node.toml` in any folder: the folder's metadata.
   - `.tree.toml` in any folder, the root included: the folder's declarations.

   No record's name starts with a dot, so `.node.toml` and `.tree.toml` never collide with a child or an index
   file, whatever their names and extensions.
   - The folder's index file, the one named like the folder, with any extension or none, such as `Meyer-1570.md`
     in `Meyer-1570/`: the folder's blob. A record is never named like its parent, so the file is never a child.
   - `<file>.toml` beside a file named `<file>`, such as `contract.pdf.toml`: that file's metadata. A TOML file
     with no such sibling is a record like any other file.
3. **Ignored, and not part of the graph:** every name starting with `.` except `.service` at the root,
   `.node.toml` and `.tree.toml`, which no record's name can be, and every path matching the settings' `ignore`, with
   all it holds and, for a file, the `<file>.toml` beside it. Nothing in an ignored folder is read.
4. **A file's name is its file name up to its last dot; the rest is its blob's extension,** as written:
   `contract.pdf` is the record `contract` with the extension `pdf`, and `archive.tar.gz` is `archive.tar` with
   `gz`. A file with no dot, such as `LICENSE`, has no extension. A folder's name is all of it: `Node.js/` is named
   `Node.js`. Two files that differ only in their extension, such as `clip.3mf` and `clip.stl`, are two records of one
   name. The model's limits on names are what every common file system holds, so a name is written as it is.
5. **A blob's media type comes from its extension,** by the standard table of media types, with the settings'
   `media` adding to it or overriding it; an extension in neither is `application/octet-stream`. A file with no
   extension takes its media type from its metadata's `media_type`, such as `LICENSE.toml` holding
   `media_type = "text/plain"`; without one it is reported as `files.unknown_media` and read as
   `application/octet-stream`.
6. **Shape on disk:** a folder without an index file is a container; a file is a blob; a folder with an index file
   is a blob with children, its blob being the index file's.
7. **A record's home is the folder it sits in;** its other parents are written in its metadata (see below).

## graph.toml

Marks the root and holds the root's own record. Only `format` is required.

| Key | Holds |
| --- | --- |
| `format` | The version of the specification the graph follows, `"major.minor"`: the stored graph's `format` |
| the root's metadata | `id` (the graph's id, written by a tool when first needed), `title`, `aliases`, `sources`, `related`, as in any metadata |

```toml
format = "0.1"
id = "01jfq3w8x2c5v7b9n0m4k6h1t3"
title = "Things"
```

The trees aren't listed: they are the root's children. Declarations for the whole graph go in a `.tree.toml` beside
it.

## The service tree

`.service/` is a folder like any other, the one dot folder the graph reads. Its records are
written as all records are: the settings are the container `.service/settings`, so its metadata is
`.service/settings/.node.toml`; an extension is a folder under `.service/extensions/`, with its declarations in its
`.tree.toml` and its traits as records below it. Installing an extension by copying it copies that folder.

The settings hold the model's settings and the files representation's own. With no settings record, every setting
takes its default.

| Key | What it sets | Default |
| --- | --- | --- |
| `graphs.<name>` | The model's: another graph, by the name links use, with its `id` and `at`, a path or a URL | None |
| `links` | The model's: link forms read in text, `"markdown"`, `"wikilink"` | `["markdown"]` |
| `ignore` | Paths left out of the graph, as globs from the root | None besides names starting with `.` |
| `commit` | In a git repository, make each `apply` one commit, its author and reason the commit's | `false` |
| `media` | Extensions mapped to media types, beside the standard table: `{ canvas = "application/json" }` | None |

```toml
# .service/settings/.node.toml
type = "settings"
links = ["markdown", "wikilink"]
ignore = ["Untitled.canvas"]

[graphs.studio]
id = "01jfq3w8x2c5v7b9n0m4k6h1t3"
at = "../studio"
```

A pattern of `ignore` is written as one of `rules.match` is: `*` matches within one name, `**` any number of folders. It
is matched against the whole path from the root, with a file's full name: `Code/*/workspaces`, `**/node_modules`,
`**/*.psd`. Names are compared as written but for case, so `*.log` doesn't match `Training log`. Metadata goes with
what it is about, whatever the patterns say: `**/*.toml` ignores a `Cargo.toml`, not `graph.toml` or `scan.pdf.toml`. `.service` is never ignored, so no pattern can hide the settings.
An `apply` that would put a record at an ignored path is refused with `files.path_ignored`, since the record would be
gone from the graph. Ignoring what is there already is allowed: it leaves the graph, and its files stay. It still goes
along when the folder it is in is moved or deleted.

## Metadata

**Where it is.** A folder's metadata is its `.node.toml`, or a block at the top of its index file when that is
markdown. A file's metadata is `<file>.toml` beside it, or, for a markdown file, a block at its top between `+++`
lines. A folder's metadata may also sit beside its index file, as `<index file>.toml`, with the same standing as
`.node.toml`. A record uses one of its places; when several exist, the first is read, in the order block at the top,
`.node.toml`, `<index file>.toml`, and the others reported as `files.metadata_twice`.

**What it holds.** The record's stored parts that aren't on disk already, in the specification's canonical form
with snake_case keys, its fields written at the top level rather than under `fields`:

| Key | Holds |
| --- | --- |
| `id`, `type`, `title`, `aliases`, `sources`, `related`, `replaces` | As stored |
| `origin` | As stored, a table: `origin = { by = "agent", unconfirmed = ["parties", "signed"] }` |
| `parent` | The record's other parents only: the folder it sits in is its home, and isn't written |
| `declares` | Never: a folder's declarations are its `.tree.toml` |
| `trait`, `view`, `mount`, `settings` | A built-in type's own part, as a table of that name |
| any other key | A field, declared or not; one that isn't declared is kept as found |

A built-in key of the wrong shape, such as `title = 5` or `origin = "Italy"`, is read as a field of that name and
reported as `invalid_value`. An `apply` that would write the built-in part of that name to the record is refused
`invalid_value`, naming the record and the key: the file would hold the key twice, and a field that may be somebody's
is never dropped, so the file has to be fixed by hand. A malformed part that no edit writes blocks nothing.

The name, the extension and the bytes are the file system's. The media type is the extension's, unless the record
has a reason to differ or no extension: a `media_type` key in metadata then holds it.

**How each kind of value is written:** in TOML's own types, so a value keeps its kind without a tag; the
specification's `kept` form is TOML's type as found. A TOML local date-time, `2026-11-30T14:05:00`, is the kept
kind `localDatetime`, and a local time, `14:05:00`, is `time`: kept as written, and invalid in any declared field.

| Kind | TOML | Example |
| --- | --- | --- |
| text, choice, url | string | `section = "Sword › 1"` |
| number | integer or float | `sequence = 34` |
| boolean | boolean | `done = true` |
| date | local date | `signed = 2026-11-30` |
| datetime | offset date-time | `at = 2026-11-30T14:05:00+01:00` |
| link | a link string, or `{ to = "...", note = "..." }` | `quotes = [{ to = "Books/.../0034_I.1v.4+I.2r.1.md", note = "Onset" }]` |
| source | inline table | `{ at = "https://...", kind = "web" }` |
| group | inline table, or an array of tables when `many` | `steps = [{ title = "Measure the door", done = true }]` |
| `many` | array | `parties = ["Ikea", "Me"]` |

A passage with its metadata at its top:

```markdown
+++
pages = ["I.1v.4", "I.2r.1"]
section = "Sword › 1"
sequence = 34
source = "https://wiktenauer.com/wiki/Joachim_Meyer/Garber_Sword_Ch1_2023"
+++

I call the Beginning the Onset… when an opponent initially attacks against the opponent whom they face.
```

## Declarations

A folder's `declares` is its `.tree.toml`, in the canonical form with snake_case keys, except that `types` is written
`type`, so a type reads `[type.agreement]`. Match rules are an array of tables, `[[rules.match]]`, since their order
decides which wins and a TOML table doesn't promise to keep its keys in order.

A tool that changes a folder's declarations edits its `.tree.toml` in place: only the keys whose value changed are
replaced, added or removed, and the comments, order and layout of the rest stay byte for byte, as do the parts reading
leaves out, unless the edit replaces or removes what holds them. In a list that changes, the comments stay with the
values that stay. A schema is a file people comment, and a rewrite to one layout would lose that with no way back but
git.
Only a file that isn't there yet is written fresh, in the layout the examples below show: `[[imports]]`, `[rules]` with
its `[[rules.match]]`, `[fields]`, then each `[type.X]` followed by its `[type.X.fields]`, and `[source_kinds]`; each
field and source kind on one line as an inline table, names in the order stored. Fields are shown and written in order,
so when the fields that stay change their relative order, or a new one isn't last, that `fields` table is written
anew, and a change to `rules.match`, where order decides, rebuilds the list, keeping the entry of each rule that is the
same. A `.tree.toml` that isn't valid TOML is `files.invalid_metadata`, and declarations aren't written to it.

A folder's two TOML files say different things and change for different reasons. `.node.toml` says what the folder
is: its type, title, aliases, sources and fields, which people and agents fill in as they work. `.tree.toml` says
what holds below it, reads like a schema and changes rarely. Kept apart, the two don't collide in a merge, a listing
shows which folders set rules for their subtree, and a `.tree.toml` can be copied into another graph as a starting
point.

```toml
# Purchases/.tree.toml
[[imports]]
from = ".service/extensions/upheap"
maps.purchase."upheap.workable".fields = { due = "deadline" }
maps.purchase."upheap.workable".version = 1

[rules]
children = "purchase"                  # a record directly under Purchases is a purchase

[type.purchase]
content = "none"
children = "agreement"                 # a record under a purchase is an agreement unless it says otherwise

[type.agreement]
content = "blob"
complete = ["signed", "parties"]

[type.agreement.fields]
signed  = { kind = "date" }
parties = { kind = "text", many = true }
```

```toml
# Books/Meyer-1570/.tree.toml
[[rules.match]]
pattern = "Wiktenauer Version/*"
type = "passage"

[[rules.match]]
pattern = "Fighting/**"
type = "note"

[type.passage]
content = "blob"
media = ["text/markdown"]
order = "sequence"
complete = ["pages", "sequence"]

[type.passage.fields]
pages    = { kind = "text", many = true, ordered = true }
section  = { kind = "text" }
sequence = { kind = "number" }
source   = { kind = "url" }

[type.note]
content = "blob"
media = ["text/markdown"]

[type.note.fields.quotes]
kind = "link"
to = ["passage"]
many = true
inverse = "quoted in"
```

A glob matches paths from the folder, by key, and a segment may carry a blob's extension, as a path in a link may:
`"Fighting/**/*.md"` and `"Fighting/**"` both match the notes.

### Layers

A tree in the knowledge-graph layout, declared once at its top. Each type says what its folders' children are by
default, and where it may sit; an optional layer is one no type defaults to.

```toml
# Systems/.node.toml
type = "domain"
```

```toml
# Systems/.tree.toml
[type.domain]
children = { container = "area" }

[type.area]
under = ["domain"]
children = { container = "product" }    # a subarea is optional: a folder takes it by naming it

[type.subarea]
under = ["area"]
children = { container = "product" }

[type.product]
under = ["area", "subarea"]
children = { container = "asset" }      # a subsystem is optional too

[type.subsystem]
under = ["product", "subsystem"]        # subsystems may nest
children = { container = "asset" }

[type.asset]
under = ["product", "subsystem"]
```

```
Systems/                     domain: set in its .node.toml
  Media/                     area: the domain's default for containers
    Delivery/                subarea: its .node.toml says type = "subarea"
      CDN/                   product: the subarea's default
    Image pipeline/          product: the area's default, nothing written
      Resizer/               subsystem: its .node.toml says type = "subsystem"
        GPU workers/         asset: the subsystem's default
      Upload bucket/         asset: the product's default, nothing written
      request-flow.md        a blob: the types set defaults for containers only, so it keeps the generic type
```

Only `Delivery` and `Resizer` write anything, because they take an optional layer. A folder under `Image pipeline`
that names `type = "area"` is reported as `misplaced`, since an area sits only under a domain, and is read as an area.

## Links on disk

**In metadata,** a link is a string or a table. A string is a path from the graph's root, such as
`"Purchases/Sofa from Ikea"`, or an id, `"id:01jfq3w8x2c5v7b9n0m4k6h1t3"`. A table holds `to` and a `note`, and,
into another graph, the graph's name from the settings: `{ graph = "studio", to = "Lantern series" }`. A link by
name is a table only, `{ name = "Fight Timeline" }`, since a string is always a path; links by name are mostly
wikilinks in text. A path from the root is used, not one relative to the metadata file, so that the link stays
right when the record holding it moves.

**In text,** links are read as the specification's "Links in text" says: relative to the file's folder, then from
the root. A note in a folder of its own, such as `Task/Task.md`, links from that folder, whether or not it holds other
records, as every app reads it. The file a person sees is the record's blob, so a link to `Wiktenauer%20Version/0033_I.1v.3.md` names
the passage by its file, extension and all.

**A link to a folder** names the folder, or its index file; both lead to the folder's record.

## Changes made on disk

**A move made by hand,** in a file manager or by git, breaks path links to the moved records: each is reported,
kept as written, with the records likely meant, the same name elsewhere or the rename git detected. Links by id are
unaffected. A move made by a tool is the model's `move`.

**A move made by a tool** renames the file or folder rather than writing it again. A folder's index file and each
sidecar are renamed with it, and what a folder holds that isn't part of the graph, such as `.obsidian`, goes with the
folder. A file that has both a block at its top and a sidecar beside it has its sidecar that isn't read moved and
deleted with it, since left behind it would become a record.

**A blob that gains children becomes a folder.** `Task.md` gaining a document turns into `Task/`, its text into
`Task/Task.md`, the index file, with the block at its top staying there; `Scan.pdf` turns into `Scan/Scan.pdf`, its
sidecar `Scan.pdf.toml` becoming `Scan/.node.toml`, byte for byte. A file with no extension, such as `LICENSE`, turns
into `LICENSE/LICENSE`: the same path is first a file, then a folder.

**A file given declarations becomes a folder,** as when it gains a child, since declarations live in the folder's
`.tree.toml`. A folder with declarations stays a folder when its last child goes.

**A folder losing its last child turns back into a file,** its `.node.toml` becoming the sidecar `<file>.toml` byte
for byte, and only when the folder holds nothing but its index file, its metadata and the children that went. With a
`.tree.toml` or anything else in it, or no blob, it stays a folder, and so does a folder that had no child before the
`apply`. The metadata goes to the sidecar, not to a block at the top of a markdown file: both are valid places, and
the sidecar keeps a person's comments. A tool does all of this as part of the edit that changes the children; done by
hand, it is a move like any other.

**A copy** has the bytes of the original's blob, and a copied folder its `.tree.toml` byte for byte. Its metadata is
written in the canonical form, without the id, the secondary parents or the aliases. Nothing else in the folder is
copied.

**A place something is at already** that isn't part of the graph, such as a symlink the graph ignores, is refused with
`files.path_taken`, naming it, and nothing is written: without that check a rename would fail halfway, and every later
command would stop at the journal. The check is one test, before anything is written, that each path to be filled
doesn't exist, unless the plan vacates it, compared without case. It also refuses two records written at one path, a
path that a write replaces, and, inside a moved folder, a path where the folder holds something already.

**Metadata the edits leave alone stays as it is.** A record whose text or place changes, such as a note whose links
are rewritten because what they lead to moved, keeps its front matter block, or its `.node.toml` or sidecar, byte for
byte, comments and all. A record that is copied is refused when what it is copied from doesn't read (an invalid
metadata file or `.tree.toml`), even if the same `apply` deletes the original.

**Unchangeable records,** when the folder is a git repository, are checked against their first commit: one whose
fields, content or declarations changed since is reported. Without git, they are not checked.

## Suggestions

A [suggestion](model-spec.md#writing) is a Markdown note in `Inbox/Suggestions`, named by its title, with why it is
suggested as its text. The rest is a group of fields named `suggestion` in its metadata, which the folder's
`.tree.toml` declares when the first one is made:

```toml
# At the top of Inbox/Suggestions/Mask receipt.md
title = "Mask receipt"

[suggestion]
state = "open"
by = "classify"
made = "2026-12-20T14:22:05Z"
sure = true
about = "Inbox/scan0042.pdf"
edits = '[{"move":{"path":"Inbox/scan0042.pdf"},"to":{"path":"Crafts/Fencing"},"name":"Mask receipt"}]'
```

The edits are JSON in a text, as `grove apply` takes them. Digests of what they are about (`of`) and overwrite (`was`)
are kept beside them, to tell what has changed since. Deleting the file by hand is allowed, and takes back the
suggestion alone. Like a capture, a suggestion isn't committed by the settings' `commit`; what accepting it changes is.

## Writing files

Tools write a new file in one form, so that two tools making the same change write the same bytes:

1. UTF-8, LF line ends, a final newline.
2. Keys in a fixed order: `id`, `type`, `title`, `aliases`, `sources`, `related`, `replaces`, `parent`, then the
   type's fields in the order the type declares them, then other fields as found, then `origin` last, since it
   changes with most writes an agent makes and a person's confirmations.
3. An array of more than one value has one value per line, each followed by a comma.
4. An unordered `many` field is sorted, so that two additions on two copies land at their own places and merge
   cleanly unless they sort next to each other.
5. A tool rewrites only the records it changes and never reformats a file it hasn't changed. A file a person wrote is
   read as it is, in any valid TOML.

**A metadata file that is there already is edited in place,** as a `.tree.toml` is (see "Declarations"), since a
person may have laid it out and commented it. Only the keys whose value changed are replaced, added at their place in
the order above, or removed; the rest stays byte for byte. A comment stays with its key or its value in a list. When
that goes, the comment on its line goes too, and the comments above it stay. In a list, a link rewritten to follow
what it leads to, or given another note, is the same link, and another group of which a part changed is the same
group; another text is another value. A file left with only comments stays. If the edited text wouldn't read as what
the record says, the file is written in the one form instead: what it says comes first.

**An `apply` on disk** writes, moves and removes several files, and one stopped midway, by a crash or a killed
process, must still leave a graph that reads as before or as after, or one that the next command finishes. Everything
on disk is an entry, a name in the folder of a record, and the plan lists what to do with each: nothing for an entry
that is the same before and after (a folder that stays in its folder under its name is carried by it, with what is in
it); a move for another entry; the new bytes written at the entry they belong to, and the old entry removed if it is
another; a removal for an entry that is gone.

1. Before touching any record, the tool writes each new file to a temporary file in `.typed-graph/` at the root,
   beside the index (see "The index"), and syncs it. Not beside its target: the target's folder may itself be moving.
2. Then it writes the plan, the steps that put the files in place, to a journal, `.typed-graph/journal.json`, in two
   halves with a checkpoint between them. The first half **clears**: each file or folder that is to move goes to a
   name of its own in `.typed-graph/`, and what goes is removed, the deepest old path first, so what is inside is out
   before what holds it moves or goes. The second **places**: it makes the new folders, then renames what was moved
   and the new files into place, the shallowest new path first, so a folder is there before what goes in it. Clearing
   before placing is what lets any combination of edits work in one `apply`: two records swapping names, a record
   made where another was deleted or moved from, a file turning into a folder of the same name, a file renamed only in
   case, even on a file system that ignores case. No file is ever half-written.
3. At the checkpoint the journal is replaced, by a rename, with the steps after it: the first half must not run again
   once the second has begun, or it would take away what was just placed.
4. The journal is removed when every step is done.
5. A tool opening a graph that holds a journal finishes the `apply` from it before anything else: a step whose source
   isn't there is skipped, since its result is already on disk. An interrupted `apply` is completed, never left
   half-applied. Between a crash and the next command, a file that was to move is missing from its folder and is in
   `.typed-graph/`: nothing is lost, and the next command puts it in place.

With `commit` set to `true`, an `apply` that changed something ends as one commit of the files it created, changed,
moved or removed, made once the journal is done and while the write lock is still held. A dry run, a refused `apply`
and one that changes nothing make none. Only those files go in: whatever else is staged, modified or untracked stays
as it was, and a file the `apply` changed goes in whole, with edits the person hadn't committed. A moved folder goes
with all it holds. Files git ignores are left out, and when nothing is left there is no commit. The graph may be the
repository's root or a folder inside it. The message is the `reason` the caller gave, else `Change 1 record` or
`Change N records`, N counting the records changed and deleted. The author is the caller's `author`, else git's own;
the committer is always git's. The person's git configuration and hooks apply as for a commit made by hand. If the
commit can't be made (not a repository, no git, a hook refuses, a merge in progress, no identity), the files stay
written and the caller is told why, as a warning and not a failure, since the `apply` happened. An `apply` that was
interrupted and is finished by a later command isn't committed: a read must not make a commit or run hooks, so the
person commits those files. A rename that changes only the letter case, on a file system that ignores case, isn't
seen by git, and the commit keeps the old name. Without `commit`, commits are the person's, as for any other change
to the folder.

**Merges.** Different records are different files and never conflict. Two edits to one record conflict only where
they touch the same or neighbouring lines. A merge driver that merges a sorted array as a set can be registered for
`*.toml` in `.gitattributes`; the format doesn't require one.

## The index

A folder alone can't meet the costs the specification sets ("What the operations cost"): a record's inverses, a
lookup by id or alias, a move's links to rewrite and a search over text would each read every file. So the tools
keep an index beside the graph, `.typed-graph/index.sqlite`, a SQLite file that only the tools write.

1. **What it holds,** all derived from the files: each file's fingerprint, its size, modification time and inode;
   each record's parsed metadata and declarations; the records by id, by name, by alias, and children by key; the
   links in both directions, those read from text included; a full-text index of markdown and other `text/*`
   files, as the database keeps; and, where the tool has an embedding model, the vector index for search by meaning,
   in a `sqlite-vec` table, with the model's name so that a change of model rebuilds it.
2. **How it catches up.** Opening the graph walks the folder and compares each file's fingerprint with the index's,
   then parses only the files that changed, appeared or went: a walk of a few thousand files costs milliseconds in
   `stat` calls, and after a `git pull` only the files git touched are read again. A process that stays open, such as
   an editor's plugin or `grove mcp`, may watch the folder instead of walking it.
3. **It is never the truth.** Deleting it costs one full read of the folder; a tool that finds it from another
   format version, or unreadable, rebuilds it. Every clone builds its own, so `.typed-graph/` holds a
   `.gitignore` that has git ignore the whole folder, and the person's own `.gitignore` isn't touched. Being a dot
   folder, it is never read as part of the graph.
4. **`apply`s run one at a time** per graph, under the index's write lock, which also guards the journal: a second
   tool waits for the first, as in a database. A person editing files by hand takes no lock, and their edits are
   caught up at the next call like any other.
5. **The end-of-apply check** looks only at what the edits can affect, through the index, as the specification
   requires.
6. **Search has its own store, and it is built.** What is read out of documents, and the vectors, are files in the
   service's folder, `~/.local/state/typed-graph/search/<graph>/`, and not in SQLite beside the graph. They are named by the
   hash of what they were made from, so a file that is moved is not read again and one that changes is. The service reads
   in the background, each document in a process of its own, as a broken one may crash its reader. It holds the words of
   every record in memory and looks through all of them: in a graph with 40 MB of text that takes milliseconds, so a
   full-text index would add nothing. It isn't in the graph's folder, because that may be synced or shared, and what is in
   a document would go along.
7. **`changes` is answered from the index.** The index counts each catch-up and each `apply` that changes
   something, marks each record with the count that last changed it, and keeps the records gone with the count they
   went at. A cursor is the index's own identity and a count, so a cursor from a rebuilt index, or another clone's,
   answers `reset`. Edits by hand show up once caught up, at the next call or the watcher's next event.

Until it is built, `grove serve` keeps the graphs in memory and catches up by the same fingerprints
([the command-line tool](cli-design.md#the-service-keeps-the-graphs)). Without the service, each command reads the folder
in full.

## Converting

A folder can't hold everything the model can store: a file system has one name per path, and a few names that the
model keeps and reports can't be written as files. A conversion into a folder looks for those records first, and
refuses with a problem for each, writing nothing, until they are settled in the source:

| Code | A record that | Fix |
| --- | --- | --- |
| `files.case_clash` | Has a sibling that a common file system takes for the same file: a file name, extension included, identical as written, or one differing only in case or in Unicode normalisation, such as `Notes` and `notes` | Offered: rename one |
| `files.read_as_index` | Is a blob whose key is its parent's, which a folder would read as the parent's own text | Offered: rename it |
| `files.unwritable_name` | Has a name that breaks the limits for names (`invalid_name`) | Offered: rename it |
| `files.missing_bytes` | Is a blob whose bytes the source doesn't hold, such as `db.missing_blob` | Offered: clear its content, or delete it |

Converting out of a folder is refused for the two problems where the folder itself reads only part of what is
written: `files.metadata_twice`, whose second block would be dropped, and `files.two_indexes`, whose second index
would come back as a child it can't be written as. Their fixes are the ones below.

**What a round trip doesn't keep, and asks nothing about:** the comments and layout of a person's TOML, and which of
a markdown file's two places held its metadata, none of which the model stores. A converted folder is written in the
tools' one form (see "Writing files").

## Problems of the files representation

Beside the model's problems, prefixed `files.`:

| Code | When | Read as | Fix |
| --- | --- | --- | --- |
| `files.invalid_metadata` | A metadata file, a front-matter block or a `.tree.toml` that isn't valid TOML | As if that file weren't there | Offered: none; the parser's message says where |
| `files.metadata_twice` | A record has metadata both at its top and beside it | The block at the top | Offered: merge them into one place |
| `files.unknown_media` | A file has no extension and its metadata gives no `media_type` | A blob of `application/octet-stream` | Offered: the media type its bytes suggest |
| `files.two_indexes` | A folder holds two files named like it, such as `Scan.pdf` and `Scan.md` | The one first by name as written is the index; the other is a child named like its parent | Offered: rename one |
| `files.orphan_metadata` | A `<file>.toml` whose file is gone | A TOML file like any other | Offered: delete it, or move it beside the file meant |

## Defaults taken now

- **`.node.toml` and `.tree.toml` are fixed names,** not settings, so a tool reads any folder without first reading the
  settings. They start with a dot so they take no record's name, at the cost of being hidden in most file browsers;
  a person editing them by hand shows hidden files. `graph.toml` stays visible, since it tells a person the folder
  is a graph, and so a file named `graph.toml` can't be a record directly under the root.
- **A markdown file's metadata may sit at its top or beside it.** At the top is easier to keep with the text by hand;
  beside it leaves the text untouched for apps that don't know the format. If both are found in use and confuse
  people, one will be chosen.
- **The settings are a folder,** `.service/settings/.node.toml`, since the settings record holds no blob, and a
  container is a folder.

