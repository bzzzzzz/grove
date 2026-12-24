# Typed graph

A format for structured information that people and agents read and write alike. Every thing is a record with a
type, a place in a tree and named links to other records, and each part of the graph declares the structure it
follows: as rigid as its owner makes it, so whoever adds to it, a person or an agent, knows where a thing goes and
what it must say, and as varied as the things it documents, since each subtree declares its own. A graph is stored as
a folder of plain files under version control or as a database, and moves between the two: nearly all of it as it
is, the rest once a person settles what only one of the two can hold. This project defines the format for both and
builds the first core tools on it, to use it in practice and polish the specification. Apps for particular kinds
of work, such as a workbench view, a site publisher or an agent that files documents, build on top as extensions. It
generalises the [knowledge graph](https://github.com/bzzzzzz/engineering-kit/blob/main/engineering/knowledge-graph.md)
layout of the engineering knowledge base, a tree of markdown indexes with tables.

## Background

**Information is now worked on by people and agents together.** An agent reads, files, fills in and acts on
information as fast as it's handed over, but it can only find what it has a pointer to and a tool to reach, unless
the thing is general knowledge, and only at a cost: every search through unorganised material spends its context and
its owner's money, and is done again in the next session. A person needs the same, more slowly. The structure of the
information, what kinds of things there are, what each must say, how they connect and where the things kept
elsewhere are, is what both of them follow.

**Today such information is kept one of two ways.** In an app with a schema of its own, such as a database, an issue
tracker, a CRM or Notion, the structure is enforced, but the app fixes which shapes it can hold, keeps the data in a
store of its own, and meets other apps only through integrations. In folders of documents, such as a wiki, a notes
vault or a repository's docs, anything can be kept, versioned and moved, but the structure is a convention: written
in prose, kept by hand, and checked by nobody.

**The things documented differ widely, and they meet.** A map of engineering systems is divided into domains, areas,
products and assets, owned by teams, and mostly points at repositories and runbooks kept elsewhere. A reference
archive keeps the text of a historical book as hundreds of passages, each with its page labels and a source, and
notes that quote them; there the passage file is the only copy. A record of purchases keeps signed contracts as PDFs.
A work tracker keeps tasks with steps, questions and documents whose published versions never change. Each needs a
different structure, and they connect: a task touches a system, a note quotes a passage, a purchase names a person.

**Three such graphs exist, built by hand.** The [knowledge graph
layout](https://github.com/bzzzzzz/engineering-kit/blob/main/engineering/knowledge-graph.md) keeps an engineering
map as directories, each with a `README.md` index whose tables list its aliases, relations to other nodes (written
on both ends), sources, children and documents, plus a hand-kept glossary. A vault in Obsidian, a markdown
note-taking app, keeps Joachim Meyer's 1570 book as 516 passage files with their metadata as bullet lines, a
hand-written index of all 516, and 36 notes that quote passages by linking to their files. Upheap, a ranked todo list
for people and agents, keeps heaps of tasks, notes and reminders in a relational database, with its ranking,
scheduling and agent workers on top. Each grew its own conventions for the same things.

## The problem

Structure that isn't declared can't be followed, checked or queried. A person or an agent adding to one of these
graphs works out from the neighbours where a thing goes and what it should say, and nothing tells them when they got
it wrong. A question such as "every note that quotes a passage of Book I, chapter 2" needs someone to open the notes
and read their links. Lists that repeat what other files say, such as the passage index, a node's children table,
the glossary and the reverse side of each relation, are kept by hand, drift, and are where two people editing at once
collide: two notes added on two machines each add a row at the end of the same table, and the merge conflicts though
the notes don't touch.

Structures that should meet can't. The work tracker points at where the knowledge is, but the knowledge can't say
which work touches it, and the tracker's items can't be versioned or merged with the files they are about. And every
tool, whether a viewer, a search, a publisher or an agent that files things, is built again for each convention or
each app, because there is no shared format to build it on.

## The goal and the scope

The long-term goal is one format for structured information of any kind, that people and agents read and write
alike: rigid where its owner declares structure, free where they don't, and the same whether kept as files or in a
database. On it, tools are built once: to open, search, share and add to a graph, and to declare new structure. Then
extensions for particular kinds of work, such as a workbench view that lays documents out for sketching, a generator
that publishes a tree as static pages, an assistant that files a new document where it belongs and fills its fields,
or an agent that uses a workbench to do the work itself.

This project defines the format and builds the first core tools, to try the format on real graphs and polish the
specification from what they show.

The person comes first. Agents will make most of the reads and writes, but their work is worth something only to a
person or a business, and a graph that is hard for a person to add to and read ends up as a mess that agents write
and nobody checks. Where the two pull apart, the format is shaped for the person, and agents write through tools that
keep the graph tidy. The base is one person and one folder: no server, no ids, no authors, no settings. Everything
for several people, such as authored changes, sharing and linking graphs, is an optional layer on top, and every
rule has to hold without it.

**In scope:**

- The model: records, types and where they are declared, fields and their kinds, links and their inverses, the tree,
  content (text and files), names and identity, what is stored and what is derived, validation, what queries can
  ask, links between graphs, the service tree for settings and extensions, imports and the traits that let types
  meet across graphs, optional authored changes, and how extensions keep their data on records.
- The files representation, in [files-design.md](files-design.md), and the database representation, in
  [db-design.md](db-design.md), with what each must guarantee.
- The core tools: reading a graph and deriving everything, with its problems reported; query and search; writing,
  that is adding records, setting fields and moving records with their links rewritten, in the canonical form; and
  converting a graph between files and a database. People use them from a command line, agents through an MCP
  server over the same operations.

**Out of scope for now:**

- Extensions, such as a workbench, a publisher, an assistant that files documents, or agent workers. They come once
  the core tools have been used on real graphs; the model keeps room for them now.
- Running Upheap on the model, after both representations exist. Upheap's data (heaps, items, steps, questions,
  documents, comments) maps onto records; its ranking, scheduling, agent workers, reports and accounts stay in Upheap
  and read the model.

**Out of scope for the project:** permissions and accounts, which each app enforces; the history of every change,
which the representation keeps (git, or the database's own) and the format doesn't read.

## Why now

Agents can now do much of the work of filing, filling in and acting on information, and what limits them is what
they can find: today they rediscover the structure from conventions and search for what's kept elsewhere, in every
fresh session, slowly, at a cost and with mistakes. Information organised by declared structure, with its external
references sorted by what they open, is what makes that discovery cheap, and is why this format exists. The
three graphs above have already grown three sets of conventions for the same things, and settling one format before
more graphs are built avoids converting each of them later. It is also what Upheap's data needs to be kept beside
the knowledge it is about, instead of in a database of its own.

## What it gives

- **For a person adding to a graph:** dropping a file into a folder, such as a signed contract as a PDF, is enough
  to add a record. Its type, fields and links can be filled in later, by the person, an agent or not at all.
- **For an owner shaping a graph:** a new kind of thing, or the layers of a whole tree, is declared once on the node
  where it is used, without code, and every tool follows it from then on.
- **For anyone asking the graph:** "Which notes quote this passage?", "What does this team own?", "Which tasks touch
  this system?" are answered by a query, and a record shows what links to it without anyone writing the other end.
- **For people and agents editing at once:** adding different records never collides, and lists nobody has to keep
  can't conflict.
- **For a person checking agents' work:** what an agent wrote and no person has confirmed is listed on each record
  and found by a query, and a record replaced by a newer one says so and drops out of search.
- **For an agent:** a name, an alias, a path or an id leads to one record in one lookup; its type says what fields
  to read and what links to follow, and the declarations above a place say what may go there.
- **For an extension author:** one model to read and write, the same whether the graph is files or a database; a
  trait declared once that any graph's types can map onto; and room for the extension's own data on records.

It is not a note-taking app, a task manager or a database engine: it is the format they can share, and the core
tools that work with it.

It is an agent's memory too, of a particular kind: for what matters over months and years and has to stay
factually correct, such as what a system is, who owns it, what was decided and what a contract says. It is not an
agent's session or short-term memory, the kind that records every session, extracts facts from it and recalls them
by relevance. Those systems decay what isn't used, keep every past version to search, detect facts that contradict
each other and build a profile of the user, all by machinery that runs whether or not anyone decided, which suits
memory that may be approximate and may fade. Here a fact is kept because someone decided or observed it, as the
present, until someone changes or replaces it: a relevance score that fades is computed, not stored; the past is
git's or the database's; a fact pulled from a session is a record an agent proposes, like any other write, and
checked against the declared structure. Session memory can be built as an extension that files what lasts into the
graph, and none of its machinery is in the core. What the core does take from those systems is what keeps long-term
memory trustworthy when agents write most of it: search by meaning, a record of whether a person or an agent wrote a
value and whether a person has checked it, a built-in way to say one record replaces another, and an MCP server for
agents to reach it.

**How we'll know it worked:**

1. Different cases, one format: the notes on Meyer's book, an engineering graph in the knowledge graph layout and one Upheap
   heap convert to the format and back with nothing lost, and none of them needs a change to the model of its own.
2. Hand-kept lists disappear: after conversion no file repeats what other records say (today: the passage index,
   every `Children` and `Documents` table, every reverse relation, the glossary).
3. Agents follow the structure: given a graph and a new document, an agent places it where the declarations say and
   fills its type's fields. The share it gets right is measured when the core tools exist.
4. A new domain without a new model: someone other than the format's authors models a domain it wasn't designed
   for, such as invoices with their lines, using only declarations.

## How it's built

The model is a written specification with a way to declare types, independent of storage:
[model-spec.md](model-spec.md) defines it exactly, as data and operations. Two representations hold
it: a folder of plain files, for graphs kept in git and edited by hand, and a database, for apps that need
transactions and many concurrent writers. File metadata is written in TOML, for its explicit types and dates; that
belongs to the file representation and doesn't touch the model. The core tools share one library that reads and
writes either representation; the command line and the MCP server for agents are thin layers over it, and
extensions use the same library or the same operations. The language is chosen when the tools are started.

**Converting between the two** is meant to be plain for nearly all of a graph: the target is 99% of records written
as they are, with nothing to decide. The rest are records the target can't hold as they stand, such as two siblings
whose names differ only in case, which most file systems keep as one file, or a file's metadata written in both its
places. A conversion names them first, each with the fixes offered, and writes nothing until a person or an agent has
settled them; then everything converts and reads back the same. Holding out for no exceptions at all would bend both
representations around cases a person fixes in a minute.

**Search finds words and meaning.** It matches words through a full-text index, and, where an embedding model is
configured, meaning through a vector index, so an agent asking in its own words finds a record written in others.
Both indexes are derived and rebuilt from the records; the core reads and writes a graph without any model, and a
query matches words only, so its answer never depends on one.

**Departures from the knowledge graph layout.** The layout writes relations on both ends, keeps `Children`, `Documents`
and the glossary by hand, has one fixed set of layers, and lets a node only point elsewhere. This format stores each
relation once and derives its inverse, derives every list that other records determine, lets each subtree declare its
own types and layers, lets a record hold content of its own, and names a folder's index file after the folder instead of
always `README.md`. The layout's rules for what an index says (a short definition, enough context to choose the next
link) remain rules for writers; the model doesn't enforce them.

**What it builds on:** nothing it depends on. It borrows from mdbase, a 2026 specification for typed collections of
markdown files (types kept as files in the collection, validation that reports rather than refuses, links with a
target type), from Backstage's software catalogue (relations with named inverses), and from Basic Memory (files as
the truth, a database index rebuilt from them). Whether the core tools can share any of their tooling is checked
when they are built.

