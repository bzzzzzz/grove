# Upheap on a graph

This designs Upheap as a part of this project: the owner's tasks become records in a typed graph, a small server on the
Mac serves them, and Upheap's own command line, its agent loop and a cut-down version of its web app work against that
server as they work today against Upheap's. Nothing of Upheap's accounts, teams or database comes along. It is stage 4
of [the local service and the classifier](service-design.md), and follows the pattern the
[Telegram bot](telegram-design.md) set for an extension the service keeps running.

## Background

A **typed graph** is a folder of ordinary files in which each file and folder is a **record** with a name, a type,
fields and links. The command-line tool `grove` reads and writes graphs; a change it applies can name the **revision**
of a record as it was read, and is refused if the record changed since. An **extension** is a program `grove-<name>`
that knows a graph only through `grove`. The **service**, `grove serve`, runs from launchd at sign-in, runs each graph's
extensions when it changes, and keeps one extension running all the time: the Telegram bot, `grove-telegram`. Grove.app,
the Mac app for quick capture, carries `grove` and its extensions, and builds from this repository.

**Upheap** is a ranked todo list whose agents do the work in it, in a repository of its own. A
**heap** is a list with a context, in a tree of heaps; an **item** in it is a note, a task with steps, or a reminder,
with how much it is needed, a rough size, an impact and a due date. The server ranks each heap and says why each item
is where it is. An agent takes an item from one **stable state** to the next (a note as written, a note with its
context, a defined task, done) and hands it back; a **question** on an item holds it for the person's answer; a finished
task is closed only when the person approves the review the agent asked for. A **document** is what an agent or the
person publishes to an item, such as a design: Markdown text in versions that never change, which the person comments
on block by block and reviews on its own page; it can also carry images, charts and mockups in HTML.

