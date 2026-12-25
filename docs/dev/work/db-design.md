# The database representation

How a graph of the [data model](model-design.md) is kept in a relational database: which tables hold the stored
graph, how each part of a record maps onto them, how an `apply` becomes a transaction, and what history the database
keeps. What the data is, what is derived, how types are found and what each problem means is in the
[specification](model-spec.md); this doc says only how the stored graph sits in a database, and what a database
adds. The [files representation](files-design.md) is its sibling: a graph converts between the two, once the few
records a folder can't hold are settled, as its "Converting" lists.

## What it must give

- **It holds whatever the model stores.** Everything the model stores goes in and comes back unchanged, broken
  graphs included: a folder with two siblings of one key, a link that leads nowhere or an invalid value converts to
  a database and back with the same export. So the database refuses nothing the model allows to be stored, and
  checks nothing the model reports as a problem. What blocks a conversion is only what a folder can't hold.
- **Many writers at once.** Apps and agents write the same graph concurrently; each `apply` is one transaction, and
  a write made from a stale read is a `conflict`, never a lost update.
- **History of its own.** Each `apply` is recorded with its author and reason, and every record's earlier versions
  are kept, which is how the database checks unchangeable records and keeps authored changes.
- **Two engines, one schema.** SQLite for local use, tests and small deployments; Postgres for a shared graph. The
  schema uses only what both have: text, integers, binary, and JSON stored as text or `jsonb`.

## The shape: stored records, derived in the library

The database stores the stored graph and nothing derived. Every record is one row, its stored parts in the
canonical form; types, paths, inverses, links read from text, problems and query answers are derived by the core
library, the same code that derives them for a folder. Declarations live in records, so the database has no table
per type: a type an owner declares is data, not schema.

The core library reads a graph's rows, without blob bytes, derives from them in memory, and keeps the result
between calls, refreshing only the rows changed since (see "The cache"). Text is the exception: the text of
markdown and other `text/*` blobs is searched through a full-text index the database keeps (see "Text search"),
so a search never reads every blob.

**How far this goes.** The specification sets what each operation may cost ("What the operations cost"): the cache
holds the indexes it asks for, the records by id, name and alias, children by key and links in both directions; the
full-text index holds the text; and the end-of-apply check looks only at what the edits can affect. So an `apply`
on a current cache costs a few milliseconds whatever the graph's size, and what grows with the graph is opening it,
a query's scan, and `check`, `export` and `convert`. A record's stored parts are about 1 to 2 KB of JSON, so a graph
of 5,000 records is 5 to 10 MB to load once, tens of milliseconds, and one of 100,000 records a few hundred
megabytes in memory and seconds to open. Past that, the cache would keep only the indexes in memory and fetch
records by row, and queries would run in SQL over derived tables; they are added then, rebuilt from the records,
never a second truth. These numbers are estimates, to be measured on the first core tools.

## Tables

```sql
-- One row; the version of the specification the database holds.
create table format (version text not null);

-- The graphs this database holds. A graph's id is its root's id.
create table graphs (
  graph   integer primary key,
  name    text not null unique,            -- how `init` and `at` name it within the database
  change  integer                          -- the last change written to it; see "The cache"
);

-- Blob bytes, by the hash of their contents, so equal bytes are kept once.
create table blobs (
  hash   text primary key,
  size   integer not null,
  bytes  blob not null                     -- bytea in Postgres
);

create table records (
  row         integer primary key,         -- the database's own key: never an id, never exported
  graph       integer not null references graphs,
  home        integer references records,  -- the home parent's row; null only for the root
  name        text not null,
  key         text not null,               -- derived from the name, kept for lookups
  id          text,                        -- the model's id, when the record has one
  type        text,                        -- the stored type, when named
  blob        text references blobs,       -- the hash of its bytes; null for a container
  media_type  text,
  extension   text,
  stored      json not null,               -- every other stored part, in the canonical form
  change      integer not null             -- the change that last wrote it; see "The cache"
);
create index records_children on records (graph, home, key);
create index records_ids on records (graph, id);
create index records_changes on records (graph, change);
```