## Concepts

- **Graph.** A set of trees that intertwine: one root, the trees that grow from it, and the links that cross between
  them. Its id is its root's id, so other graphs can link into it.
- **Root.** The graph's own record, the only one with no parent. Its declarations, if any, are the graph-wide ones.
- **Tree.** A child of the root and everything below it: one way of dividing what the graph covers, such as systems,
  teams, books or purchases. Its top is a node like any other; only its place makes it a tree.
- **Service tree.** The tree named `.service`, which holds the graph's settings and its extensions as records like
  any other. It is hidden unless a reader asks for it, and a graph needs none.
- **Parent.** A link from a record to a record it sits under. A record may have several, all in one tree; the first
  is its home, where it is stored.
- **Index text.** A node's own text, describing it, beside its children.
- **Record.** The unit of the model: a node of the tree, a document, a task, a comment, a person. At its least, a
  name in a place: a folder, or a file dropped into one.
- **Container and blob.** A record's two shapes. A container holds no content, whether it has children or only
  fields and links. A blob holds content: bytes, with a media type that says how they are read, and an extension.
  Shape follows from content only, so a task with text and documents under it is a blob with children.
- **Name and path.** A record's name among its siblings, and the names from the root down to it, such as
  `Books/Meyer-1570/Wiktenauer Version/0034_I.1v.4+I.2r.1`. A name never holds a format: a blob's extension is kept
  beside it. A record with several parents has a path through each; the one through its home is the one it's shown by.
  In the files representation the home path is the file or folder's path on disk, without the extension, unless only the
  extension tells it from a file beside it, as with `data.csv` and `data.json` or `data.csv.gz`: then each path keeps
  its own.
