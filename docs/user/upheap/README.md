# Using Upheap

For someone using Upheap from the command line, alone or with agents: from nothing to a ranked list, and then to
an agent working it. It needs the local server, `grove upheap serve`.
The web app explains itself, so nothing here walks through its screens.

## 1. Install

`upheap` talks to the server over its API, and `grove upheap` is the server. [Grove.app](../../../README.md#try-it) carries both: Settings › Install
the grove command links `grove` and `upheap` into `/usr/local/bin`. Without the app, from a checkout of this
repository:

```sh
cargo install --path crates/grove
cargo install --path upheap/crates/grove-upheap
cargo install --path upheap/crates/cli
```

A `grove-upheap` built this way has no web app in it unless `upheap/web` was built first (`pnpm install`, then
`pnpm run build` there); the API and the command line work either way.

## 2. Sign in

The tasks are files in a graph: `~/Documents/Tasks`, which `grove upheap setup` makes, or one you have, named with
`--graph`. They are all in one folder of it, `Tasks`, or the name you give with `--folder`, so they can be beside your
other notes, which Upheap leaves alone. Run it again with another `--folder` to rename it.

`grove upheap setup` points `upheap` at the local server and keeps its token in the keychain, so `upheap` is signed in
on the machine that runs the server. The web app is opened signed in with `grove upheap open`, and
`grove upheap open --path /waiting` opens a page of it. `grove upheap url`, with the same `--path`, prints the link
instead: it works once, within a minute, and signs in whoever opens it, so don't share it. `grove upheap status` prints
how many things wait for you. On any other machine, use a personal token: [tokens.md](tokens.md).

## 3. Pick a heap

A heap is one ranked list. You have one from the start, named after the folder: `tasks`.

```sh
upheap heap list
upheap heap add "Website"
upheap heap use website          # the default for the commands that follow
```

That default is the command line's own. The web app has its own default heap, which you set in the heap's Settings.

The first heap is the root, named after the folder (`--folder`), and every other heap sits under it, down to 16 levels;
there can be up to 1,000 heaps, archived ones counted. A new heap goes under the root unless you name a parent:
`upheap heap add "Runbooks" --parent infra/ops`, or `upheap heap edit infra/runbooks --parent infra/ops` for one that
exists. The root can't be renamed there, archived or put under another heap.
`upheap heap list` shows each heap under its parent and marks the root, and `upheap heap show` names its parent and the
heaps under it.
In the web app you set the parent in the heap's Settings, under General, and a heap's Open list starts with the
heaps under it. `upheap item list infra/ops --children direct` lists the heap together with the items of the heaps
directly under it, ranked by your heap priorities, each of theirs marked with its heap.
In the web app, the same is Filters → Show → "Heaps under it", and a row's heap name there, as on All items, opens
that heap's own list.

`upheap heap archive infra/ops` makes a heap read-only. One with active heaps under it is refused, naming them, until
you add `--with-descendants`, which archives them too. `upheap heap unarchive` makes it writable again, with the heaps
that went with it. The web app asks first before archiving a heap that has heaps under it, and archives them with it.
Archiving takes back any turn an agent has in those heaps,
and unarchiving doesn't hand it back.

## 4. Put everything in

Add items as they come up, each with how much it's needed and whatever else you know. Only the title is required.

```sh
upheap item add "Rotate the staging certs" --need expected --effort s --due next-week
upheap item add "Order the new certificate" --task --step "Order it" --step "Install it"
upheap item add "Renew the domain" --reminder 2027-03-12   # out of the list until that date
```

A note is a thought or a piece of work, a task is work with a checklist, and a reminder stays out of the list
until its date.

## 5. Read the ranking

```sh
upheap item list                 # the heap, most important first, with why each item is where it is
upheap item list --all-heaps     # every heap you can use, in one list
upheap item show k3x9a
```

The top is what matters now. Each line says what put the item there. What the ranking weighs, and how to move an
item when you disagree with it, is in [ranking.md](ranking.md).

## 6. Work the list

```sh
upheap item start k3x9a
upheap step tick k3x9a.1
upheap item block k3x9a --reason "Waits for the vendor's quote"
upheap item done k3x9a
```

Nothing is deleted: work that won't happen is closed as won't do, and a closed item can be reopened for a week.

## 7. Hand work to an agent

An agent tool you already have, Claude Code or GitHub Copilot CLI, can prepare your notes and do your tasks on
your own machine. It asks you when it needs you and waits for your review before anything is closed.

```sh
upheap work run --tool claude --root ~/agent-runs
upheap item send k3x9a           # this item, one step further
upheap question reply k3x9a.q1 --pick Internal
```

The setup, what a run may do and the flags are in [agents.md](agents.md).

## More

| To | Read |
| --- | --- |
| See every command and flag | `upheap --help`, `upheap <command> --help`, or `upheap guide show` for all of it in one read |
| Understand why an item ranks where it does | [ranking.md](ranking.md) |
| Run an agent loop | [agents.md](agents.md) |
| Run agents in a container or on another machine | [workers.md](workers.md) |
| Use the CLI on a machine with no browser | [tokens.md](tokens.md) |
| Use Upheap from a conversation in Claude Code or Copilot CLI | [claude-code.md](claude-code.md) |
| Look up the config file, the environment variables or the exit codes | [reference.md](reference.md) |