`json` is `jsonb` in Postgres and text holding JSON in SQLite. `integer primary key` is `bigint generated always as
identity` in Postgres.

## A record in rows

| The stored record | In the database |
| --- | --- |
| `name` | `name`, as written; `key` beside it for lookups, recomputed when the name changes |
| `parent`, the home | `home`, the parent's row: exact, so siblings of one key keep their children apart |
| `parent`, the others | `stored.parent`, the links as written, since a secondary parent may be a broken link |
| `id`, `type` | Their columns, for lookups; `null` when the record has none |
| `content` | `blob`, `media_type` and `extension`; the bytes in `blobs` |
| `title`, `aliases`, `sources`, `related`, `replaces`, `origin`, `fields`, `declares`, `trait`, `view`, `mount`, `settings` | `stored`, as the canonical form writes them, kept values tagged |

There are no unique constraints on keys or ids. Two clashing siblings and two records of one id are errors the
model keeps and reports, and a folder converted in may hold them. `apply` never adds one, since it refuses a write
that adds an error.

**Export** writes each row as the canonical form: `stored`, with `name`, `id`, `type` and `content` from their
columns, and `parent` with the home first, named by the home's id when it has one, else by its path. **Import**,
the other half of `convert`, reads the canonical form into rows: the home ref is resolved to a row, exact names
before keys, and the secondary parents are stored as written.

**The service tree** is rows like any other, under the root's `.service` row. **Several graphs** live in one
database as separate rows of `graphs`; a mount or a link between two of them goes through the settings' `graphs`,
as between any two graphs, and `at` may name a graph in the same database. A graph's place, the `at` of `init` and
of the settings, is the database's URL with the graph's name after a `#`: `postgres://db.example/things#purchases`.

## Writes

**An `apply` is one transaction:**

1. It locks its graph's row in `graphs`, `select … for update` in Postgres and the write lock of `begin immediate`
   in SQLite, so `apply`s on one graph run one at a time; `apply`s on different graphs don't wait for each other.
2. It brings the cache up to the graph's `change`, checks `revisions`, applies the edits in the library, and checks
   the result as the specification says.
3. It writes the changed rows, new blobs, their text, and a new change with the history below; sets the graph's and
   the rows' `change` to it; and commits. A refusal rolls everything back, and the cache drops what it applied.

One `apply` at a time per graph is what lets the end-of-apply check see the whole graph: two writers each adding a
child named `notes` under one parent would each pass alone and together add an error. On a current cache an `apply`
is the lock, the check and a few writes, so writers queue for milliseconds.

**Revisions** are derived, not stored: a record's revision is the hash of its canonical form, computed when read.
A row written by some other tool reads with the revision of what it holds.

**Readers** never wait for writers: a read refreshes the cache in one read transaction and answers from it, so it
sees the graph as of one commit.

**Writes outside the operations,** such as an SQL statement run by hand, are outside the contract. The library reads
whatever rows it finds and reports what is wrong, as it does for a file edited by hand, but such a write has no
history entry, and a cache sees it only when it next loads the graph whole.

## The cache

Each process using the library keeps, per graph it has opened, the stored records without blob bytes and
everything derived from them, with the `change` it is current to.

1. **Every call starts by asking the graph's `change`,** one row by its key. When it equals the cache's, the cache
   answers. When it is newer, the cache reads the rows whose `change` is newer than its own, and the rows deleted
   since, from `versions`, then derives again only what those rows affect: their own derived parts, the links into
   and out of them, and the subtree under a changed declaration or import.
2. **A process opening a graph** loads it whole, and so does `check`, which also catches writes made outside the
   operations.
3. **The cache is the library's,** never shared between processes and never written to the database. Losing it
   costs one full load.

Within one graph, `change` only grows: `apply`s on a graph run one at a time, and each takes a later change than the
one before.

`changes` is answered from the same columns: a cursor is a graph's `change`, the records changed since are the rows
whose `change` is newer, and those gone are the rows `versions` records as deleted since. A cursor older than the
history kept, once history is pruned, answers `reset`.

## Text search