- **Key.** The form a name is compared in: the name case-folded, with every character that isn't a letter, a mark or a
  digit replaced by `_`. Siblings' keys are unique, but for files that differ in their extension, and links match
  names by key, so `Sofa from Ikea` and `sofa-from-ikea` are one name.
- **Id.** An optional identity that never changes, for records that need links to survive any move.
- **Complete.** A record is complete when it has everything its type asks for. An incomplete record is still a
  record: what it lacks is reported, so it can be filled in later.
- **Node and document.** Roles, not kinds. A record with children is a node; a record with content is a document; a
  record can be both, such as a task with documents under it, or neither, such as a person with only fields and
  links.
- **Index and source of truth.** Also roles. A record is an index where it points out of the graph through sources,
  and a source of truth where it holds content, or has children that do. A purchase with its signed agreement is a
  source of truth only; an art project with its own works and links to the works that inspired it is both.
- **Type.** What a kind of record has: its fields, what content it holds, which fields a complete one has, and how
  its children are ordered. Declared on a node, and used by the node and the records below it.
- **Declarations.** What a node sets for itself and the records below it: types, link fields usable by any record
  there, rules that pick a type for a record that doesn't name one, source kinds, and imports. The nearest
  declaration above a record wins. A node with none uses its parents'; the root's are the graph-wide ones, and may
  be empty. Together, a graph's declarations are its structure.
