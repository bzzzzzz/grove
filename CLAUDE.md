# Typed graph

A data model for knowledge, documents and work as typed records in intertwined trees, with two representations:
plain files under version control, and a database. The design is drafted and the first code is `grove`'s reading and
its first writes.

## Docs

- [docs/dev/building.md](docs/dev/building.md): how it is built, tested and cached, and what CI does. Read it before
  touching a dependency or a `BUILD.bazel`.
- [docs/dev/work/README.md](docs/dev/work/README.md): the tracker, what's in flight.
- [docs/dev/ux.md](docs/dev/ux.md): how Grove looks, behaves and speaks on the web, in the Mac app and on the command
  line: the colours and what each means, the parts, the words. Read it before changing a screen, a window or a message.
- [docs/dev/work/model-design.md](docs/dev/work/model-design.md): the data model brief. Read it first; the other
  designs build on its concepts and don't repeat them.
- [docs/dev/work/model-spec.md](docs/dev/work/model-spec.md): the model stated exactly, as data and operations in
  TypeSpec, independent of storage.
- [docs/dev/work/files-design.md](docs/dev/work/files-design.md): the files representation.
- [docs/dev/work/db-design.md](docs/dev/work/db-design.md): the database representation.
- [docs/dev/work/cli-design.md](docs/dev/work/cli-design.md): the command-line tool and its extensions.
- [docs/dev/work/extensions-design.md](docs/dev/work/extensions-design.md): what an extension tells `grove`, and what it
  may use.
- [docs/dev/work/remote-design.md](docs/dev/work/remote-design.md): graphs on another machine.
- [docs/dev/work/service-design.md](docs/dev/work/service-design.md): the local service and the classifier.
- [docs/dev/work/app-design.md](docs/dev/work/app-design.md): the quick-capture app for the Mac.
- [docs/dev/work/upheap-design.md](docs/dev/work/upheap-design.md): Upheap on a graph, for one person. Upheap's own
  docs are in `docs/user/upheap/` and `docs/dev/upheap/`.

The code is one Cargo workspace, `crates/` and `upheap/crates/`, built by Bazel. In `crates/`: `core` (the model, with
no IO), `files` (reads and writes a graph folder), `ask` (asks a model about a record, for `grove ask`, and what a text
means, for a search), `contents` (the text in a document, such as a PDF), `grove` (the command-line tool), `classify`
(the extension `grove-classify`, which knows a graph only through `grove`, with the review's web app in
`crates/classify/web`), `home` (`grove-home`, which shows the pages of the others under one address, with its web app in
`crates/home/web`, which `grove-share` holds too), `telegram` (`grove-telegram`), `local` (what the local web servers
share: who may ask them, the embedded web app, a record's text and file, HTML blocks, signing in; Upheap uses it too),
`pages` (the drawn blocks of a text and the path of a page, with no IO, for `grove` and Upheap's `domain` too), `person`
(what the programs share of the person's computer: the configuration, an extension's secret, how its command starts and
ends; `grove` uses it too), `elsewhere` (what `grove` and `remote` agree on: the commands for a graph on another
machine, and its names), `remote` (`grove-share` and `grove-remote`: graphs on another machine) and `browse`
(`grove-browse`, a local web reader of every graph, which also edits texts and fields, with its web app in `crates/browse/web`).
`app/` is a Swift package, the Mac app for quick capture: `GroveCore` (no AppKit), `GroveTools` (the line to `grove`)
and `Grove` (the app). `upheap/` is Upheap's code, its crates and a web app, moved in and cut to one person
([upheap-design.md](docs/dev/work/upheap-design.md)). `plugins/grove/` is the plugin for Claude Code, which
`.claude-plugin/marketplace.json` offers: a hook that tells a session of the graphs, and skills. It knows a graph only
through `grove`, and `crates/grove/tests/plugin.rs` tests it. `plugins/upheap/` is Upheap's, for Claude Code and Copilot
CLI, which knows a list only through `upheap`; `upheap/crates/cli/tests/plugin.rs` tests it. `web/shared/` holds what
the web apps share: the parts every page is made of (`src/ui`, as [ux.md](docs/dev/ux.md) names them), the parts that
render a document (Markdown, diagrams, HTML blocks, fields, the theme), the configuration and the browser tests'
scaffolding; the root `pnpm-workspace.yaml` makes them one workspace with one lock file. `crates/testing` tells the
tests where the programs and files they use are, gives them a home folder of their own and helps to run them, and
`tools/bazel/` holds the build's own rules.

Design docs follow the engineering base's write-up shape (`engineering/design/write-up.md` in the engineering-kit
plugin). A fact lives in one doc: why the model is shaped so in model-design.md, its exact data and operations in
model-spec.md, how they look on disk in files-design.md and in a database in
db-design.md.

Releases are built by `.github/workflows/release.yml` from `packaging/`, which has the list of programs, with
`scripts/release/` and the cask's template
([docs/dev/releasing.md](docs/dev/releasing.md)).

Grove's icon is drawn by `packaging/icon/icon.mjs`, which writes `app/Resources/`, the reader's favicon and logo, and
the pages' `apple-touch-icon.png`, but Upheap's: change the script and run it, not the files.

## Git

Commit only when asked. Never on `main` without being asked; branch first.

Test on this Mac before opening a pull request or pushing: run every check below that the change calls for, to its end,
look at each one's exit code, and only then push, in a command of its own. CI is there to confirm, not to find out. It
runs on Linux, so a failure there that doesn't show here is often a race in a test: find its cause, and don't just run it
again. In a test, write a program that is then run with `make_executable`, as Linux refuses one that is still open.

`.githooks/pre-push` checks formatting and lints before a push; turn it on in a new clone with
`git config core.hooksPath .githooks`. Never skip it with `--no-verify`.

## Checks

Bazel builds and tests everything ([docs/dev/building.md](docs/dev/building.md)). Before handing work back, this passes:

```sh
bazelisk test //...
```

It covers Rust, Clippy, rustfmt, the web apps with their browser tests, Upheap's generated API files and the Mac app,
and takes what didn't change from the cache. While working, test the crate you change: `bazelisk test
//crates/grove/...`. Cargo is for adding dependencies and for editors: what passes with Cargo alone isn't checked.

Besides that, only when they change:

- `crates/home`, or how a page is framed: `bazelisk test //crates/home/web:e2e_webkit_test`, as WebKit is what Grove.app
  and a phone use.
- Upheap's API: `bazelisk run //upheap:api` writes `openapi.json` and the web app's types.
- A new package, program or test that needs another program or a file: its `BUILD.bazel`. Dependencies are never declared
  there: they come from `Cargo.toml` and `package.json`.

Rust is the version in `rust-toolchain.toml` and `MODULE.bazel`, which a test compares. Raise it in a change of its own.
`upheap/CLAUDE.md` holds its own rules, which apply inside it.