```sql
-- The words of every text blob, by its hash: SQLite.
create virtual table texts using fts5 (hash unindexed, words, tokenize = 'unicode61 remove_diacritics 0');

-- Postgres.
create table texts (
  hash   text primary key references blobs,
  words  tsvector not null                 -- to_tsvector('simple', the text)
);
create index texts_words on texts using gin (words);
```

1. **What is indexed:** each blob of `text/markdown` or another `text/*` media type, read as UTF-8, once per hash,
   written in the same transaction as the blob. Other blobs aren't indexed; an extension that reads more, such as a
   PDF's text, keeps its own index.
2. **The index narrows, the library decides.** For `text` in a query, the index gives the blobs holding every word,
   and the library reads only those blobs to confirm each match as the specification says, so a tokenizer's quirks
   never change an answer. `search` also matches inside words and across Latin and Cyrillic letters, which an index of
   whole words can't narrow: it needs one of trigrams (FTS5's `trigram` tokenizer, `pg_trgm`), over the text and its
   Latin spelling, and reads every text for a word under three letters. `search` ranks by the index's own ranking, `bm25` in SQLite and `ts_rank` in Postgres,
   with names, titles, aliases and fields searched in the cache; a ranking may differ from the files
   representation's, the set of matches never does.
3. **No stemming and no language:** the `simple` configuration and the `unicode61` tokenizer fold case only, as the
   specification's `text` does.
4. **It is derived:** dropped and rebuilt from `blobs` at any time, never exported.

**Search by meaning** keeps its vectors beside the words, where the library is given an embedding model:
`sqlite-vec` in SQLite and `pgvector` in Postgres, one table of vectors by record and passage, tagged with the
model's name. A record's vectors are replaced when its title, aliases, text fields or blob change; a change of model
rebuilds the table. Like the words, it is derived and never exported. On a shared Postgres graph the vectors are
shared too, so every writer of one graph embeds with the model the graph's operators configure.

## History

```sql
-- One row per apply that wrote something.
create table changes (
  change  integer primary key,
  graph   integer not null references graphs,
  at      text not null,                   -- when it committed, as an offset date-time
  author  text,
  reason  text
);

-- Each record a change wrote: its canonical form after the change, or null when deleted.
create table versions (
  change  integer not null references changes,
  row     integer not null,                -- the record's row, kept after a delete
  after   json,
  primary key (change, row)
);
```

1. **Every `apply` that writes is recorded,** with the author and reason it was given; with neither, the change is
   still recorded, unauthored. A `convert` into the database is one change.
2. **An unchangeable record** is checked against its first version: a record whose fields, content or declarations
   differ from it is reported as `changed_unchangeable`.
3. **Blob bytes stay** while any version names their hash, so a version can always be read back whole.
4. **History isn't the graph.** It is never exported and never converted: a graph converted to files keeps its
   present only, and git's history starts there, as the brief's "the graph holds the present" says.

## Problems of the database representation

Beside the model's problems, prefixed `db.`:

| Code | When | Read as | Fix |
| --- | --- | --- | --- |
| `db.missing_blob` | A record names a blob hash no row of `blobs` holds | A blob of its media type with no bytes | None |
| `db.home_outside_graph` | A record's `home` is a row of another graph | A child of the root | Offered: move it |
| `db.stale_key` | A row's `key` isn't its name's key, after a write outside the operations | The key of its name | Safe: recompute it |

None of them can come from the operations; each is what a write outside them can leave.

## Defaults taken now

- **One table for every record, the stored parts as JSON.** Types are declared in the data, so a table per type
  would make every declaration a migration. If queries need a field indexed, that index is derived, added beside.
- **Everything derived lives in the library's cache,** except the full-text index, up to the sizes in "How far
  this goes".
- **One `apply` at a time per graph.** If writers on one graph queue for too long in practice, the lock narrows to
  the subtrees an `apply` touches, with the end-of-apply check run against those.
- **History is always kept,** with no retention limit. A graph that grows a long history would add a retention
  setting, keeping each record's first version for the unchangeable check.
- **Blobs are kept in the database.** If blobs grow past what the database keeps well, the `blobs` table moves to an
  object store by hash, with nothing else changing.
