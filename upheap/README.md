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

Upheap is built and tested with the rest of the repository, by Bazel: [Building Grove](../docs/dev/building.md). From the
repository's root:

```sh
bazelisk test //upheap/...                          # everything of Upheap, with its web app in a browser
bazelisk test //upheap/crates/api:teams_test        # the tests in crates/api/tests/teams.rs
bazelisk run //upheap/crates/cli:upheap -- --help   # the command line from source
```

The server on a throwaway graph, in a throwaway HOME, with the web app's dev server. It is run by `grove`, and the table in
the configuration has `grove` run it outside a graph.

```sh
pnpm install && bazelisk build //packaging:programs
export GROVE_UPHEAP_TOKEN=dev-token PATH="$PWD/bazel-bin/packaging/programs:$PATH" HOME=$(mktemp -d)
mkdir -p ~/.config/typed-graph && printf '[upheap]\ngraph = "~/Tasks"\n' > ~/.config/typed-graph/config.toml
mkdir ~/Tasks && grove init ~/Tasks && grove upheap serve
(cd upheap/web && pnpm run dev)         # in another terminal: http://localhost:5173, proxies /api to the server
```

The CLI's tests write each test's database to a graph and rebuild it (`crates/graph`), with the `grove` that Bazel gives
them. They skip it on a MySQL or Postgres server (`TEST_DATABASE_URL`).

Advisories, after `cargo install --locked cargo-deny`: `cargo deny check advisories sources` and
`pnpm audit --prod --audit-level=moderate`.

The tests use in-memory SQLite. To run the store and API suites on MySQL or Postgres, point
`TEST_DATABASE_URL` at a server (no database name; each test creates its own):

```sh
docker run -d --rm --name upheap-test-mysql -e MYSQL_ROOT_PASSWORD=root -p 127.0.0.1:3307:3306 mysql:8.4
TEST_DATABASE_URL=mysql://root:root@127.0.0.1:3307 bazelisk test --test_env=TEST_DATABASE_URL //upheap/crates/store/... //upheap/crates/api/...
docker stop upheap-test-mysql

docker run -d --rm --name upheap-test-postgres -e POSTGRES_PASSWORD=postgres -p 127.0.0.1:5433:5432 postgres:17
TEST_DATABASE_URL=postgres://postgres:postgres@127.0.0.1:5433 bazelisk test --test_env=TEST_DATABASE_URL //upheap/crates/store/... //upheap/crates/api/...
docker stop upheap-test-postgres
```

Each test's database is a copy of `upheap_test_template`, which the run migrates first and keeps on the server. After
editing a migration that the template already has, start a new server, or drop that database.

After changing the API, regenerate the spec and the TypeScript types, and commit both: `bazelisk run //upheap:api`.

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
../plugins/upheap the plugin for Claude Code and Copilot CLI: a hook with rules, and skills, through the CLI
```

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT), at your option.