- **Field.** A named value on a record, of a kind its type declares.
- **Link and relation.** A link is a field whose value is another record. A relation is a link whose type names an
  inverse, such as `owns` and `owned by`: stored on one end, read from both.
- **Source.** A link out of the graph: a URL or a command, a tag from a fixed set, declared above it, for what it
  opens, what is there and when to go.
- **Content.** A blob's bytes, of any format: markdown text, a PDF, an image. Its media type says how it is read;
  markdown's links are read as links, and text is searched.
- **Derived.** Anything computed from stored records, such as inverses, children lists and the glossary. Never
  stored as the truth.
- **Representation.** A way of storing a graph: files or a database.
- **View.** A record holding a saved query.
- **Import.** A node's use of the declarations of another node, such as an extension's in the service tree: what
  they declare holds below the importing node, under the imported node's name, and the import says which of the
  owner's types fulfil the traits found there.
- **Trait.** A small shared contract, the fields some consumer needs and what they mean, kept as a record of the
  built-in type `trait` under a node that others import. An import maps the owner's field names onto the trait's.
- **Change.** An optional transaction: a set of edits made together, with an author and a reason.
- **Origin.** Whether a person or an agent wrote a record, and which of what an agent wrote no person has confirmed
  yet. Recorded by the tools when a writer says who it is; a graph written by hand has none.
