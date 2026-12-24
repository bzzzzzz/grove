# Upheap

A context for a person and their AI agents with more work than they can keep track of. People and agents both
lose the details: a person forgets, and an agent starts each session knowing nothing. Upheap is where the work is
written down. A project is a heap with its own context, heaps nest into a tree of subprojects, and each item says
what it is and what it waits for.

- **For people** it is structured reminders. The tree shows how the work is grouped, blockers show what depends on
  what, and the ranking shows what is really a priority: an item goes in with how much it's needed and a rough size,
  impact and due date, and Upheap ranks everything, says why each item is where it is, and keeps the ranking current
  as time passes.
- **For agents** it is focus with a direction. An agent takes one item at a time, the highest-ranked of those you
  handed it, with the context of its heap and of the heaps above it. So it works on one small problem, knows what
  surrounds it, and knows what done means. When it needs you it leaves a question on the item, and it asks for a
  review instead of closing its own work.

`grove upheap` serves the API and the web app for one person, on a graph, and the `upheap` command-line client does
everything the web app does.

## Try it

Four steps take you from nothing to an agent working your list. It takes some setup: a server to start, and a context
to write for each project. What you put in is what you get back. The more of your work is written down, the more
the ranking and the agents have to go on.

**1. Start the local server.** `grove upheap setup` makes the graph, keeps your token in the Keychain and points the
`upheap` command line at the server; `grove upheap serve` runs it, and `grove upheap open` opens the web app, signed in:

```sh
grove upheap setup
grove upheap serve              # leave it running, or let the service run it
grove upheap open
```

**2. Check the command line** (Grove.app installs it; without the app, see the user's guide). It was pointed at the
server by setup:

```sh
upheap heap use personal        # your first heap
```

**3. Start an AI worker.** It runs an agent tool you already have, signed in, on your own machine: Claude Code
(`--tool claude`) or GitHub Copilot CLI (`--tool copilot`). Leave it running in its own terminal:

```sh
upheap work run --tool claude --root ~/agent-runs
```

**4. Add things,** in the web app or from the command line, and send them to the agent:

```sh
upheap item add "Rotate the staging certs" --need expected --effort s --due next-week --send
upheap item list                # the ranking, with why each item is where it is
```

The worker picks the item up, and the list shows that the agent has it. When it has a question, or work for you to
review, it shows under Waiting for me in the web app. In the web app, "Send to an agent" on an item does what
`--send` does.

For real work, give the heap a context first: where the repository is, how work is done and reviewed there, and
what finishing a piece means. That and the rest of the agent setup are in
[Working with agents](../docs/user/upheap/agents.md).

## Where to go next

- **Use it:** the [user's guide](../docs/user/upheap/README.md) goes from
  installing the CLI to an agent working your list, with pages on how the ranking works, the agent loop, personal
  tokens and the Claude Code plugin.

## Develop

```sh
# The server on a throwaway graph, in a throwaway HOME, with the web app's dev server. It is run by `grove`, built with
# `cargo build -p grove` at the repository root. The table in the configuration has `grove` run it outside a graph.
# The web app's packages install at the repository's root, an npm workspace with web/shared.
(cd .. && npm ci)
(cd web && npm run build)
cargo build -p grove-upheap
export HOME=$(mktemp -d) GROVE_UPHEAP_TOKEN=dev-token PATH="$PWD/target/debug:$PWD/../target/debug:$PATH"
mkdir -p ~/.config/typed-graph && printf '[upheap]\ngraph = "~/Tasks"\n' > ~/.config/typed-graph/config.toml
mkdir ~/Tasks && grove init ~/Tasks && grove upheap serve
(cd web && npm run dev)         # http://localhost:5173, proxies /api to the server
```

The CLI runs from source with `cargo run -p cli -- <command>`, and builds with `cargo build --release -p cli` (the
binary is `target/release/upheap`).

Checks:

```sh
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
(cd web && npm run typecheck && npm run lint && npm run format:check)
scripts/check-workflow-secrets.py   # after changing a workflow
cargo deny check advisories sources && (cd web && npm audit --omit=dev --audit-level=moderate)   # advisories, as the daily workflow runs them (cargo install --locked cargo-deny)
```

CI runs the same tests with [cargo-nextest](https://nexte.st) (`.github/workflows/ci.yml`), which runs the test
binaries in parallel. `cargo test` runs the same tests.

The CLI's tests write each test's database to a graph and rebuild it (`crates/graph`), which needs `grove`: run
`cargo build -p grove` at the repository root first, or point `GROVE_BIN` at one. They skip it on a MySQL or Postgres
server (`TEST_DATABASE_URL`).

The full `cargo test --workspace` builds about 170 test binaries and takes well over 10 minutes on a laptop. While
working, run the tests of what you changed, such as `cargo test -p api --test teams` or
`cargo test -p service --lib`. Run the full suite once at the end, in the background with its output in a file, then
look for `^test result` and `FAILED`. Don't start a second cargo command in the same checkout while it runs: they
share the build lock and the CPU.

End-to-end tests of the golden paths, in Chromium. Playwright builds the web app and starts the server on port 8139
with an in-memory database:

```sh
(cd web && npx playwright install chromium && npm run e2e)
```

The tests use in-memory SQLite. To run the store and API suites on MySQL or Postgres as CI does, point
`TEST_DATABASE_URL` at a server (no database name; each test creates its own):

```sh
docker run -d --rm --name upheap-test-mysql -e MYSQL_ROOT_PASSWORD=root -p 127.0.0.1:3307:3306 mysql:8.4
TEST_DATABASE_URL=mysql://root:root@127.0.0.1:3307 cargo test -p store -p api
docker stop upheap-test-mysql

docker run -d --rm --name upheap-test-postgres -e POSTGRES_PASSWORD=postgres -p 127.0.0.1:5433:5432 postgres:17
TEST_DATABASE_URL=postgres://postgres:postgres@127.0.0.1:5433 cargo test -p store -p api
docker stop upheap-test-postgres
```

Each test's database is a copy of `upheap_test_template`, which the run migrates first and keeps on the server. After
editing a migration that the template already has, start a new server, or drop that database.

After changing the API, regenerate the spec and the TypeScript types, and commit both:

```sh
cargo run -q -p grove-upheap -- openapi > openapi.json && (cd web && npm run gen:api)
```

## Layout

How it's built and why, and every other doc for someone changing the code, is indexed in
[docs/dev/upheap/README.md](../docs/dev/upheap/README.md).

```
crates/domain     pure logic: types, state machine, ranking, due labels, permissions
crates/store      SeaORM entities, migrations, repositories
crates/service    use cases: authorization, transactions, audit
crates/api-types  request and response types, shared by the API and the CLI
crates/api        axum routes, OpenAPI, sessions, problem+json
crates/cli        the upheap command-line client
crates/graph      the database mirrored to a typed graph (files read by `grove`), and rebuilt from it
crates/grove-upheap the `grove upheap` extension: the server on a graph for one person, with the web app embedded
web/              React app (TypeScript), generated API types only
plugins/upheap    the Claude Code plugin: skills that add items, report status and do the next one, through the CLI
```

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT), at your option.
