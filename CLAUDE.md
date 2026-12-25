# Typed graph

A data model for knowledge, documents and work as typed records in intertwined trees, with two representations:
plain files under version control, and a database. The design is drafted and the first code is `grove`'s reading and
its first writes.

## Docs

- [docs/dev/work/README.md](docs/dev/work/README.md): the tracker, what's in flight.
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

The code is a Cargo workspace in `crates/`: `core` (the model, with no IO), `files` (reads and writes a graph folder),
`ask` (asks a model about a record, for `grove ask`, and what a text means, for a search), `contents` (the text in a
document, such as a PDF), `grove` (the command-line tool), `classify` (the extension `grove-classify`, which knows a
graph only through `grove`, with the review's web app in `crates/classify/web`), `home` (`grove-home`, which shows the
pages of the others under one address, with its web app in `crates/home/web`, which `grove-share` holds too), `telegram`
(`grove-telegram`), `local` (what the local web servers share: who may ask them, the embedded web app, a record's text
and file, HTML blocks, signing in; Upheap uses it by path), `remote` (`grove-share` and `grove-remote`: graphs on
another machine) and `browse` (`grove-browse`, a local web reader of every graph, which also edits texts, with its web
app in `crates/browse/web`). `obsidian/` is a plugin for Obsidian in TypeScript, which only reads, and through `grove`
too. `app/` is a Swift package, the Mac app for quick capture: `GroveCore` (no AppKit), `GroveTools` (the line to
`grove`) and `Grove` (the app). `upheap/` is Upheap's code, a Cargo workspace of its own with a web app, moved in and
cut to one person ([upheap-design.md](docs/dev/work/upheap-design.md)). `plugins/grove/` is the plugin for Claude Code,
which `.claude-plugin/marketplace.json` offers: a hook that tells a session of the graphs, and skills. It knows a graph
only through `grove`, and `crates/grove/tests/plugin.rs` tests it. `plugins/upheap/` is Upheap's, for Claude Code and
Copilot CLI, which knows a list only through `upheap`; `upheap/crates/cli/tests/plugin.rs` tests it. `web/shared/` holds
the web parts that render a document (Markdown, diagrams, HTML blocks, fields, the theme), shared by the web apps; the
root `package.json` makes them one npm workspace with one lock file, and `obsidian/` stays outside it.

Design docs follow the engineering base's write-up shape (`engineering/design/write-up.md` in the engineering-kit
plugin). A fact lives in one doc: why the model is shaped so in model-design.md, its exact data and operations in
model-spec.md, how they look on disk in files-design.md and in a database in
db-design.md.

Releases are built by `.github/workflows/release.yml` with `scripts/release/` and the cask's template in `packaging/`
([docs/dev/releasing.md](docs/dev/releasing.md)).

Grove's icon is drawn by `packaging/icon/icon.mjs`, which writes `app/Resources/`, the reader's favicon and logo, and
the pages' `apple-touch-icon.png`, but Upheap's: change the script and run it, not the files.

## Git

Commit only when asked. Never on `main` without being asked; branch first.

Test on this Mac before opening a pull request or pushing: run every check below that the change calls for, to its end,
look at each one's exit code, and only then push, in a command of its own. CI is there to confirm, not to find out. It
runs on Linux, so a failure there that doesn't show here is often a race in a test: find its cause, and don't just run it
again. In a test, write a program that is then run with `make_executable`, as Linux refuses one that is still open.

`.githooks/pre-push` runs `cargo fmt` and `clippy` before a push; turn it on in a new clone with
`git config core.hooksPath .githooks`. Never skip it with `--no-verify`.

## Checks

Rust is the version in `rust-toolchain.toml`, here and in CI. Raise it in a change of its own.

Before handing work back, all three pass:

- `cargo fmt --all --check`
- `cargo clippy --workspace --all-targets --locked -- -D warnings`
- `cargo test --workspace --locked`

When `obsidian/` or the JSON `grove` prints changes, also, in `obsidian/` after a `cargo build`:
`npm run check && npm run build && npm test`

When `crates/browse/web` or the browse server changes, also, after `npm ci` at the root, in `crates/browse/web`:
`npm run typecheck && npm run lint && npm run format:check && npm run build && npx playwright test --project=desktop`

When `crates/classify/web` or the classifier's `src/page` changes, the same in `crates/classify/web`.

When `crates/home` changes, or how a page is framed, the same in `crates/home/web`, without `--project`: WebKit is what
Grove.app and a phone use.

When `crates/local` changes, also the web checks of all three, and in `upheap/` the Rust checks below: both
workspaces build it, each with its own lock file.

When `app/` changes, also, in `app/`: `swift build && swift test`

When `web/shared/` changes, the web checks of all apps.

When `plugins/upheap/` changes, `cargo test -p cli --locked` in `upheap/`.

When `upheap/` or `web/shared/` changes, its own checks, in `upheap/`: `cargo fmt --all --check`, `cargo clippy
--workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, and the OpenAPI file unchanged by
`cargo run -q -p grove-upheap -- openapi > openapi.json`; in `upheap/web/`, after `npm ci` at the repository root: `npm
run gen:api` changing nothing, then `npm run typecheck && npm run lint && npm run format:check && npm run build` (which
cover `web/shared/` too). `upheap/CLAUDE.md` holds its own rules, which apply inside it.