- **Replaces.** A built-in relation from a record to the records it supersedes, read from the other end as
  `replaced by`. A record replaced by another is no longer current.
- **Core tools.** The tools this project builds: read and check, query and search, write and move, convert.
- **Extension.** An app built on the format for a particular kind of work, such as a workbench, a publisher or an
  agent that files documents, installed as a node of the service tree that declares its types, fields and traits. A
  workspace, a node that gathers what a task needs, is a type an owner declares; a
  workbench extension is one way to show it.

## The core data model

This is the part everything else builds on: both representations, the core tools, every converted graph and every
extension. A change to it after those exist means changing each of them, so it is agreed now; the rest of the
model's detail, such as the exact validation checks and the query language, follows in the design.

**A graph is a set of trees that intertwine.** Every record sits in exactly one tree, and the other trees reach it
through links. Within its tree a record may have several parents, such as a paper under three topics: a parent is a
link like any other, of the built-in `parent` field, and the only constraints on it are that every parent is in the
same tree and that following parents never leads back to the record. The first parent is the record's home, where a
representation stores it and the path it's shown by; the others are equal in every other way. The trees divide the
same world different ways, such as systems by what contains them and teams by organisation, and the links between
them, such as a team owning a system, are what make them one graph. A tree needs no type of its own: whatever it
should mean, it declares on its top node, like any node. A mount brings a tree of another graph in, as a branch of
one of this graph's trees.

**A record needs only a place and a name.** Everything else is optional and can be added later, and each optional
part has a default or is derived when it's missing. In the files representation, adding a record is creating a file
or a folder; no metadata is ever required to be written by hand ([files-design.md](files-design.md) says where it is
written when it is).

| Part | Needed | When it's missing |
| --- | --- | --- |
| `parent` | Yes, one or more in one tree, except the root | — |
| `name` | Yes, its key unique among the children of each parent | — |
| content | No | The record holds only fields |
| `type` | No | The nearest declared rules choose one, else a generic type by shape |
| `title` | No | The name |
| `id` | No | The record is found by its path or name; a tool adds an id when needed |
| `aliases` | No | None |
| `sources` | No | None |
| `related` | No | Links in the text are read as related links |
| `replaces` | No | It replaces nothing |
| `origin` | No | Not recorded: who wrote it is unknown |
| the type's fields | No | Reported as incomplete, with what's missing |

**A name is free text; its key is what's compared.** A name is any Unicode text that every common file system can
hold: it doesn't start with a dot or end with a dot or a space, and it holds no `/`, `\`, `:` or the like, and no
control characters. It never holds a format: a blob's extension is a part of its own, so the PDF dropped in as
`contract.pdf` is named `contract`, with the extension `pdf`. Its key is the name folded by Unicode's `NFKC_Casefold`,
with every character other than a letter, a mark or a digit replaced by `_`, one for one. Siblings' keys are unique,
and a link by path or by name matches keys, so `sofa-from-ikea` finds `Sofa from Ikea`, and two folders of those names
under one parent are reported as one name; `C++` and `C#` don't clash. Files are the exception: `poster.psd` and the
`poster.png` exported from it are two records named `poster`, told apart by the extension, which their paths then
keep. A record's key differs from its parent's, since a folder's own text is the file named like the folder. The
limits keep any graph writable as files with no escaping.

**The graph-wide part is small and generic.** It is the built-in fields above, `replaces` and `origin` among them, the
field kinds, two generic types given by shape (a `container` for a record without content, a `blob` for one with it),
and four built-in types: `view`, a saved query; `mount`, a record that plugs in part of another graph; `trait`, a shared
contract; and `settings`, the graph's settings. A graph with nothing declared is still a whole graph: containers and
blobs, found by path and name, linked by the links in their text.

