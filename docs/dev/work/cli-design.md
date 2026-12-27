# The command-line tool

`grove` is the first core tool. It is written in Rust, works on a graph in the [files representation](files-design.md),
and offers the operations of the [specification](model-spec.md) as commands. Extensions add commands of their own
and do their work through `grove`'s commands, so the core is the only code that reads or writes the graph.

**Status:** a sketch, to grow as the tool is built.

## Commands

Each operation of the specification is one command. A command takes its arguments as flags, or as JSON on stdin
when they are data, and writes its result as JSON on stdout: the specification's own models, in the canonical form.
JSON is the only output for now, but for `grove guide` and `grove serve`, which print text; a human-readable mode comes
later.

```
grove get Purchases/2026/laptop          RecordView, with `file` added: the absolute path of its file, or of its folder
grove tree Purchases --depth 2           TreeNode
grove describe Purchases                 Place
grove query 'where type = purchase'      RecordView[]   (--scope REF)
grove search 'laptop warranty'           RecordView[]   (--scope REF, --type TYPE…, --by words|meaning|both, --replaced)
grove changes --since <cursor>           Changes
grove apply [--dry-run] [--revision REF=REV]… [--author AUTHOR] [--reason TEXT] [--as person|agent] < edits.json Applied
grove mcp                                the MCP server, over stdio
grove check                              Report
grove init [DIR]                         Report: what `check` prints for the new graph
grove heal, grove export                    Applied, Graph
grove capture PATH [--note TEXT] [--tell]   RecordView   (or --text TEXT in place of PATH)
grove ask < question.json                the agent's answer, as it gave it
grove ask --who                          the graph's agent, {"agent"} or {"ollama"}, and its {"destination"}
grove serve [on|off|status]              what it does, as lines of text; `status`: {"running"}
grove watch                              a line {"watching":true}, then {"changed":true} after each change, until stopped
grove graphs [--folders]                 the configured graphs, each with its extensions, as a JSON array
grove --graph home:Life COMMAND          the command, on a graph of another machine (see remote-design.md)
grove extensions [--status]              the extensions and how each stands, as a JSON array
grove extensions enable|disable|mute|unmute NAME   the one extension, as in the array
grove secret set|get|has NAME            an extension's own secret: from stdin, to stdout, by the exit code
grove notify < notice.json               nothing: Grove.app shows the notice
grove guide                              every command with its flags, and instructions for agents, as text
```

A refusal is the JSON `Refusal` on stderr, with stdout left empty. Problems in an answer are part of the answer and
don't change the exit code. `grove` finds the graph by walking up from the current folder to `graph.toml`, or takes it
from `--graph`: a folder, or the name of one that is in the person's configuration. The exit codes follow the
engineering base's categories:

| Exit | When |
| --- | --- |
| 0 | The result was printed. `check` exits 0 even with problems |
| 1 | An IO error while reading the folder, with the path in the message |
| 2 | The command line was wrong, no `grove-<name>` is beside `grove` or on the PATH for a command that isn't built in, or the edits, the question or the notice on stdin aren't valid |
| 3 | Refused as `ambiguous`, `invalid_query` or `unsupported`, or an `apply` or a `capture` refused for any code but `not_found`; as `not_allowed`, when the graph doesn't allow the extension that asks; `grove extensions` as `needs_setup` or `unusable`; `grove secret` and `grove notify` as `not_an_extension` or `invalid_name`; `grove secret` as `invalid_secret` |
| 4 | Refused as `not_found`: a record, a secret, or a graph that isn't in the configuration when an extension is turned on for it |
| 5 | The agent `grove ask` asks can't be run, or failed |
| 6 | No `graph.toml` from the start folder upwards, which is looked for before an extension that runs on a graph is, or it can't be read: not valid TOML, no `format`, or a major version other than `0`. Or a configuration that can't be read, when it is needed |