The **agent loop**, `upheap work run`, runs on the person's machine: it claims the next item, starts Claude Code or
GitHub Copilot CLI with a **brief** (fixed instructions, the contexts of the heap and the heaps above it, the item and
the person's comments), keeps a working folder per item between runs, stops a run that goes silent, waits out a usage
limit, and after each run starts a short **review pass** that files what the run had to dig for as tasks for the
contexts and docs.

Upheap is built for teams that host it. Of its HTTP API's 138 endpoints, 71 are under a team, 23 are the signed-in
person's, 13 are the agent loop's, and the rest are sign-in, operators, invites and Jira. Its code is a Rust workspace
of 214,000 lines with tests, and a React web app of 53,000. The server reaches its database (SQLite, MySQL or Postgres)
through one layer of 40 modules, and the command line, the web app and the agents know only the HTTP API, whose request
and response types are one crate, `api-types`. The command line's tests run it against the real API router. Its docs
hold the product's rules (`docs/dev/product.md`), its interface (`docs/dev/ux.md`), its decisions and architecture, the
user guides for agents and ranking, and three Claude Code skills (`upheap:add`, `upheap:status`, `upheap:do-next`).

Here, the owner is the only user.

## The problem

The owner's agents need a server to take their work from, and the only one is a hosted, multi-person service, too
much to run for one person. Most of what it does is for people working together: accounts, roles, invites, holds on an item
against teammates, mail, an audit log, Jira. Moving it onto a graph as the service's design first had it, by splitting
the server so that teams could keep hosting it on a database while a graph stood behind its storage, means a second
store beside those 40 modules, and repairing what a crash leaves between the two, for every team feature too.

## The goal and the scope

**Long term:** most of a person's data lives in graphs, and agents work from it. **This project** moves the least of
Upheap that keeps the owner's agents working consistently from their tasks, and its web interface, into
this repository, with the tasks in a graph. **Short term:** the loop takes the owner's items through to done from a
graph.

In scope:

- Heaps, items, steps, questions, comments, tags and runs as records in a graph, ranked as Upheap ranks them.
- Text documents: Markdown in versions, with comments on its blocks and the review answered on its page, kept as
  records beside their item, so that another extension can read them.
- A server on the Mac that answers the part of Upheap's API the command line and the kept web pages use, run by the
  service.
- Upheap's command line and agent loop, whole, the review pass included.
- The web app, cut to what one person needs: heaps and items, documents, what waits for the owner, the agents,
  activity and the ranking's settings.
- A token for the owner, and a token per run that lets an agent write only its own item and what it makes from it.
- Upheap's docs and guidance that still hold: the product's rules, the interface, the agent guides and the three skills.

Out of scope for now:

- Charts in documents (later).
- A window in Grove.app that hosts the web app (later).
- Jira (later: an extension of its own over the same records, talking to no other extension).
- Custom parameters and saved views (later, if missed).

Out of scope for the project:

- Anyone but the owner: accounts, teams, roles, invites, sign-in, mail and notifications by mail.
- Hosting Upheap for others.
- Upheap's audit log; the graph's history is git's.
- Moving tasks from an Upheap server into a graph.

Accepted risks:

1. **A token doesn't stop an agent that is determined.** Agents run as the owner, so one with a shell can read the
   Keychain or change the graph's files directly. Run tokens stop mistakes and steering through text in a task, which
   is what Upheap's run variable does today, with less to get around. A separate macOS user for the loop is what stops
   more, as Upheap's agent guide already says.
2. **The graph's files can be changed past the server's rules,** by an editor, the classifier or a sync: an item
   can be given a state that may not follow its last one, or changed while an agent holds it. It is worth it for tasks
   that are ordinary files. The server checks each record when it reads it and treats one it can't read as the owner's
   to fix, as `grove check` does.
3. **Teams stay in the API's shape.** The kept clients call paths under a team, so the server answers for one implicit
   team that means nothing. It is worth it to keep the clients nearly unchanged; the paths can shrink once they are
   ours to change.
4. **The command line comes whole, with commands nothing answers,** such as signing in to a server, teams and Jira. They
   fail with the server's refusal until they are cut, which is worth it to move the loop without rewriting it.
5. **What the database holds and the records don't is lost at a restart.** Every table the kept features need is
   written to the graph, but a column missed in that mapping would read back empty, silently. It is worth it to keep
   Upheap's logic and tests whole. A test rebuilds the database from the records after each of the command line's
   tests and compares the two, so a missed column fails a check.
6. **The code moves in large and is cut after,** so for a while the repository holds Upheap's features for teams,
   which nothing here uses. It is worth it so every step builds and passes Upheap's own tests; the removals follow,
   one feature at a time.

## Why now

Grove and the Telegram bot, stages 2 and 3, are built, and this is stage 4 of
[the service's design](service-design.md): the first that puts work, not only captures, in a graph; agents reading the
graphs over the network (stage 5) and proposing changes (stage 6) build on the records and tokens it brings.

## What it gives

- "Hand a task to an agent, and see it come back defined, asked about or done."
- "What should my agents and I work on next, and why is this higher?"
- "Answer what an agent asks, and review its work and the documents it writes, in the web app I know."
- "Keep my tasks as files beside the rest of my data."

It isn't a team tool, a hosted service or a project tracker for others.

We'll know it worked when the owner's items reach done through the loop from the graph, and by the share of runs that
end at a stable state rather than failing or stuck, with its baseline taken on the first two weeks of use.

## How it's built

Rust and TypeScript, in this repository. Upheap's code comes in as a workspace of its own, `upheap/`, beside this
one's: its crates keep their own versions of the libraries they share with `grove`, and nothing in it links `grove`'s
crates. It is then cut down to one person. The server becomes an extension, `grove-upheap`, which the service keeps
running and which serves the API and the web app on localhost. The command stays `upheap`, since agents and the skills
call it by that name.

The server keeps Upheap's own logic for items, ranking, turns, runs and documents, on the database layer it was written
for, with SQLite held in memory. That database is only an index of the graph. At the start, and whenever the graph
changes from outside, it is rebuilt from the graph's records; after each change the server makes, the records that
differ are written back through `grove apply`. The graph is the truth: deleting the database loses nothing but sign-ins
and the activity feed, which are kept in memory only.

Departures:

- **From the service's design:** it has Upheap's server split, with its data in a graph and its worker, web app and
  command line left talking to the same server, for other teams too. Here nothing is split: the whole of Upheap that
  one person needs is taken into this repository, and the graph stands where its database stood.
- **From this brief's first reading:** it had a new, small server written against the graph, taking the logic of turns
  and claims from Upheap. The kept part of the API is about 75 calls over some 15,000 lines of Upheap's service logic,
  and writing that again would be the largest and least certain part of the work, so the logic moves instead, with its
  tests.
- **From Upheap's product:** it keeps the rules for items, ranking, stable states, questions, reviews, documents and
  the loop, and drops everything that is about more than one person. One person and one team are made when the server
  starts, and every check of a role passes for them.
- **From the extensions' pattern:** like the bot, `grove-upheap` runs as long as the service does. Unlike the
  classifier, it reads the graph whole at its start and keeps it in memory, and the person reaches it through its own
  clients, not through `grove`.

It depends on:

- **One server writing the graph's tasks.** Claims and every other change are serialized by the database in memory, as
  they are in Upheap today; a second server on the same graph would overwrite the first's changes. The service starts
  one, and `grove upheap serve` refuses to start beside another, by a lock file, `.typed-graph/upheap.lock`, in the
  graph's working folder.
- **`grove apply` and `grove tree`,** to write the changed records and read them all.
- **The Keychain** keeping the owner's token, through `grove secret`, as it keeps the bot's.
- **Claude Code and GitHub Copilot CLI** as Upheap's loop supports them today.

## Concepts

From [the model](model-design.md) and [the service](service-design.md):

- **Graph, record, type, revision:** as in Background.
- **Extension, service:** as in Background.

From Upheap:

- **Heap, item, note, task, reminder, step, question, need, document:** as in Background.
- **Stable state:** where an agent counts its part done and the item is the owner's again.
- **Turn:** an agent's hold on an item from one stable state to the next.
- **Run:** one start of the agent tool on an item, with its end, its cost and its log.
- **Agent loop, brief, review pass:** as in Background.

Its own:

- **The local server:** `grove upheap serve`, answering Upheap's API over the graph, on localhost only.
- **Owner token:** what the command line and the web app use to reach the local server; the web app gets in through a
  one-time link opened from the command line.
- **Run token:** what a run gets instead of the owner token, which lets it write its own item and what it makes from
  it, and nothing else.

## What comes from Upheap

The handover is a move of code and docs out of Upheap's repository, and this is what moves.

| From Upheap | Here |
| --- | --- |
| `crates/cli` | Whole; its tests run against the local server once it answers |
| `crates/api-types` | Whole: the contract between the clients and the local server |
| `crates/domain` | Whole at first, since `api-types` uses most of it; then cut with the features it serves |
| `web/` | The kept pages, the components they use and their tests |
| `crates/server`, `api`, `service`, `store` | Moved, then cut to one person; `server` becomes `grove-upheap`, and `store` runs on SQLite in memory, rebuilt from the graph |
| `crates/jira`, `crates/mail` | Moved with the rest, then removed with the features that use them |
| `docs/dev/product.md`, `ux.md`, `decisions.md` | The parts about what is kept, as the rules of this design and its interface |
| `docs/dev/engineering-principles.md` | Its project rules that hold here, set beside this repository's |
| `docs/user/agents.md`, `ranking.md`, `claude-code.md`, `reference.md` | The user guide, in this repository's README and docs |
| `plugins/upheap` (the three skills) | Whole, pointed at the local server |
| Sign-in, operator, mail, SSO and Jira docs | Left behind |

## Golden path

1. **Set it up.** `grove upheap setup` makes the tasks' graph if it isn't there (`~/Documents/Tasks` by default), names
   it in the configuration's `[upheap]` table, makes the owner's token and keeps it in the Keychain, and points the
   command line at the local server.
2. **Run it.** The service starts `grove upheap serve` once setup is done. `grove upheap open` opens the web app, signed in.
3. **Add and rank.** Heaps and items are added in the web app or with `upheap item add`, and ranked as in Upheap.
4. **Hand over.** `upheap work run` claims the next item sent to an agent, runs Claude Code on it with a run token,
   and after the run, the review pass.
5. **Answer and review** in the web app: what the agent asked, the documents it wrote, the review it asked for.
6. **Find it as files.** Each heap is a folder of the graph, each item a Markdown file in it, which Obsidian and `grove`
   read as any other record.

## The graph's layout

The records are the stored format, so this is what is costly to change later.

| Upheap | In the graph |
| --- | --- |
| The root heap | A folder in the graph's root, which the person names (`folder` in `[upheap]`, `Tasks` by default), so the tasks can be beside anything else the graph holds; what else is in the graph is left alone |
| A heap | A folder in it, named by the heap, nested as the heaps are; its index file `<heap>/<heap>.md` holds the heap's fields at its top and its context as the text |
| An item | A Markdown file in its heap's folder, named by its title (with its key added when two titles meet), type `note`, `task` or `reminder`; its fields at its top, its context as the text |
| Steps, questions and replies, comments, turns, runs, tags on an item | Groups in the item's fields, `many` where there are several |
| A heap's tags and weights | Fields of the heap |
| A document | A folder `<heap>/Documents/<item key>/<document>/`, each version a Markdown file `1.md`, `2.md`, with its block comments in its fields |
| An item's image | A record `<heap>/Documents/<item key>/Images/<sha256>.<ext>` (`png`, `jpg`, `gif` or `webp`), type `upheap_document_image`, the bytes its content and its fields the row's other columns; written once and never changed |
| Agents and the heaps they take work from; the one team, its tags and the owner | Fields of the graph's root record. Grove 0.2.0 kept the team as a folder around the root heap: such a graph is converted at the server's next start |
| Sign-ins, tokens, notifications, the activity feed | Not in the graph: in memory, or the Keychain; the hashes of the tokens made on the Account page, in a file, so they outlive a restart |

Every record carries Upheap's id, so a renamed file is the same item. Fields are written in Upheap's own names, in
snake_case, as the graph's metadata writes any field.

## Stages

Stage 1 is the move, in pieces; each piece leaves both workspaces building and every check passing. All six are
built. Upheap's docs that hold are in this repository's `docs/`: the user's guide in `docs/user/upheap/`, and
its product, ux, architecture, decisions and engineering principles in `docs/dev/upheap/`.

1. **Upheap's code in `upheap/`,** unchanged: its crates, its web app, its skills and its docs, with its checks in CI.
2. **The graph as the store:** the database in memory, rebuilt from the records and written back to them, with the
   test that compares the two.
3. **One person:** `grove-upheap` with `serve`, `setup` and `open`, the owner and the team made at the start, the
   owner's token, the web app's one-time link, and the service keeping it running.
4. **Run tokens:** a claim gives the run a token of its own, which the loop hands the agent in place of the owner's.
5. **The cuts:** Jira, mail, sign-in by password and SSO, SCIM, operators, invites and teams, custom parameters, saved
   views, and the Data page, each with its code in the server, the command line and
   the web app, its tests and its docs.
6. **Carried and told:** Grove.app carries `grove-upheap` and `upheap`, the README tells the setup and the loop, and
   Upheap's docs that hold are merged into this repository's.

The way back at any point: turn the `[upheap]` table off and the graph is still ordinary files; nothing else reads
them.

## Parked

Thoughts from lower levels, kept for the pieces that will need them:

- The activity feed could be kept in the graph, as a log per heap, if missing it after a restart hurts.
- The team in the API's paths can go once the clients are ours to change.
- Code that only another person reached is left where it was unreachable but not named by a cut: the banner for an
  item held by someone else's agent, moves between teams, marks for other authors. It can go in a later sweep.
- Ranking still reads custom parameters, which nothing can set any more; a sweep can make ranking stop reading them.