**Settings and extensions live in the service tree.** The root's child `.service` is a tree like any other, of
records a reader sees only when they ask for it. It holds the graph's settings, such as the other graphs it links to,
as one `settings` record, and each extension as a node under `.service/extensions`, holding the extension's
declarations, its traits and its configuration. A trait or a set of declarations shared by no extension, such as an
organisation's standard, sits in the service tree the same way. An extension published in another graph can be
installed by copying its node or by mounting it there. A graph with no service tree has the default settings and no
extensions.

**Customisation is declared on the node that needs it.** A node declares the types, link fields and rules its
subtree uses, and they hold for the node itself and every record below it, down to where a lower node declares its
own. A purchases folder declares what a purchase and an agreement are; a book's folder declares passages and the
notes that quote them; the top heap of a project declares what a task is. A type or a link field used in several
places is declared on the nearest node that contains them all, as a thing shared by several parents is placed in the
knowledge graph layout. A link field can be declared on its own, for any record below, such as `inspired by` across
all art projects, or as one of a type's fields.

**A name means one thing on any path from the root.** A record's type is looked up by name from the record upwards,
along every path through its parents, and rules match any of the record's paths. Two separate subtrees can each declare
a `note` that means different things, but a node can't declare a name that a node above it already declares: that is
reported as an error, so a reader never has to check which of two meanings applies. The same holds for a record with
several parents: if two of its paths find different declarations of one name, that is reported too. Names brought in by
an import carry the imported node's key, such as `workbench.board`, so they never clash with the owner's. A record with
no type named gets one from the nearest rules, which match names and media types, such as a PDF under a purchase being
an agreement, or from what a parent's type says its children are; where none applies, it gets its generic type. A record
moved out of the subtree that declares its type keeps the name, which then means what it means at the new place, or
nothing: a type found nowhere above is reported, and the record reads as its generic type until it is fixed.

**Layers come from types.** A tree in the knowledge graph layout is divided into layers, such as a domain's areas,
subareas, products, subsystems and assets. Declared once at the tree's top, the types say it: each type names the
type its children are by default, for containers and for blobs separately, and the types it may sit under. A
product's folders are subsystems without any product saying so, a design note in a product's folder stays a blob,
and an optional layer, such as a subarea, is one that no type names as its children's default but that may sit
between two others: a folder takes it by naming it.

**Required fields make a record incomplete, not invalid.** A type says which fields a complete record has. A record
missing them is read, shown and linked like any other, and its gaps are derived: "every agreement without a signing
date" is a query, and a person or an agent fills them in when it's worth it. Only what makes the graph ambiguous is an
error: two children of one parent with one key that no extension tells apart, a parent outside the record's tree,
parents that lead back to the record, two records with one id, a type or link field declared again below a node that
already declares it, or declared differently on two paths to one record, and a node imported again below a node that
already imports it.

**Links name a record by path, by name or by id.** A path link is what a person writes, such as a markdown link to a
file; it breaks when its target moves, unless the move is made by a tool, which rewrites the links that point there and
keeps the old path among the target's aliases. An id link survives any move, including one made by hand. A record gets
an id when something needs that: a tool adds one when it links to the record by id. A database keeps rows by keys of its
own, which are never ids and never leave it, so a graph converts between the two unchanged. A link by name, such as a
wikilink in a note, leads to the one record of that name in the graph; a name that several records share is reported as
ambiguous, and the link is kept. A link that no longer resolves is kept and reported, and an app may suggest the record
it most likely meant, such as one with the same name elsewhere.

**What a type says.** A type declares its fields; its content (a blob, and of which media types, or none; left out,
either); the types it may sit under; the type its children are by default, for containers and for blobs, by media
type; how its children are ordered
(by a field, or by name); which fields a complete record has; and whether its records are unchangeable once written,
as Upheap's document versions and comments are. Field kinds are text, number, boolean, date, datetime, choice, url,
link, source, and a group of named fields, such as a task's step with a title, a context and a done flag. Nodes,
documents, tasks, people and workspaces are all declared by owners, where they are used. Whether an unchangeable
record has changed can only be checked where the representation keeps history: git for the files, the database's own
for a database; without it, the promise is the writers'.