A reference is `id:<id>`, or a path from the graph's root. Exits 1 and 6 print one line, `grove: <message>`, to stderr.
`grove serve` takes its graphs from the person's configuration, and exits 6 when none of them can be served and no
extension that runs outside graphs has a table there.
`grove graphs` needs no graph: it lists those of the configuration in its order, `[]` when there are none, each as
`{"name", "root", "usable"}`, with `"problem"` saying why when it isn't usable. The name is the folder's.
When folders of two graphs have the same name, in whatever case, the folders each is in follow it, nearest first, as many
as tell them apart: `Notes (Work)`, `Notes (Old, Work)`. The name is the same for an extension that may not use the other
graph. One on another machine has `server` and `remote_name` too ([remote](remote-design.md#configuration)).
`"models": "local"` is there when the configuration says so for the folder. `--folders` adds what the graph holds: the
root's `description` and `folders`, the records at its top that have others below them or are containers, each with its
`path` and `description`, at most 40 and then `more`. It is for an agent that has to know which graph to ask, so it reads
no graph that only a local model may read, and none on another machine.
`--graph` takes a name that only one configured graph has; `root` always finds the graph.
`--service` includes the `.service` tree in the root's children, in `tree` and in `check`, and in the records
`query` and `search` cover.

`grove ask` isn't an operation of the specification either: an extension asks a model about a record through it. What it
takes, which agent it asks and its refusals are in [extensions](extensions-design.md#which-models-may-read-it).

`grove capture` isn't an operation of the specification but a way in for a person and the apps that take things from
them: it copies a file or folder to the graph's `Inbox`, or writes a text there as a markdown note, under the first free
name and all or nothing. The note it is given becomes the record's `description`. Like a file put there by hand, a
capture isn't committed by the settings' `commit`, but with the `apply` that files it. `--tell` asks for a
[notice](extensions-design.md#notices) of what becomes of it.

`grove suggest` reads a `Draft` of the specification as JSON on stdin, keeps it as a suggestion and prints that. `--file
PATH` suggests a document: a copy of the file is put in the inbox with the suggestion, which is about it. An extension's
suggestions carry its name; an agent gives its own with `--by`. `grove suggestions` prints those that wait, and `get
ID`, `accept ID`, `reject ID`, `revise ID` and `comment ID` do one thing with one. All but `get` and `comment` take
`--basis`, as the suggestion was printed with it. `revise` reads a draft on stdin, and `comment` a text, which may be
empty. `accept` takes `--author` as `apply` does. None asks before it acts: `reject` deletes the capture too, so the
page or program that offers it asks.

`grove guide` is for an agent that meets `grove` for the first time: all of `--help` in one read, taken from the same
definitions, then what it can't say, such as how a record is named, the edits and the query language. Its text is in
`crates/grove/src/guide/`; it says how to use what is built, and changes with it. It reads no graph and no configuration,
so it works before anything is set up.

`grove query` prints the `RecordView`s a query matches, `[]` when none does, and `grove search` those where every word
appears, also inside a longer word and across Latin and Cyrillic letters, best first. `--scope REF` keeps the records below REF, as a query's `from` does. `--type` may repeat. A query
that doesn't parse is `invalid_query`, with the character it stopped at. A query that asks for what the graph doesn't
read yet is `unsupported`: the `is <trait>` test. `search` leaves out a record that another replaces, unless
`--replaced`; `query` leaves out nothing. `--by words|meaning|both` says what a search goes by; both, where
the configuration names a model. What an answer lacks, such as files not read yet, goes to stderr as `grove: <what>`, with
exit code 0.

`grove apply` reads a JSON array of the specification's edits from stdin, with blob bytes in base64, and prints the
`Applied` on stdout. `--dry-run` answers as if it had written and writes nothing. `--revision REF=REV` gives the
revision of a record the edits were made from, as a `RecordView` shows it; a record changed since is a `conflict`.
When the graph's settings turn `commit` on, the `apply` ends as one git commit of the files it changed (see the
files representation), with `--reason` as the message and `--author`, as `Name <email>`, as the author; both are
accepted and do nothing otherwise. If the commit can't be made, the `Applied` is still printed, the exit code is 0,
since the `apply` happened and a failure code would make a caller run it again, and one line goes to stderr:
`grove: the change is written but not committed: <why>`.
`--as person` or `--as agent` says who wrote the edits, for the records' `origin` (see the specification, "Replaces
and origin"); without it `origin` is left as it is, and a `confirm` edit is refused `writes_origin`.
Every command first completes an `apply` that was interrupted (see [the files representation](files-design.md),
"Writing files"), so no command reads a graph that is half written.

The first version is built in this order: `get`, `tree`, `describe` and `check`; then `apply` with the journal; then
`query` and `search`; then the index with `changes`; then `grove mcp`; then search by meaning; then extensions.

## The service keeps the graphs

Reading a folder means hashing every blob in it, which takes most of a second on a graph of a gigabyte. So `grove serve`
keeps each graph it has read, and the commands ask it, over the socket `ask.sock` beside its state in
`~/.local/state/typed-graph`. Every app that calls `grove` gains by it without knowing of it.

- **Commands that read** (`get`, `tree`, `describe`, `check`, `query`, `search`) print what the service answers.
  **Those that write,** and `ask`, read the folder themselves, and take only the blobs' hashes from the service.
- **An answer is never old.** Before each one the service looks at the size, times and inode of every file, a few
  milliseconds for some thousand files, and reads the folder again when one differs. A file changed within the last two
  seconds counts as different, as some file systems count time in steps that long. It also watches the folder, only to
  read it again before somebody asks.
- **The service only saves time.** Without it, when it doesn't answer, or when it runs from another build of `grove`, the
  command reads the folder itself. So the output is the same, and nothing has to start or stop it.
- **What it holds** is the records and their text, not the other blobs' bytes. It reads the configured graphs as it
  starts and keeps them; another graph is dropped after an hour in which nobody asks for it.
- **Who may use a graph** is checked by the command, before it asks. Only the person's own account can open the socket.

`grove watch` is for an app that shows a graph and wants to know when to ask again. It says that something changed, not
what, and needs no service.

## Agents: the MCP server

`grove mcp` serves the operations to agents as MCP tools over stdio, the way coding agents such as Claude Code, Codex
and Cursor take tools. Each operation is one tool, named after it (`get`, `describe`, `query`, `search`, `apply`
and the rest), taking and answering the same JSON as the command. The server keeps the graph and its index loaded
between calls, and its instructions tell an agent to `describe` a place before it adds a record there.

Every `apply` through it is `as` an agent, so what an agent writes is listed as unconfirmed until a person confirms
it; `confirm` isn't offered as a tool. `--as person` is for an app that puts a person behind the server. The server
takes `--graph` like any command, and `--read-only` to offer the reading tools alone.

## Progress

- [x] reading a files graph: `get`, `tree`, structural `check`
- [x] declarations and types: `describe`, typed fields, the type and value problems
- [x] links: stored and from text, inverses, link problems
- [x] `apply` with the journal and `revision`: create, set, unset, add, remove, content, delete, identify
- [x] `move` and `copy`, with link rewriting
- [ ] secondary parents in what `get` and `tree` show: `children` and `paths`
- [x] `confirm`, `as` and `origin`; `replaces`
- [x] writing declarations
- [ ] writing the built-in parts `trait`, `view`, `mount`, `settings`, and imports
- [ ] imports and traits
- [ ] links that apply from above
- [ ] the checks for parent cycles and trees
- [x] a blob gaining children becomes a folder, and back
- [x] `commit`: an `apply` as one git commit
- [x] `query` and `search` by words
- [x] `replaces` and `origin` in a query
- [ ] the trait test in a query, with traits
- [x] `search` in documents and by meaning, kept by the service
- [ ] the index and `changes`
- [ ] `grove mcp`
- [x] `init`
- [ ] `heal` and `export`
- [x] running an extension
- [x] `capture`
- [x] `serve`: running extensions when their graph changes (see [the service](service-design.md))
- [x] graphs kept by the service, and `watch`
- [x] describing extensions, listing them with `grove extensions` and refusing one by version
- [x] `extensions`, `secret` and which extensions a graph allows (see [extensions](extensions-design.md))
- [x] `notify`, and `capture --tell` (see [extensions](extensions-design.md#notices))
- [x] `ask`, and which models may read a graph (see [extensions](extensions-design.md#which-models-may-read-it))
- [x] `guide`
- [ ] a human-readable output mode
- [x] the settings' `ignore`
- [ ] the settings' graphs and media, with links into other graphs and unknown_graph

## Extensions

An extension is any executable named `grove-<name>`, such as `grove-upheap`. It is found the way git finds its
subcommands: from the folder of the `grove` that runs (symlinks resolved) first, then the PATH. When `grove upheap next`
isn't a built-in command, `grove` runs `grove-upheap next` and passes four variables:

- `GROVE_ROOT`: the graph's root folder. Not set for an extension that runs outside graphs.
- `GROVE_BIN`: the path of the `grove` that ran it. The extension calls this binary, so it always speaks to the same
  version.
- `GROVE_API`: the version of the commands' JSON.
- `GROVE_EXTENSION`: its own name, after those of the extensions that led to it, with commas between.

The extension passes `--graph "$GROVE_ROOT"` to `$GROVE_BIN`. Its exit code is `grove`'s own.

How an extension tells `grove` what it is, whether it runs on a graph or outside any, how it is turned on and which
graphs it may use are in [extensions](extensions-design.md).

Five of them are: `grove-classify` (the classifier, see [the service](service-design.md)), `grove-telegram` (the Telegram
bot, see [its design](telegram-design.md)), `grove-upheap` (the Upheap server on a graph, see [its
design](upheap-design.md)), `grove-home` (all pages under one address, see
[its design](extensions-design.md#one-address)) and `grove-browse` (a local web reader of every graph that `grove graphs` lists, which shows
each record as Upheap shows a document and edits its text). All but the classifier run outside graphs, and `grove` knows
none of them by name.

The extension reads and writes the graph only through `$GROVE_BIN` commands, except that it may read a blob's bytes from
its file, since no command gives them yet. It never writes the files, but for working state of its own in
`.typed-graph`, so the write lock, the journal and the checks hold for it as for any other writer. Its types, traits and
settings live in its record under `.service/extensions/<name>`, as the specification describes, which isn't built yet.
The binary brings only the commands.

## The protocol: JSON, not protobuf

The commands speak JSON shaped by the specification, not protobuf. There are three reasons:

- **The model is full of unions and maps.** It has the kinds of `Ref`, the kinds of edit, `Value`, `Record<Value>`,
  and the difference between an unset field and a missing one. Protobuf carries these only through `oneof`
  wrappers. Its TypeSpec emitter needs a field number kept on every property, and it doesn't take most unions.
- **The canonical form is already JSON.** The wire is the same as the export and the examples, so there is one
  format to test.
- **Any language works, a shell script with `jq` included.** Typed code comes from the JSON Schema that TypeSpec
  emits: `typify` for Rust, `datamodel-code-generator` for Python, `quicktype` for TypeScript.

Running a process for each call is enough to start. When it isn't, a mode of `grove` over stdio answers the same
operations as JSON-RPC over one pipe, with the graph and its index loaded once. `grove` can hand an extension that pipe
when it starts it. The messages stay the same, and an extension that calls commands keeps working.

## Building blocks

- `clap` for the commands. Its external subcommands dispatch to extensions.
- `serde` and `serde_json` for the wire, with types generated from the JSON Schema, or written by hand at first and
  checked against it in tests.
- `toml_edit` for metadata, so an edit keeps the person's formatting and comments.
- `rusqlite` for the index in `.typed-graph/index.sqlite`, if one is needed: search does without.
- `rmcp`, the Rust MCP SDK, for `grove mcp`.
- Ollama for the embedding model, so search by meaning works offline and nothing leaves the computer. The model is set in
  the user's `grove` configuration, never in the graph.
- A file lock for the one writer at a time that the files representation allows.
