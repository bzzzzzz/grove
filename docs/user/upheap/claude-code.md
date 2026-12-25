# From Claude Code and Copilot CLI

The `upheap` plugin has an agent that you talk to use your list: it knows when to look there, when to add something and when
to leave it alone, and has skills to add items, report status and do the next one. It works through the `upheap` command,
which must be [installed and signed in](README.md).

In Claude Code:

```
/plugin install upheap --marketplace bzzzzzz/grove
```

For GitHub Copilot CLI, in a terminal:

```
copilot plugin marketplace add bzzzzzz/grove
copilot plugin install upheap@grove
```

If you have the plugin from Upheap's own, older repository, uninstall that one first.

## What a session is told

When a session starts, a hook prints a page of rules and what `upheap heap list` prints: your heaps, with how much is open
in each. When `upheap` is missing or not signed in, or its server doesn't answer, it prints nothing.

The rules, in short:

- **Look there** when you name an item or ask about your list, or when what you ask for may be an item already.
- **Record on the item** what was decided, made and left, when the agent works on one.
- **Add an item** when you want something done or remembered later. What only the agent thinks should be done, it offers
  first.
- **Leave it alone** for what is finished in the conversation, for facts with nothing to do about them, and for work that a
  project tracks elsewhere.
- **Only when you ask** does it close an unfinished item, rank by hand, send an item to an agent, or change a heap or a tag.
- **Your list is private:** it goes in no commit, pull request or search.

## The skills

The agent uses them by itself when they fit, and you can type them:

- `/upheap:add` adds notes, tasks and reminders, and a new heap when you ask for one.
- `/upheap:status` says what is in progress, what waits for you, and what is next and why.
- `/upheap:do-next` takes the next item, or the one you name: a note gets its context and becomes a task or stays a note; a
  task gets done, or part of it, or you're told how when an agent can't.

`status` and `do-next` take a heap (`/upheap:status ada/tasks`) or `all`.

## What the agent gets to see

The names of your heaps go to the model's provider in every session, and so does each item that the agent reads. This holds
also when the graph that Upheap keeps them in has `models = "local"`: the hook doesn't check that, so don't install the
plugin for such a list.

These skills run in your own session, where you see what the agent does. An agent loop (`upheap work run`) runs one with
nobody watching: read [What a run can reach, and who can steer it](agents.md#what-a-run-can-reach-and-who-can-steer-it)
before you start one. The hook is silent there.

The plugin is in [plugins/upheap](../../../plugins/upheap).