**A field that holds many values is an unordered set** unless its type declares it ordered, so additions made on two
copies at once combine instead of conflicting. A passage's page labels are ordered; a note's quoted passages are not.

**A relation is stored once.** A link field that names an inverse is written on one record and read from both. Each
link may carry a note, what it means here, shown from both ends. A link field may apply below: a team that owns an
area owns every product in it, and a link of the same field that points at a record below directly replaces what
comes from above, for that record and the records under it.

**Stored and derived.** A record stores what someone decided or observed, never what is computed from other values,
such as a rank, and nothing that changes on every write, such as an "updated at" time. Inverses, children lists,
paths, the glossary, types chosen by rules, titles taken from names, relations that apply from above, what's
incomplete, and search are derived, and any app can throw away what it derived and rebuild it from the stored records
alone.

**The graph works while it's broken.** People will move files by hand, misspell a type and paste in a folder from
somewhere else, and the graph has to keep working through it. Problems and gaps are reported against the record, and
no record is hidden for what's wrong with it. A field that is neither built in nor declared is kept, never dropped,
and reported. Every error has a reading that keeps going: of two siblings with one name, each is still found by its
id or its full path; of two meanings for one type name, the record reads as its generic type. Every tool works on a
broken graph, and the tools heal what they can tell how to heal: a link to a moved file is found again by its id or
its name and rewritten, a record that lost its declared type gets the nearest one suggested. What needs a person's
choice is offered, not done. An app may refuse to write a change that adds an error, and never refuses to read.

**The graph holds the present.** The model has no built-in history: the past is the representation's own, git or
the database's. A past someone still needs is kept as ordinary records and fields. A record that supersedes others
says so with the built-in `replaces`, stored on the new record, so writing a replacement never touches the old one,
even an unchangeable one: a decision revised, a note rewritten, two notes merged into one. The old record reads as
`replaced by` the new, following `replaces` back walks the chain, and search leaves replaced records out unless
asked, so an agent finds what holds now. An agency renamed can keep a record under its old name that the new one
replaces, with a note saying when and why, so a contract signed under the old name still leads to the agency.
Aliases only help a name or a path resolve; they carry no dates.

**Who wrote it is recorded, when the writer says.** A graph that agents write is worth something only if a person
can tell what they have checked. A writer may say, on each write, whether it is a person or an agent. A record an
agent creates notes that an agent made it, and every part an agent writes, a field, the content or the type, is
listed on the record as unconfirmed until a person writes it or confirms it as it is. "Every agreement whose parties
no person has confirmed" is then a query, an app may show or weigh unconfirmed values differently, and nothing else
in the model depends on it. It records whether a person or an agent wrote, never which one: names belong to authored
changes. A writer that says nothing, such as a person editing a file by hand, records nothing, so the base mode needs
none of it.

**Changes may be authored.** Where a graph is shared, its changes can be grouped into transactions with an author and
a reason: a commit in the files, a change record in a database. It is optional: in the base mode, one person and one
folder, there is none, and nothing in the model depends on it.

**Imports bring declarations in.** A node may import another node's declarations, such as an extension's under
`.service/extensions`, or a node in another graph. What they declare then holds for the importing node and every
record below it, as if declared there, under the imported node's key: the workbench's `board` type is
`workbench.board`, and the publisher's fields are a group on the record, `publish.address`. Importing is how an
owner turns an extension on for a subtree, and only there.

**Traits let types meet without sharing a vocabulary.** Types stay local and keep their owner's words. Whoever
consumes records, such as an extension, Upheap or an organisation's standard, publishes a trait: a record of the
built-in type `trait`, under the node others import, holding the fields it needs, what they mean and a version. The
import is where the owner says which of their types fulfil it, and maps their field names onto the trait's where
they differ: `purchase` is `upheap.workable`, its `deadline` the trait's `due`. A query across graphs asks for
everything `workable`, whatever each graph calls it; an extension works on graphs it has never seen; an agent gets a
mapping it can trust instead of guessing that two names mean the same thing. A type whose fields already match a
trait gets the trait suggested, never assumed. With no imports, nothing changes.

