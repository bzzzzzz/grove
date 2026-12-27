# The model specification

The [data model](model-design.md) stated exactly, as the data a graph holds and the operations on it, independent of
how it is stored. The brief says why the model is shaped this way and defines its concepts; this doc says what each
one is, field by field, for whoever builds a representation, a core tool or an extension. The files representation
([files-design.md](files-design.md)) and the database representation ([db-design.md](db-design.md)) say only how
this data is written down.

**Status:** drafted in full: the data, the operations, the query language and the problems.

## Notation

The data is written in [TypeSpec](https://typespec.io), which describes data and operations without assuming a
protocol, and from which the JSON Schema of the canonical form is generated once the tools exist. Until then the
blocks below are the source and aren't compiled. Three conventions:

- `?` marks what may be left out. A missing value takes the default the brief gives it, or is derived.
- `Record<T>` is TypeSpec's map from a string to a `T`. A graph's records are `StoredRecord` and `RecordView`, so
  the two never mix.
- Comments starting `//` say what TypeSpec can't: a rule a value must follow, or what is derived from what.

The data has two levels. **Stored** is what every representation keeps and gives back unchanged: a graph converted
between representations keeps this level, once the few records the target can't hold are settled (see "The whole
graph"). **Read** is the stored record with everything
derived from it, what a person, an agent or an extension is given when it reads.

## Names, keys and paths

```tsp
/** Free Unicode text, within the limits of rule 2 below. Never a format. */
scalar Name extends string;

/** A name's form for comparison, derived, never stored. */
scalar Key extends string;

/** Names from the root down to a record, joined by "/", the root's own name left out: the root's path is "". The last
 * has the blob's extension when only that tells it from a sibling file (see "Names, keys and paths", 4). */
scalar Path extends string;
```

1. **A name never holds a format.** A blob's extension is a part of its own (see the blob below): the PDF dropped in
   as `contract.pdf` is named `contract`, and `Node.js` is all name.
2. **A name holds only what every common file system can,** so that any graph can be written as files without
   escaping. It isn't empty; it doesn't start with `.`, except the service tree's `.service`, nor end with `.` or a
   space; it holds no control character (category `Cc`) and none of `/ \ : * ? " < > |`; it isn't a name Windows
   reserves, `CON`, `PRN`, `AUX`, `NUL`, `COM1` to `COM9` or `LPT1` to `LPT9`, in any case; and it is at most 200
   bytes in UTF-8, which leaves room for an extension and a metadata file's suffix.
3. **A name's key** is the name folded by Unicode's `NFKC_Casefold`, with every character whose general category
   isn't a letter (`L`), a mark (`M`) or a number (`N`) replaced by `_`, one for one, runs not collapsed. `Sofa from
   Ikea` has the key `sofa_from_ikea`; `C++` is `c__` and `C#` is `c_`.
4. **Keys are unique among the children of each parent,** the secondary parents included, but for files that differ in
   their extension. A model and its export, `clip.3mf` and `clip.stl`, are two good siblings, both named `clip`, and
   the path of each then ends with its extension: `Parts/clip.3mf`. So do the paths of a file and a sibling named
   like it with its extension, as `IMG.CR2` and the photo editor's `IMG.CR2.xmp`. This holds for blobs that have an
   extension and no children, and extensions are compared by key. Any other two siblings with one key are an error,
   such as the folder `poster` and the file `poster.psd`; each is still found by its id or by its name as written
   (rule 6).
5. **A record's key differs from each of its parents' keys.** A folder's own text is the file named like the folder,
   so a child of that name would be taken for it.
6. **Paths and names in links are compared by key,** segment by segment. `purchases/sofa-from-ikea` finds
   `Purchases/Sofa from Ikea`. A segment that matches one child's name exactly, as written, finds that child before
   any comparison by key, so of the clashing siblings `Notes` and `notes`, the path `Notes` finds the first. Two
   siblings whose names are identical as written are found by their ids, or with their extensions (rule 7); the name
   alone, in a path or a link by name, is ambiguous.
7. **A path's last segment may carry a blob's extension:** `Wiktenauer Version/0033_I.1v.3.md` finds the blob named
   `0033_I.1v.3` with the extension `md`, as people and apps write paths to files. The record whose own path ends
   in the segment is found first, so `IMG.CR2` finds the photo and not `IMG.CR2.xmp`; then one whose name matches the
   whole segment, such as a container named `Node.js`.
8. **A record's default title** is its name, as written: `Sofa from Ikea`.
9. **The key `_service` is reserved among the root's children** for the service tree, named `.service`.

**Links in text.** A markdown blob's links are read in the forms the settings list (see "The service tree"), and
each is read to a `Ref` the same way in every representation:

1. **A markdown link** `[words](target)` is a link when its target isn't a URL. The target is percent-decoded
   (`Wiktenauer%20Version` is `Wiktenauer Version`) and read as a path relative to where the text sits, as a
   file's links are relative to its folder: the record itself when it has children or declarations, or when its
   representation keeps it in a folder of its own all the same; else its home parent. `..` goes up a level; if
   nothing is there, the path is read from the root. Anything after a `#` is dropped. When an edit changes which of
   the two it is, such as a first child, the relative text links are rewritten to keep their targets.
2. **A wikilink** `[[target]]` or `[[target|words]]` is a link by name, or by path when the target holds a `/`;
   anything after a `#` is dropped.
3. **A `move` rewrites a text link in the form it was written:** relative stays relative, from the root stays from
   the root (with a leading `/` when a nearer record now has that path), an extension written stays written, and
   what was percent-encoded is encoded again. It rewrites the relative links of the moved text too, since they read
   from where it sits, and the images of a note (`![](receipt.jpg)`), which aren't read as links but would break with
   it. A link whose form can't name the new path, such as a wikilink to a path with a `#`, is left as written.

## The stored graph

```tsp
/** 26 lower-case letters and digits (a ULID). Unique in the graph, never changed or reused. */
scalar Id extends string;

model Graph {
  /** The version of this specification the graph follows, "major.minor". */
  format: string;
  /** The root first. The graph's id is the root's id. */
  records: StoredRecord[];
}

model StoredRecord {
  /** Its parents, in one tree; the first is its home. Empty only for the root. */
  parent: Link[];
  name: Name;
  id?: Id;
  /** Only when named; otherwise derived (see "How a record's type is found"). */
  type?: TypeName;
  title?: string;
  aliases?: string[];
  sources?: Source[];
  /** Untyped links. Links in the text are read as related too, and aren't stored here. */
  related?: Link[];
  /** The records this one supersedes; read from their end as `replaced by`. */
  replaces?: Link[];
  /** Whether a person or an agent wrote it, as the writers said; written only by `apply` (see "Replaces and
   * origin"). */
  origin?: Origin;
  /** The fields of its type, link fields declared above it, imported groups, and unknown fields, kept as found. */
  fields?: Record<Value>;
  content?: Blob;
  /** What the record declares for itself and the records below it. */
  declares?: Declarations;
  /** The built-in types' own parts; each only on a record of that type. */
  trait?: Trait;
  view?: View;
  mount?: Mount;
  settings?: Settings;
}

model Blob {
  /** An IANA media type, such as "text/markdown" or "application/pdf": how the bytes are read. */
  mediaType: string;
  /** The suffix the blob is known by, without the dot, such as "jpeg" where "jpg" is usual; empty for none. */
  extension: string;
  bytes: bytes;
}
```

A record has one of two **shapes,** by its content: a **container** holds none, a **blob** holds a `Blob`. Shape
follows from content only: a container may have no children, and a blob may have children, such as a task with its
text and its documents. The shape picks the record's generic type and which default a parent's `children` gives it.

1. **The media type says how a blob is read.** `text/markdown` is parsed: its links are read as related links, and
   it is searched as text. Any other `text/*` is searched as text. Anything else is bytes to the core tools; `search` finds the text of a
   document too, such as a PDF, where a tool can read it, and an extension may read more.
2. **The extension is kept as the blob is known by it,** and may be empty, as for a file named `LICENSE`. A blob made by
   a tool with no extension named gets the media type's usual one. It is kept because media types and suffixes don't map
   one to one: `jpg` and `jpeg` are one media type, and an unknown suffix is only `application/octet-stream`.
3. **Size, hash and the like are derived,** never stored.

Two rules for the graph as a whole:

1. **A record has an id only when something gave it one:** `identify`, or a tool that links to it by id. A
   representation never adds ids of its own accord; a database's own row keys are its own, are never an `id`, and
   never appear in an export. So a graph of 516 passages without ids converts to a database and back without ids.
2. **The format version** rises in its major part on a change an older reader would misread, and in its minor part
   on one it can read past, such as a new optional field. Each representation records the version it holds in a
   place of its own, and `export` writes it in `format`.

## Replaces and origin

```tsp
model Origin {
  /** Who created the record: "import" for one brought in from outside the graph by a tool. */
  by?: "person" | "agent" | "import";
  /** The parts an agent wrote that no person has written or confirmed since: field paths, or `content`, `type`,
   * `title`, `aliases`, `sources`, `related`, `replaces`, `parent`, `trait`, `view`, `mount`, `settings`. */
  unconfirmed?: FieldPath[];
}
```

1. **`replaces` is a built-in relation,** a `many` link field with the inverse `replaced by`, stored on the newer
   record, so writing a replacement never touches the record it replaces, an unchangeable one included. A record that
   something replaces is **replaced**; one that nothing replaces is **current**. Following `replaces` back walks the
   chain; a chain that leads back to where it started is `replacement_cycle`, and every record in it reads as
   current.
2. **`origin` is written only by `apply`,** from the writer's `as` (see "Writing"), never by `set`. An `apply` `as`
   an agent sets `by` on the records it creates and adds every part it writes to `unconfirmed`; an `apply` `as` a
   person sets `by` on the records it creates and takes every part it writes out of `unconfirmed`, and `confirm` takes
   parts out without changing them. An `apply` without `as` records nothing. When `unconfirmed` empties it is left
   out, and `origin` with it when `by` is unknown.
3. **What an edit lists.** An agent's `create` lists each part the edit gives, `type`, `title`, each key of `fields`
   and `content`, and not the name or the home, which `by` says are the agent's. `set`, `unset`, `add`, `remove` and
   `content` write the part they name, and a `move` to another home writes `parent`; a rename alone writes no part.
   An agent lists a part when the edit changed something, `unset` and `remove` included, so that a person sees
   something was taken away. A person takes it out even when the value was already that, since they wrote it.
   `identify`, `delete` and what the tool does by itself (the alias a `move` leaves, links it rewrites, parent links
   it drops) mark nothing, and `by` never changes on an existing record. The copies of a `copy` get the `by` of the
   `apply`, never the original's, and for an agent every part the copy holds.
4. **A part covers what is below it by path.** Taking out `declares.types` takes out `declares.types.agreement.title`
   too; listing a part lists only it. Confirming a part that is neither listed, built in nor declared there is refused
   as `unknown_field`.
5. **Origin isn't authorship.** It says whether a person or an agent wrote, never which one; names belong to
   authored changes, through `author`. A record without `origin` was written by an unknown writer, which is every
   record of a graph written by hand.
6. **A representation keeps `origin` as written,** like any stored part, including in a file edited by hand. A
   person who edits a value in a file by hand and leaves it listed as unconfirmed is trusted to know; the tools
   rewrite it only on the next `apply`.

## Values

```tsp
/** A value of a field, by the field's kind. A `many` field holds an array of them. */
union Value {
  text: string,        // text, choice (one of the declared choices), url
  number: numeric,
  boolean: boolean,
  date: plainDate,
  datetime: offsetDateTime,   // with its offset, as entered
  link: Link,
  source: Source,
  group: Record<Value>,       // a group's named fields; also an import's group, such as `publish`
  many: Value[],
}

model Link {
  to: Ref;
  /** What the link means here, shown from both ends. */
  note?: string;
}

/** A record, named by path, by id, by name, or in another graph. */
union Ref {
  path: { path: Path },
  id: { id: Id },
  name: { name: Name },   // the one record of that key in the graph; several are ambiguous
  graph: { graph: Name; ref: { path: Path } | { id: Id } | { name: Name } },  // a graph named in the settings
}

/** A link out of the graph. */
model Source {
  /** A URL or a command. */
  at: string;
  /** One of the source kinds declared above. */
  kind: Name;
  /** What is there. */
  what?: string;
  /** When to go there. */
  when?: string;
}
```

1. **An unordered `many` field is a set:** order isn't kept, and a value appears once. A field declared `ordered` is
   a list.
2. **A link holds a `Ref` as written,** never what it resolved to, so a link that no longer resolves is kept as it
   was.
3. **A stored `parent` names its parent by id when the parent has one, else by path.** The path matches names as
   written before keys (see "Names, keys and paths", rule 6), so the children of two clashing siblings keep their
   homes through an export and a conversion.
4. **The canonical form writes a value plainly by its field's kind** when the field is declared where the record is
   and the value is valid for it: `"2026-11-30"` for a date. Any other value, of an unknown field or invalid for its
   field, is written with the kind it was read as, `{ "kept": "text", "value": "2026-11-30" }`, so that conversion
   neither makes an invalid value valid nor turns an unknown field's date into a text. A kept value's kind is a
   field kind, or one of two that no field takes but a person may write in a file: `localDatetime`, a date and time
   with no offset, and `time`, a time of day. Each is an invalid value in any declared field.

## Declarations

```tsp
/** A type's name: a key, with no ".". An imported one is prefixed by the imported node's key and a ".", as
 * `workbench.board`. */
scalar TypeName extends string;
/** A field's name: a key, with no ".", so that a `FieldPath` splits cleanly. */
scalar FieldName extends string;

model Declarations {
  imports?: Import[];
  types?: Record<TypeDecl>;
  /** Fields usable by any record below, whatever its type, such as `inspired by`. */
  fields?: Record<FieldDecl>;
  rules?: Rules;
  sourceKinds?: Record<SourceKind>;
}

model TypeDecl {
  description?: string;
  /** Whether its records hold content: "blob" (one without is incomplete) or "none". Either, when left out. */
  content?: "blob" | "none";
  /** content "blob": the media types it accepts, such as "image/*". Any, when left out. */
  media?: string[];
  /** In the order they're shown and written. */
  fields?: Record<FieldDecl>;
  /** The fields a complete record has. */
  complete?: FieldName[];
  /** The types it may sit under. Any, when left out. */
  under?: TypeName[];
  /** The type of its children that name none: one for every shape, or one per shape. */
  children?: TypeName | ByShape;
  /** Its children are ordered by this field of theirs; by key when left out. */
  order?: FieldName;
  /** Its records never change once written. */
  unchangeable?: boolean;
}

model ByShape {
  container?: TypeName;
  /** One type for every blob, or one by media type, such as { "text/markdown": "note", "*/*": "agreement" }. */
  blob?: TypeName | Record<TypeName>;
}

model FieldDecl {
  kind: "text" | "number" | "boolean" | "date" | "datetime" | "choice" | "url" | "link" | "source" | "group";
  description?: string;
  /** Holds several values: a set, unless `ordered`. */
  many?: boolean;
  ordered?: boolean;
  /** Derived, never written: a record without the field reads as holding it. */
  default?: Value;
  /** kind "choice": the values it may take. */
  choices?: string[];
  /** kind "link": the types it may point to; any, when left out. */
  to?: TypeName[];
  /** kind "link": the name its links are read by from the other end, which makes it a relation. */
  inverse?: FieldName;
  /** kind "link": a link holds for the target's subtree too, until a link of this field below replaces it. */
  appliesBelow?: boolean;
  /** A program keeps the field for itself. */
  internal?: boolean;
  /** kind "group": its named fields. */
  fields?: Record<FieldDecl>;
}

model Rules {
  /** The type of records directly under this node that name none. */
  children?: TypeName | ByShape;
  /** In order, the first that matches wins. */
  match?: MatchRule[];
}

model MatchRule {
  /** Over paths from this node, compared by key; `*` stays within one level, `**` crosses levels. */
  pattern: string;
  /** Only blobs of these media types, such as "application/pdf". */
  media?: string[];
  type: TypeName;
}

model SourceKind {
  /** What sources of this kind cover. */
  description: string;
}
```

1. **A declaration holds for the node and every record below it,** down to where a lower node declares the same name.
   Declaring a type or a field name that a node above already declares is an error, and so is finding two
   declarations of one name on two paths to one record.
2. **A link field's `inverse` is never stored:** it names the field the target shows. An inverse's name is a field
   name like the others: declaring it where a field or another inverse of that name already holds is `redeclared`.
3. **The built-in parts' keys are reserved as field names:** `name`, `key`, `path`, `title`, `type`, `id`,
   `aliases`, `parent`, `children`, `related`, `replaces`, `replaced_by`, `origin`, `sources`, `content`, `media`,
   `extension`, `declares`, `trait`, `view`, `mount` and `settings`, compared by key, and as an inverse's name too. A
   person's full name is a field such as
   `full_name`.
4. **A default is derived, never written.** A record without the field reads as holding the default, in
   `RecordView`, in queries, and for `complete`; `create` writes only what it is given.
5. **Every name a declaration uses must mean something.** The types named in `children`, `rules.children` and a
   match rule's `type` hold at the declaring node; the fields in `complete` and `order` are the type's own; a type
   named in `under` or `to` is declared somewhere in the graph or its imports; and each option suits its field's
   kind (`choices` only on a choice, `to`, `inverse` and `appliesBelow` only on a link, `fields` only on a group). A
   declaration breaking this is `invalid_declaration`: that part of it is ignored, and `apply` refuses to write it.
6. **An `internal` field is one a program keeps for itself.** What shows a record to a person sets it apart and
   doesn't offer it for editing. `apply` treats it as any field.

## Imports and traits

```tsp
model Import {
  /** A node whose declarations come in: usually under `.service/extensions`, or in another graph. */
  from: Ref;
  /** Which of the owner's types fulfil the imported traits: type -> trait -> mapping. */
  maps?: Record<Record<TraitMapping>>;
}

model TraitMapping {
  /** The trait's field -> the type's field, for the names that differ. */
  fields?: Record<FieldName>;
  /** The trait's version the mapping was written for; `apply` sets it to the trait's version when left out. */
  version?: int32;
}

/** The part of a record of type `trait`, a child of the node others import. */
model Trait {
  /** Raised on each change a consumer of the trait would misread. */
  version: int32;
  description?: string;
  fields: Record<FieldDecl>;
}
```

1. **An import holds for the importing node and every record below it.** The imported node's types, fields and
   source kinds hold there as if declared there, under the imported node's key: its type `board` is
   `workbench.board`, its fields are a group field `workbench` on the record, and its traits are named the same way,
   `upheap.workable`. Rules aren't imported: they are about places in the owner's tree.
2. **Names inside the imported declarations are the imported node's own.** In the workbench's `board`, `children:
   "card"` means `workbench.card`, even where the owner declares a `card` of their own. `describe` and a record's
   `resolved` type show them with the prefix.
3. **Imports aren't transitive.** The imported node's own imports stay with it.
4. **Importing a node again below a node that already imports it is an error,** as declaring a name twice is.
5. **A mapping names a type that holds where the import is,** and a trait of the imported node. A trait field that
   isn't mapped is read from the type's field of the same name.
6. **A trait is read and written under its own field names.** A record that fulfils a trait shows its values in
   `RecordView.traits` under the trait's names, `upheap.workable` giving `due` from the type's `deadline`; an edit
   may name a trait field, `upheap.workable.due`, and writes the type's field the mapping names; a query compares
   one the same way. An extension works through these alone and never applies a mapping itself.
7. **A mapping is written for one version of its trait.** A trait's version rises on each change a consumer would
   misread, so a mapping written for a lower version is `stale_mapping`: it still applies, and `TraitView` shows
   both versions, for an extension to decide whether to trust the values. Setting the mapping's `version` to the
   trait's, after checking it, clears the warning.

`Purchases` importing Upheap's node from the service tree, in the canonical form:

```json
{
  "imports": [{
    "from": { "path": ".service/extensions/upheap" },
    "maps": { "purchase": { "upheap.workable": { "fields": { "due": "deadline" }, "version": 1 } } }
  }]
}
```

## The built-in types

| Type | What it is | Its part |
| --- | --- | --- |
| `container` | Generic, for a record holding no content | — |
| `blob` | Generic, for a record holding content | — |
| `view` | A saved query; its children are its results, derived | `view` |
| `mount` | A node or tree of another graph, shown here as this record's subtree | `mount` |
| `trait` | A shared contract, under a node others import | `trait` |
| `settings` | The graph's settings, one record in the service tree | `settings` |

```tsp
model View {
  /** In the query language (see "The query language"). Its results are the view's children, derived. */
  query: string;
}

model Mount {
  /** The other graph's node whose subtree appears under this record. */
  from: Ref;
}
```

A mounted subtree is read from the other graph and stored there. Its records are found by paths through the mount,
and keep their own ids.

## The service tree

The root's child `.service` holds the graph's settings and its extensions. It is a tree like any other, except that
reading a graph leaves it out unless the reader asks for it.

```
.service/
  settings             the graph's settings (type settings)
  extensions/
    publish/           an extension: declares its types and fields; imported where it should work
      page             a trait (type trait)
      config           its configuration, of a type the extension declares
```

```tsp
model Settings {
  /** Other graphs this one links to, by the name links use. */
  graphs?: Record<{ id: Id; at?: string }>;   // `at`: where to find it, a path or a URL
  /** Link forms read in text. Default ["markdown"]. */
  links?: ("markdown" | "wikilink")[];
}
```

A representation adds settings of its own beside these, such as the files representation's ignored paths; they
live in the same record, as fields the representation declares.

## Reading a record

```tsp
model RecordView {
  ...OmitProperties<StoredRecord, "content" | "title">;
  /** Its blob without the bytes, which `content` reads. */
  content?: BlobInfo;
  /** The fields reading their default, which `fields` holds as if stored. */
  defaulted?: FieldName[];
  key: Key;
  /** A hash of the stored record, derived: a write can name the revision it was made from. */
  revision: string;
  /** Through its home. */
  path: Path;
  /** Through each of its parents, home first. */
  paths: Path[];
  /** The stored title, or the name. */
  title: string;
  resolved: ResolvedType;
  /** Ordered by its type's `order`, else by key. Secondary children included. */
  children: RecordRef[];
  /** Related links read from its text, beside the stored ones. */
  textLinks: Link[];
  /** Links pointing at it, by the inverse's name: `quoted in`, and `replaced by` for the records replacing it. */
  inverses: Record<LinkFrom[]>;
  /** Links applying to it from a record above, by field. */
  fromAbove: Record<LinkFrom[]>;
  /** The traits it fulfils where it is, by trait name, read through their mappings. */
  traits: Record<TraitView>;
  /** Fields its type's `complete` asks for and it lacks; `content`, when its type asks for a blob and it holds none. */
  missing: FieldName[];
  problems: Problem[];
}

model TraitView {
  /** The trait's version, and the one its mapping was written for: lower is `stale_mapping`. */
  version: int32;
  mappedFor: int32;
  /** Each of the trait's fields -> the type's field it is read from, mapped or of the same name. */
  fields: Record<FieldName>;
  /** The record's values under the trait's field names, defaults included. A value not of the trait field's kind
   * reads as unset, as in a query. */
  values: Record<Value>;
  /** The trait's fields the record holds no value for. */
  missing: FieldName[];
}

model BlobInfo {
  mediaType: string;
  extension: string;
  /** Derived. */
  size: int64;
  /** Derived: a hash of the bytes. */
  hash: string;
}

model ResolvedType {
  name: TypeName;
  from: "named" | "rule" | "parent" | "generic";
  /** The node whose declarations gave it; none for a generic type. */
  declaredAt?: Path;
}

model RecordRef {
  path: Path;
  id?: Id;
  title: string;
}

model LinkFrom {
  from: RecordRef;
  field: FieldName;
  note?: string;
}

model Problem {
  /** "error" makes the graph ambiguous; "warning" is anything else reported. A missing field is in `missing`. */
  level: "error" | "warning";
  /** Stable, for tools to branch on: one of those under "Problems". */
  code: string;
  message: string;
  field?: FieldName;
  /** Ways to fix it, if a tool can tell (see "The whole graph"). */
  fixes?: Fix[];
}
```

**How a record's type is found,** the first that applies:

1. Its stored `type`.
2. The first `rules.match` pattern that matches one of its paths: its home path first, then the others in the order
   of its parents, and on each path from the nearest node up.
3. Its home parent's type's `children`, for its shape and media type.
4. Its home parent's `rules.children`, for its shape and media type.
5. Its generic type, by shape.

A stored type found nowhere above the record, or declared differently on two of its paths, is reported, and the
record reads as its generic type.

## Operations

Every tool works through these operations: the command line, the MCP server for agents and the core library are thin
layers over them, and an extension uses the same ones. They work the same on any representation. A representation
may do more, such as reading a file a person just saved, but never needs an operation of its own.

The operations fall in three groups: reading, which never refuses a graph for what's wrong with it; writing, where
every change goes through one operation, `apply`; and the whole graph, to make, check, heal and convert one.

### Reading

```tsp
interface Read {
  /** One record, with everything derived. */
  get(ref: Ref, options?: ReadOptions): RecordView | Refusal;

  /** A record's blob, with its bytes. The other reads leave the bytes out. */
  content(ref: Ref): Blob | Refusal;

  /** Which records a reference leads to, and how. Several when it is ambiguous; none when it is broken. */
  resolve(ref: Ref): Resolution;

  /** A record's subtree, to a depth, in its order. */
  tree(ref: Ref, options?: ReadOptions & { depth?: int32 }): TreeNode | Refusal;

  /** What may go under a node: the declarations that hold there, and what a new child would be. */
  describe(ref: Ref): Place | Refusal;

  /** Records matching a query in the query language. */
  query(query: string, options?: ReadOptions & { scope?: Ref }): RecordView[] | Refusal;

  /** Records whose names, titles, aliases, fields or text match words or meaning, best first. */
  search(text: string, options?: ReadOptions & SearchOptions): RecordView[] | Refusal;

  /** What was written since a cursor, by any way of writing. Without one, only the cursor to start from. */
  changes(since?: Cursor, options?: ReadOptions): Changes;
}

/** Opaque, and the graph's own: where a caller left off reading `changes`. */
scalar Cursor extends string;

model Changes {
  /** Records created or changed since, as they are now. */
  changed: RecordRef[];
  /** Records gone since, by the id they had, if any, and the path. */
  deleted: { id?: Id; path: Path }[];
  /** The cursor to pass next time. */
  cursor: Cursor;
  /** The representation can't answer from that cursor; the caller reads afresh, and the lists are empty. */
  reset?: boolean;
}

model ReadOptions {
  /** Include the service tree. Left out of every answer otherwise. */
  service?: boolean;
}

model SearchOptions {
  scope?: Ref;
  types?: TypeName[];
  /** Words through the full-text index, meaning through the vector index, or both, ranked together. Default "both"
   * where a vector index exists, else "words". */
  by?: "words" | "meaning" | "both";
  /** Include records that another replaces. Left out otherwise. */
  replaced?: boolean;
}

model Resolution {
  records: RecordRef[];
  /** What matched: a path, an alias (its own or an ancestor's), an id or a name. */
  via?: "path" | "alias" | "id" | "name";
}

model TreeNode {
  record: RecordView;
  children: TreeNode[];
}

model Place {
  node: RecordRef;
  /** Every type that holds here, the imported ones under their prefix, with the node that declares each. */
  types: Record<{ declaredAt: Path; type: TypeDecl }>;
  /** The link fields any record here may have. */
  fields: Record<{ declaredAt: Path; field: FieldDecl }>;
  imports: { declaredAt: Path; import: Import }[];
  sourceKinds: Record<SourceKind>;
  /** The type a new child would get with no type named: by shape, and for a blob by media type. */
  children: ByShape;
  /** The match rules that hold here, nearest first. */
  rules: MatchRule[];
}
```

1. **Reading never refuses for a problem in the graph.** A refusal from a read says only that the reference led
   nowhere (`not_found`), or to several records where one was needed (`ambiguous`), which `resolve` tells apart,
   that a query is malformed (`invalid_query`), or that a search by meaning was asked where no vector index exists
   (`no_meaning_index`).
2. **A path resolves through aliases.** A path that leads nowhere is tried against the aliases of the records it
   passes, so after `A/B` moves to `C/B`, `A/B/x` still finds `C/B/x` by the alias `A/B` that the move left. When
   `x` has moved on from `C/B` since, the path `C/B/x` is tried the same way, so it is found by the alias that
   move left.
3. **`search` ranks; `query` matches.** By words, every word must appear in the name, title, aliases, fields or text,
   ignoring case. Unlike in a query's `text`, a word also matches inside a longer one, and across Latin and Cyrillic
   letters by its usual spellings: `ola` finds `Viola` and `Оладьи`. A whole word ranks before the start of one, and
   that before the inside; and a name or alias before a field, and that before a text. By meaning, the records
   nearest the question in the vector index are taken, however few words they share with it, and those that are far
   from it are left out, so a search by meaning may answer nothing. `both` merges the two rankings. What a vector
   index holds and which model embeds is the representation's and the tool's (see "What the operations cost"); the
   answer's set never depends on the model when searching by words. Records that another replaces are left out unless
   `replaced` is asked, so a search finds what holds now; a query leaves out nothing it isn't told to.
4. **`describe` is what an agent asks before it adds a record:** which types it may use, what fields each has, and
   what a new record would be if it named no type.
5. **`changes` is how a caller keeping state of its own catches up,** such as an extension's ranking or an
   editor's view, without reading the graph again. It lists records whose stored parts changed, by `apply` or by a
   representation's own ways of writing, such as a file edited by hand. A derived change shows through the stored
   one behind it: a new inverse as the record holding the link, a changed declaration or import as its node, under
   which the caller reads again. A moved record is listed at its new path, and the records below it moved with it.
   One graph's changes leave out its mounts: a caller follows a mounted graph's own. A representation answers
   `reset` when it has lost track since the cursor, such as when its history was pruned or its index rebuilt.
6. **Reads answer whole lists, without blob bytes.** This assumes graphs of the size the brief names, hundreds to a
   few thousand records, whose views fit in memory; a query that may match many records says `limit`. A graph tens
   of times larger would need cursors on `query`, `search` and `tree`, and the specification adds them then.

### Writing

Every write is an `apply` of a list of edits. The edits are applied in order and the result is checked once, at
the end: an edit may pass through a state that the next one repairs, such as a `create` before the declaration it
needs. A reference that leads nowhere refuses at its edit; everything else is checked on the final state, and a
refusal names the first edit involved. If anything is refused, nothing is written.

```tsp
interface Write {
  apply(edits: Edit[], options?: ApplyOptions): Applied | Refusal;
}

model ApplyOptions {
  /** The revisions the edits were made from: a record that has changed since is a conflict. */
  revisions?: Record<string>;   // record path or id -> revision
  /** Whether a person or an agent is writing, which `origin` records. Left out, nothing is recorded. */
  as?: "person" | "agent";
  /** Who made the change and why, for a representation that keeps authored changes. */
  author?: string;
  reason?: string;
  /** Check the edits and answer as if written, but write nothing. */
  dryRun?: boolean;
}

union Edit {
  create: Create,
  set: { set: Ref; field: FieldPath; value: Value },
  unset: { unset: Ref; field: FieldPath },
  add: { add: Ref; field: FieldPath; value: Value },
  remove: { remove: Ref; field: FieldPath; value: Value },
  content: { content: Ref; blob: Blob | null },
  patch: { patch: Ref; field?: FieldPath; diff: string },
  move: { move: Ref; to: Ref; name?: Name },
  delete: { delete: Ref; subtree?: boolean },
  identify: { identify: Ref },
  copy: { copy: Ref; to: Ref; name?: Name },
  confirm: { confirm: Ref; field?: FieldPath },
}

model Create {
  /** Its home. */
  under: Ref;
  name: Name;
  type?: TypeName;
  title?: string;
  fields?: Record<Value>;
  content?: Blob;
}

/**
 * Where in a record an edit writes: a field, or a built-in part (`type`, `title`, `aliases`, `sources`, `related`,
 * `replaces`, `parent`, `declares`, `trait`, `view`, `mount`, `settings`), then, after each ".", a name within it: a
 * group's field, a map's key or a model's property. Or a trait's field, which writes the type's field its mapping
 * names. `steps`, `publish.address`, `declares.types.agreement.complete`, `declares.imports`, `settings.links`,
 * `upheap.workable.due`.
 */
scalar FieldPath extends string;

model Applied {
  /** Every record the edits changed, as it reads now, without blob bytes. */
  changed: RecordView[];
  /** Links in other records rewritten by a move. */
  rewritten: LinkFrom[];
  /** Links the change left leading nowhere: to a deleted record, or written to one not there. */
  broken: LinkFrom[];
  /** Warnings the change added; it adds no errors. */
  problems: Problem[];
}

model Refusal {
  code: string;
  message: string;
  /** The first edit involved, by its place in the list. */
  edit?: int32;
  /** For "adds_error": the errors the change would add. */
  problems?: Problem[];
}
```

**What each edit does:**

1. **`create`** adds a record under a parent. With no type named, it gets the one the place gives, as `describe`
   says, and the answer shows which type it got and what it still lacks. Its blob's extension, when left empty, is
   the media type's usual one.
2. **`set` and `unset`** write or clear what a `FieldPath` names, at any depth: a field, a built-in part, or a
   piece of one, such as one type in a node's declarations. `set` on an array replaces all its values; **`add` and
   `remove`** add or take away one, which is what two writers adding at once should use, since it never undoes the
   other's addition. `parent` takes `add` and `remove` for secondary parents; the home is changed by `move`.
3. **`content`** replaces a record's blob, or clears it with `null`. **`patch`** changes a part of a text, the blob's
   or, with `field`, a text field's: `diff` is a unified diff without its file names. Each hunk is placed by its lines,
   not its line numbers, so it still fits when something was added above; one whose lines aren't there, or are there
   twice and the number doesn't say which, is refused.
4. **`move`** gives a record a new home, a new name, or both. Every path link to it and to the records below it is
   rewritten, in stored links and in markdown text, and its old path is added to its aliases. A rename rewrites links
   by name too. Any other edit that changes what a link would find, such as a `create` of `clip.stl` beside `clip.3mf`
   or a `content` with another extension, rewrites the links the same way. Links by id are untouched, and so are links from other graphs and from unchangeable records, which
   find it by its alias. Links are rewritten for the final state, so two records may share a path between two edits
   of an `apply` and each keeps its links.
5. **`delete`** removes a record, and with `subtree` every record whose home is below it; without `subtree`, a record
   that is the home of others is refused. Records that had it as a secondary parent lose that parent. Links pointing
   at it are kept, and listed in `broken`.
6. **`identify`** gives a record an id, if it has none, so that it can be linked to by id.
7. **`copy`** puts a copy of a record and of every record whose home is below it under a new parent, from this graph
   or another. The copies get no ids, so they never clash with the originals, and no secondary parents, and no
   aliases: an alias is a path that led to the original, and on a copy it would lead to two records. Path links
   between copied records are rewritten to lead to the copies; every other link is copied as written. It is how a
   template node is reused, and one way to install an extension. The copies' `origin` is the copying `apply`'s, as for
   records it creates.
8. **`confirm`** records that a person has checked what an agent wrote, as it is: it takes the part named, or with no
   `field` every part, out of the record's `unconfirmed`, and changes nothing else. Only an `apply` `as` a person may
   confirm. An unchangeable record may be confirmed, since `origin` isn't its fields, content or declarations.

**Installing and turning on an extension** takes no operation of its own. Installing it is a `copy` of its node, or
a `create` of a `mount` record, under `.service/extensions`. Turning it on for a subtree is an `add` to the node's
`declares.imports`, with the mappings of the node's types onto its traits:

```json
[
  { "copy": { "graph": "upheap", "ref": { "path": ".service/extensions/upheap" } },
    "to": { "path": ".service/extensions" } },
  { "add": { "path": "Purchases" }, "field": "declares.imports",
    "value": { "from": { "path": ".service/extensions/upheap" },
               "maps": { "purchase": { "upheap.workable": { "fields": { "due": "deadline" } } } } } }
]
```

**There is no open transaction.** One `apply` is one transaction, and nothing stays open between calls: a
representation of plain files couldn't hold one open without locks, a call from the command line or an agent keeps
no state, and an open transaction nobody closes is a failure of its own. A caller that reads, decides and writes
passes the `revisions` it read and retries on `conflict`. A caller that builds a change over several steps keeps the
edits and applies them at the end; the core library may offer that as a builder, with `dryRun` to see the answer at
any step.

**A suggestion** is a list of edits that waits for the person's yes. It is a record like any other, in
`Inbox/Suggestions`, so it is there after a restart and on every copy of the graph, and an extension or an agent needs
no way of its own to propose something.

```tsp
interface Suggestions {
  suggest(draft: Draft): Suggestion | Refusal;
  /** Those that wait, the oldest first, each with what it would change in the graph as it is now. */
  suggestions(): Suggestion[];
  accept(id: string, basis: string): Applied | Refusal;
  reject(id: string, basis: string): Applied | Refusal;
  /** Puts other edits in its place. What the person said about it stays. */
  revise(id: string, basis: string, draft: Draft): Suggestion | Refusal;
  /** Keeps what the person says, if anything, and has whoever made it look again: its state is then "asked". */
  comment(id: string, text: string): Suggestion | Refusal;
}

model Draft {
  /** The record it is about, such as the capture it files. */
  about?: Ref;
  title?: string;
  why?: string;
  /** Whether who made it is sure of it. */
  sure?: boolean;
  edits: Edit[];
  /** "failed" is for one about a record that nothing could be suggested for, with why. */
  state?: "open" | "asked" | "failed";
}

model Suggestion {
  id: string;
  path: string;
  title: string;
  state: "open" | "asked" | "failed";
  /** The extension that made it, or the name an agent gave itself. */
  by?: string;
  made: offsetDateTime;
  sure?: boolean;
  why: string;
  about?: { path: string; title?: string; inInbox: boolean; gone: boolean; changed: boolean };
  edits: Edit[];
  /** Per edit, what is there now and what will be. */
  changes: Change[];
  comments: { at: offsetDateTime; text: string }[];
  /** Why it can't be accepted now. */
  problem?: Refusal;
  /** Changes with the suggestion and with every record it is about or would change. */
  basis: string;
}

model Change {
  /** The edit, by its place in the list. */
  edit: int32;
  kind: string;
  path?: string;
  title?: string;
  field?: FieldPath;
  before?: unknown;
  after?: unknown;
  /** What it overwrites isn't what it was when this was suggested. */
  stale: boolean;
  /** The folder it makes is there by now, so nothing is done. */
  exists: boolean;
}
```

1. **Edits that `apply` would refuse are refused by `suggest` and `revise` too.** Later the graph may change under a
   suggestion: it stays, and `problem` says why it can't be accepted.
2. **`accept` applies all its edits and takes it away,** in one `apply` as the person. **`reject` takes it away,** and
   with it the record it is about when that is in the inbox. For good, so whoever offers it asks first.
3. **`accept`, `reject` and `revise` take the `basis` they were read at,** and are a `conflict` once anything they would
   change has changed.
4. **A record in the inbox has at most one suggestion about it:** a second is `already_suggested`.
5. **`query` and `search` leave suggestions out,** unless they are asked to look in `Inbox/Suggestions`.

**Writing across graphs is never one transaction.** One `apply` writes one graph. A change that spans graphs, such
as one to a mounted record and one to a record that links to it, is two `apply` calls, and between them the two
graphs read as they are: a link to a record not yet made is reported as broken until it is.

**A representation may offer more ways to write,** such as editing a text in place: in the files representation, a
person or a tool can change a file directly, and it is read back like any edit by hand. Those ways are the
representation's own; the model's writes are the ones above, and `content` replaces a whole blob.

**What a write is refused for,** with each refusal's code:

| Code | When |
| --- | --- |
| `not_found`, `ambiguous` | A reference in an edit leads nowhere, or to several records |
| `conflict` | A record named in `revisions` has changed since |
| `adds_error` | The graph would have an error it didn't have before: two siblings with one key that clash, a child named like its parent, a cycle, a parent in another tree, an id used twice, a declaration repeated below |
| `invalid_value` | A value isn't of its field's kind, a choice isn't one of its choices, a link points at a type its field doesn't allow, or a declaration would be an `invalid_declaration` |
| `unknown_field` | The field is neither built in nor declared where the record is, a `FieldPath` names nothing in a built-in part, or it names a trait the record doesn't fulfil where it is |
| `unchangeable` | The edit changes the fields, content or declarations of an unchangeable record, or deletes it. Its parents, name and aliases may change, so it may be moved |
| `has_children` | `delete` without `subtree` on a record that is the home of others |
| `patch_failed` | A hunk of the `diff` doesn't fit the text that is there, or there is no text |
| `mounted` | The edit is on a record in a mounted subtree: that is an `apply` on the other graph |
| `writes_origin` | The edit sets or unsets `origin`, or `confirm` is in an `apply` that isn't `as` a person |

Three rules hold for every write:

1. **A write adds no error, and may leave anything else.** A record left incomplete, a record under a type its own
   type may not sit under, a link leading nowhere, written by the edit or left by it: these are reported in the
   answer, not refused. A graph that
   already has errors can still be written to, as long as the write adds none.
2. **Values are refused at the boundary, not reported later.** A person writing a file by hand may write a date
   that isn't one, and it is read and reported; a tool never writes it.
3. **Nothing derived is written,** and a representation writes each change in its canonical form.

### The whole graph

```tsp
interface Graphs {
  /**
   * Makes a graph at a place: a folder, whose files, if it holds any, become its records, or a database. Answers with
   * the report of the new graph.
   */
  init(at: string): Report | Refusal;

  /** Every problem and gap, for the whole graph or a subtree. */
  check(options?: { scope?: Ref; service?: boolean }): Report;

  /** Applies every fix that needs nobody's choice, in one `apply`. */
  heal(options?: { scope?: Ref }): Applied | Refusal;

  /** The stored graph, or a subtree of it, in the canonical form. */
  export(options?: { scope?: Ref }): Graph;

  /** Copies the whole stored graph to an empty place of another representation, or answers what blocks it. */
  convert(to: string, options?: { dryRun?: boolean }): Refusal | void;
}

model Report {
  problems: { record: RecordRef; problem: Problem }[];
  incomplete: { record: RecordRef; missing: FieldName[] }[];
}

model Fix {
  description: string;
  edits: Edit[];
  /** Applied by `heal` without asking; otherwise only offered. */
  safe: boolean;
}
```

1. **A problem may carry fixes.** A fix is safe when only one reading is possible: a path link to a record that
   moved, found again by its id or by its name being the only one of that key, is rewritten. A fix that needs a
   choice, such as which of two records a link meant, or the declared type a record that lost its own most likely
   has, is offered and applied only when a person or an agent picks it.
2. **`convert` settles first, then loses nothing.** Each representation says what it can't hold as it stands, such
   as two siblings whose names a file system takes as one file. `convert` first looks for those records; if it finds
   any, it writes nothing and refuses with `not_convertible`, a problem for each record, coded by the target
   representation (`files.case_clash`), each with the fixes offered, as `dryRun` answers without writing. A person or
   an agent applies the fixes they choose to the source and converts again. A conversion that writes is whole: the
   exports of the two graphs are equal, values compared with their kinds. That is the test every representation
   passes. The aim is that nearly every record, 99% of a real graph, converts with nothing to settle; a
   representation whose limits block more is narrowed instead.

### What the operations cost

Every representation meets the same costs, once it is open, so that a tool or an extension can rely on them without
knowing where the graph is kept. In the table, n is the number of records in the graph, d a record's depth, k the
children of one parent, s the records of a subtree, and l the links pointing into the records an edit touches.

| Operation | At most |
| --- | --- |
| `resolve` by path | O(d) |
| `resolve` by id, name or alias | O(1) |
| `get` | O(d), plus the record's own links and those pointing at it |
| `content` | The blob's size |
| `tree` | O(s), to the depth asked |
| `describe` | O(d) |
| `query` | O(n) records scanned; O(s) with `from`; `text` through an index, never by reading every blob |
| `search` | O(n) records' names, titles, aliases and fields; text through an index; by meaning, embedding the question once and a nearest-neighbour lookup in the vector index |
| `apply` of `create`, `set`, `unset`, `add`, `remove`, `content`, `identify` | O(k + d) an edit |
| `apply` of `move`, `delete` and a rename | O(k + d) an edit, plus O(l) to rewrite or list the links pointing in |
| `apply` of `copy` | O(s) of the subtree copied |
| `apply` changing a declaration or an import | O(s) of the subtree under the node |
| `changes` | O(what changed since the cursor) |
| `check`, `heal`, `export`, `convert` | O(n), and the bytes of the blobs for `export` and `convert` |
| Opening a graph | O(n), once a process; after that, O(what changed) to catch up |

1. **Lookups go through derived indexes,** never a scan: records by id, by name and by alias; children by key; and
   links in both directions, the links read from text included, so that a record's inverses and the links a move
   rewrites are found without reading the graph.
2. **The check at the end of an `apply` looks only at what the edits can affect,** and answers as a check of the
   whole graph would. A new or renamed record is checked against its siblings' keys and its parents' keys; a new id
   against the ids; a new parent by walking up for a cycle or another tree; a changed declaration or import by the
   declarations above the node and the records below it. Tests compare it with the whole check on random edits.
3. **Text is searched through an index** of markdown and other `text/*` blobs, and for `search` of the documents a
   tool can read. The index narrows the blobs to read; the match is decided as "The query language" says, so an
   index's tokenizer never changes an answer.
4. **Meaning is searched through a vector index,** where the tool is configured with an embedding model: one vector
   for each record's title, aliases and text fields, and one for each passage of its text blob, long texts split at
   headings and paragraphs. Which model embeds is the tool's setting, not the graph's, since the index is never
   shared: two clones may embed with two models, and their rankings by meaning differ. Changing the model rebuilds
   the index. Without a model there is no vector index, and nothing else changes.
5. **A derived index is never a second truth.** It is rebuilt from the stored graph at any time, a stale one is
   detected and caught up rather than trusted, and none of it is exported.

## The query language

One language, for the `query` operation and for views: text, which people type on a command line, agents write, and
a view stores. The core library parses it into a tree of its own; the tree isn't part of the model. A query answers
with records, the same `RecordView`s that `get` gives, and nothing else: no chosen columns, no groups, no counts. A
view lists records, and an extension that needs more computes it from them.

```
from Books/Meyer-1570 where type = note and quotes -> (section ~ "Sword › 2")
where owned_by = Teams/Media
where type = agreement and missing signed
where type = decision and not replaced_by is set
where origin.unconfirmed is set and under Purchases
from Purchases where children -> (type = agreement and missing signed) order by title
where is upheap.workable and upheap.workable.due < today + 7d order by upheap.workable.due
where declares.imports.from = .service/extensions/upheap
where problem broken_link
```

### Grammar

```ebnf
query     = [ "from" ref { "," ref } ] [ "where" condition ]
            [ "order" "by" order { "," order } ] [ "limit" integer ] ;
condition = term { "or" term } ;
term      = factor { "and" factor } ;
factor    = "not" factor | "(" condition ")" | test ;
test      = field op value              (* a field compared with a value *)
          | field "is" "set"            (* the field has a value *)
          | "missing" [ field ]         (* the field is unset; alone, the record is incomplete *)
          | field "->" "(" condition ")"  (* some record the field links to matches *)
          | "under" ref                 (* the record is below this one, through any parent *)
          | "is" name                   (* the record fulfils this trait where it is *)
          | "problem" [ name ]          (* the record has a problem: any, an "error", a "warning", or one code *)
          | "text" string ;             (* its text holds every word *)
op        = "=" | "!=" | "<" | "<=" | ">" | ">=" | "~" ;
field     = name { "." name } ;
order     = field [ "asc" | "desc" ] ;
value     = string | number | date | datetime | "true" | "false" | time | ref | name ;
time      = ( "today" | "now" ) [ ( "+" | "-" ) integer ( "d" | "w" | "mo" | "y" ) ] ;
ref       = path | "id:" id | name ":" path ;   (* a path, an id, or a path in another graph *)
string    = '"' { character } '"' ;
```

A `name` or a `path` is written bare, or quoted when it holds a space, a quote or a parenthesis. In a string, `\"` is
a quote and `\\` a backslash; any other backslash is itself. Keywords are lower case; a field whose name is a keyword
is written in backticks, `` `order` ``.

### What a query sees

1. **Fields are compared by key,** as names are: `owned_by` finds `owned by`. A `field` is a `FieldPath`: a field, a
   group's field (`publish.address`), a built-in part, or a trait's field through the type's mapping
   (`upheap.workable.due`).
2. **Built-in parts are fields like the rest:** `name`, `path`, `title`, `type` (the resolved one), `id`, `aliases`,
   `parent`, `children`, `related`, `replaces`, `replaced_by`, `origin.by`, `origin.unconfirmed`, `sources`
   (`sources.kind = repo`), and for a blob `media` and `extension`. `name` and `path` compare by key. `not
   replaced_by is set` is every current record; `origin.unconfirmed = parties` every record whose parties an agent
   wrote and no person has confirmed.
3. **A node's declarations are a built-in part too,** `declares`, read into as a `FieldPath` reads into it:
   `declares is set` finds every node that declares something, `declares.types.agreement is set` where a type is
   declared, and `declares.imports.from = .service/extensions/upheap` where an extension is turned on; a list in
   them, such as `imports`, is compared as a `many` field is. It is what the node stores, not what holds there from
   above, which `describe` answers.
4. **Derived values are there to ask about:** a link field holds its stored links, the links that apply to the record
   from above, and for `related` the links read from its text; an inverse is a field by its name, `quoted_in`.
5. **A value is read in the kind of the field it is compared with.** `signed < 2026-01-01` compares dates;
   `owned_by = Teams/Media` reads `Teams/Media` as a reference and compares records; `type = agreement` compares type
   names. A record whose field is of another kind, or holds a value that isn't valid, doesn't match. A date compared
   with a datetime field is that day's start in the caller's zone. A field no declaration holds is compared in the
   kind it was read as, so a graph without declarations can still be queried.
6. **A comparison on a `many` field holds when any value matches:** `pages = "I.2r.1"`. `->` likewise holds when any
   linked record matches.
7. **`~` holds when a text contains another,** ignoring case: `title ~ "onset"`.
8. **`missing` and `is set` are opposites,** except that an invalid value is missing and isn't set.
9. **`text` searches content,** of markdown and other `text/*` blobs: every word must appear, ignoring case. A word
   is a run of letters, marks and numbers, and matches whole: `quic` doesn't find `quick`, which `~` does. A
   query never matches by meaning, so its answer is the same on every copy; the `search` operation ranks its
   answers, by words or by meaning.
10. **`today` and `now`** are read when the query runs, in the caller's time zone; `mo` and `y` move by calendar
    months and years.

### What a query covers

1. **The graph and its mounts.** A query across graphs is a query over a graph that mounts them. Trait conditions
   (`is upheap.workable`) are what make such a query mean the same thing in every graph.
2. **`from`** limits it to the subtrees of the records named, each record left out itself; without it, the whole
   graph. The service tree is left out unless named in `from`, or unless the caller asks for it.
3. **Order** is by the fields named, then by path. A record without a value sorts last, in either direction.
4. **A query that doesn't parse, or names a reference that leads nowhere in `from` or `under`,** is refused as
   `invalid_query`, saying where. A field that no record has is no error: it matches nothing, as fields are declared
   where they are used.

## Problems

Every problem has a stable code, a level and a reading that keeps going: what a tool reads while the problem
stands. An **error** makes the graph ambiguous; a **warning** is anything else worth reporting. A missing field
isn't a problem at all: it is in the record's `missing`.

A fix is **safe** when only one reading is possible, and `heal` applies it; it is **offered** when it needs a
person's or an agent's choice. A representation adds codes of its own, prefixed with its name, such as
`files.metadata_twice` for a record with metadata in two places.

**Errors:**

| Code | When | Read as | Fix |
| --- | --- | --- | --- |
| `duplicate_key` | Two children of one parent have one key, and aren't files that differ in their extension | Each is found by its id or its name as written; a link by key to them is ambiguous | Offered: rename one |
| `invalid_name` | A name breaks the limits for names (see "Names, keys and paths", rule 2) | The record is found by its id; its path uses the name as written | Offered: rename |
| `named_like_parent` | A record's key is the key of one of its parents | It is found by its id or its name as written | Offered: rename it |
| `duplicate_id` | Two records have one id | A link by that id is ambiguous; each is found by its path | Offered: give one a new id |
| `parent_outside_tree` | A secondary parent is in another tree | That parent is ignored | Offered: remove it |
| `parent_cycle` | Following parents leads back to the record | The secondary parent that closes the cycle is ignored | Offered: remove it |
| `redeclared` | A type or field name is declared below a node that already declares it | Below, the name means nothing: a record of that type reads as its generic type, a field of that name is kept as unknown | Offered: rename one |
| `conflicting_declarations` | Two paths to one record find different declarations of one name | As for `redeclared`, for that record | Offered: remove a parent, or rename |
| `reimported` | A node is imported again below a node that already imports it | The lower import is ignored, its mappings too | Offered: remove it |
| `import_clash` | Two imports on one path bring in nodes with one key | The lower import is ignored | Offered: remove one |

**Warnings:**

| Code | When | Read as | Fix |
| --- | --- | --- | --- |
| `unknown_type` | A stored type is declared nowhere above the record | Its generic type | Offered: the nearest declared type of that name, or of the type its siblings have |
| `unknown_field` | A field is neither built in nor declared where the record is | Kept as written, in the kind it was read as; matched by no declared field | Offered: a declared field of a near name |
| `invalid_value` | A value isn't of its field's kind, or a choice isn't one of its choices | Kept as written; the field reads as unset | None |
| `misplaced` | A record's type may not sit under its parent's type | Its type, as found | None |
| `unexpected_content` | A record holds a blob though its type says `none`, or a blob of a media type its type doesn't accept | As it is | None |
| `broken_link` | A link leads nowhere | Kept as written; it leads nowhere | Safe when the record it meant is found by its id or by the only record of its key; offered otherwise |
| `ambiguous_link` | A link by name or path leads to several records | Kept as written; it leads to none of them | Offered: each of them |
| `wrong_link_target` | A link leads to a type its field doesn't allow | A link like any other | None |
| `unknown_graph` | A link names a graph the settings don't list | Kept; it leads nowhere | None |
| `unknown_source_kind` | A source's kind is declared nowhere above | A source like any other | None |
| `broken_import` | An import leads nowhere, or to a node that declares nothing | Ignored | As for `broken_link` |
| `stale_mapping` | A mapping was written for a lower version of its trait than the trait has now | The mapping applies as written | Offered: set its version to the trait's, once checked |
| `broken_mapping` | A mapping names a type that doesn't hold there, a trait the node doesn't have, or a field the type lacks | That mapping is ignored | None |
| `unreachable_mount` | A mounted graph can't be read | The mount has no children | None |
| `invalid_declaration` | A declaration names a type or field that means nothing there, or gives an option its field's kind doesn't take (see "Declarations", rule 5) | That part of the declaration is ignored | Offered: a declared name near it |
| `replacement_cycle` | Following `replaces` leads back to the record | Every record in the cycle is current | Offered: remove one of the links |
| `changed_unchangeable` | An unchangeable record's fields, content or declarations changed since it was first written, where the representation keeps history | As it is now | None |

## Open

- **Two field keys left out for now:** `moves`, the allowed moves between a choice's values, and `was`, a field's
  old names. Each comes into the model only if converting the Meyer notes, the knowledge graph or an Upheap heap
  needs it.
