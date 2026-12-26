# Upheap

A ranked todo list for one person. Items go into a heap with a need, a rough size, impact and due date, and the server
ranks them, explains each position, and keeps the ranking current as time passes. `grove upheap` serves the API and
the web app on a graph, for one person.

## Components

- `crates/domain`: pure logic (types, item state machine, ranking, due labels, permissions). No IO.
- `crates/store`: SeaORM entities, the schema (`src/schema.sql`), repositories.
- `crates/service`: use cases. Each one runs in one transaction with its audit entry.
- `crates/api-types`: the API's request and response types (serde + utoipa) and their conversions from domain types,
  shared by `api` and `cli`. No IO; depends only on `domain`.
- `crates/api`: axum handlers, error mapping, OpenAPI (utoipa), conversions from service views to `api-types`.
- `crates/cli`: the `upheap` command-line client (lib + thin bin), over HTTP with `api-types`. Never depends on `api`,
  `service` or `store` outside its tests.
- `crates/graph`: the database mirrored to a typed graph, read and written through the `grove` command, and rebuilt from
  it. The CLI's tests run it after each test. Depends on `domain`, to split a document's text into blocks,
  and on `../crates/core` for the model's rules for names and fields.
- `crates/grove-upheap`: the `grove-upheap` binary, Grove's extension `grove upheap`: the server on a graph for one
  person (`serve`), its setup (`setup`), the web app's one-time link (`url`, `open`), how much waits (`status`), and the
  `openapi` subcommand. Embeds the web app. Depends on `api`, `service`, `store` and `graph`.
- `crates/testing`: what the tests share: a clock and item keys that a test chooses, the services on a new database, and
  a new graph. Only tests depend on it.
- `../crates/local`: what the local servers of Grove's extensions share. `api` serves HTML
  blocks with it, and `grove-upheap` the web app and the one-time codes.
- `../crates/pages`: plain text work with no IO, with which `domain` finds a document's blocks.
- `web/`: React + TanStack Query client, with types generated from `openapi.json`. What renders a document (Markdown,
  diagrams, HTML blocks) and the theme's tokens are in the root's `web/shared/`, shared with the other web apps.

Build, run and check commands are in [README.md](README.md).

## Docs

Upheap's docs are in this repository's `docs/`, beside the others: the user's guide in
[docs/user/upheap/](../docs/user/upheap/README.md), and for us [docs/dev/upheap/](../docs/dev/upheap/README.md), which
indexes them. Read [engineering-principles.md](../docs/dev/upheap/engineering-principles.md) before writing code.
**Must follow.** Where code and principles disagree, fix one of them.
[architecture.md](../docs/dev/upheap/architecture.md) explains how it's built and why, and
[decisions.md](../docs/dev/upheap/decisions.md) records the few choices that are costly to reverse. The repository's
own rules for docs (in the root CLAUDE.md, and the tracker in `docs/dev/work/README.md`) apply; besides them:

1. **One home per fact.** What code or a generated file states, no doc repeats: endpoints are in `openapi.json`,
   error codes in `crates/api/src/error.rs`, the schema in `crates/store/src/schema.sql`, the commands to develop and check in
   README.md. Docs explain mechanisms and reasons, and link to the rest. The code is the main documentation and
   architecture.md a reference: most changes don't touch it, and none adds an implementation detail to it.
2. **product.md and decisions.md hold the core only.** product.md takes a promise to a user, stated as an outcome,
   that only a product change could break: not how a screen behaves, an edge case or an error state. decisions.md
   takes a choice that had a real alternative someone would propose again, is costly to reverse, and has a reason
   the code can't show. The rest belongs in a design in `docs/dev/work/`, ux.md, architecture.md, a code comment or
   the pull request's description. When in doubt, leave it out.

## Interface changes

Before building a significant change to the web app's design, on wide screens or on a phone, make a mockup and
wait for the owner to approve it. The mockup is an Upheap document on the item the change belongs to, each screen
in a fenced block with the info string `html` (`upheap doc add`), and the owner approves it in that document's
review (`upheap question doc-review`). This holds for a session with a person in it and for an agent run alike;
mockups don't go in Claude Docs or a canvas. Significant means a new kind of page, new data on a layout used
many times a session (the list row, the item, Waiting for me), or a change to how a core workflow goes on screen.
Small fixes, copy and changes that follow an approved design or an existing pattern don't need one. Once the
mockup is approved, the design doc or ux.md records what was agreed, and the mockup isn't linked from the repository.

## Git

The root CLAUDE.md's rules for git apply.