**Two examples,** shown as their files, which [files-design.md](files-design.md) describes in full. First, a signed
contract. The `Purchases` folder declares, in `Purchases/.tree.toml`:

```toml
[type.purchase]
children = "agreement"          # a record under a purchase is an agreement unless it says otherwise

[type.agreement]
content = "blob"
complete = ["signed", "parties"]

[type.agreement.fields]
signed  = { kind = "date" }
parties = { kind = "text", many = true }

[rules]
children = "purchase"           # a record directly under Purchases is a purchase
```

The owner drops `Sofa from Ikea/contract.pdf` into `Purchases/`. With nothing else written, the graph holds a `purchase`
named `Sofa from Ikea` and, under it, an `agreement` named `contract`, a blob of `application/pdf`, listed as
incomplete: no `signed`, no `parties`. Later an agent reads the PDF and writes those two fields beside it, in a small
metadata file, `contract.pdf.toml`; the record is complete, and nothing else changed. The same PDF dropped into `Books/`
is a generic `blob`, since nothing above it declares agreements.

Second, a typed link. The `Meyer-1570` folder declares, in its `.tree.toml`, the passages and the notes that
quote them:

```toml
[type.passage]
content = "blob"
media = ["text/markdown"]
complete = ["pages", "sequence"]

[type.passage.fields]
pages    = { kind = "text", many = true, ordered = true }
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

[[rules.match]]
pattern = "Wiktenauer Version/*"        # every passage file, by where it is
type = "passage"

[[rules.match]]
pattern = "Fighting/**"                 # the owner's notes on Meyer's categories
type = "note"
```

The note `Fight Timeline.md` keeps its text as it is and adds, at its top:

```toml
+++
quotes = [
  { to = "Books/Meyer-1570/Wiktenauer Version/0033_I.1v.3.md" },
  { to = "Books/Meyer-1570/Wiktenauer Version/0034_I.1v.4+I.2r.1.md", note = "Onset and Handwork defined" },
]
+++
```

Passage `0034` stores nothing about the note, yet reading it shows `quoted in: Fight Timeline, "Onset and Handwork
defined"`. A second note quoting it, added on another machine at the same time, is a second file: the two never
conflict, and the passage then shows both. Until someone writes `quotes`, the note's markdown links to the same files
still read as `related` links, untyped, and `quoted in` stays empty.

## What extensions rely on

Extensions are out of scope for now, but what they may count on is part of the model, so it is agreed with it:

- **The same operations.** An extension reads and writes a graph through the core library or the operations it
  offers, and works the same on files or a database. It never needs a representation of its own.
- **It lives in the service tree.** An extension is a node under `.service/extensions`, holding its declarations,
  its traits and its configuration, and the owner imports it on the nodes where it should work.
- **It asks for traits, not types.** An extension publishes the traits it reads, such as a publisher's `page` with
  a title and a body, and the owner maps their own types onto them in the import. An extension that needs records
  of its own, such as a workbench's board, declares their types, and the import brings them in under its name.
  It reads and writes a record under the trait's own field names, and the model applies the owner's mapping, so
  no extension carries mapping code. A mapping names the trait's version it was written for, so a trait that
  changes its meaning flags the mappings to check rather than silently misreading them.
- **Its data lives under its name.** What an extension stores on a record, such as a card's place on a board or a
  page's published address, is a group field named after the extension, such as `publish.address`. The import
  brings that field in, so it is known wherever the extension is imported; elsewhere it is kept and reported, like
  any unknown field.
- **What it computes is derived.** A rendered site, a board's layout worked out from fields, or a search index the
  extension builds is kept outside the stored graph and can be thrown away and rebuilt.
  It keeps up by asking the graph what changed since it last looked, rather than reading the graph again.
- **It proposes, the rules decide.** An extension that writes, such as one filing a new document, writes through the
  same checks as a person: it may leave a record incomplete, and it may not create an error. It writes as an agent,
  so what it writes stays unconfirmed until a person checks it.
