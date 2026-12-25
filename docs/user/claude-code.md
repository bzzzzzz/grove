# From Claude Code

The `grove` plugin has Claude Code use your graphs: it looks things up there when a task touches something you keep, and
puts a fact there when it finds one worth keeping. It works through the `grove` command, which must be installed, newer than
0.2.0, and have a graph in [its configuration](grove.md#the-service).

```
/plugin install grove --marketplace bzzzzzz/grove
```

## What a session is told

When a session starts, a hook prints a page of rules and what `grove graphs --folders` prints: the names of your graphs,
and the folders at the top of each with their descriptions. So good descriptions are what makes Claude look in the right
place. Without `grove`, or with no graph that may be read, it prints nothing.

The rules, in short:

- **Look there** without being asked, when a task touches something the folders cover.
- **Keep a fact there** only when it is about a thing the graph has, or has a folder for; somebody will look for it after
  the conversation, in days or in years; it makes sense where it sits in the graph; and there is no better place for it.
  What explains code stays in the code.
- **A memory is welcome** on the same terms, such as why you decided something or what you learned from it.
- **Something short-lived** needs a folder meant for it and a way to end, such as a status.
- **Never** what nobody will look for later: how far a session got, or a summary of it.
- **Your graphs are private,** also that they exist: Claude names them in no commit, pull request or search. One that is
  published, as a website or in a public repository, may be named and linked to.

Claude adds such a fact without asking, says so, and it is marked as an agent's until you confirm it. It asks before it
makes a type, a field or a folder at the top, and before it moves or deletes.

## The skills

Claude uses them by itself when they fit, and you can type them:

- `/grove:find` finds something and follows its links.
- `/grove:add` adds a record or corrects one.
- `/grove:setup` makes a graph from files and notes you have: it looks at their names, proposes folders, types and links,
  and after you approve builds the graph and brings things in, one area at a time.

## What Claude gets to see

The names and descriptions of your graphs' top folders go to Anthropic in every session, and so does each record that
Claude reads. For a graph with `models = "local"` in the configuration, only its name and folder are told, and Claude is
told not to read it. Nothing stops it by force: Claude Code can read any file that you let it read. To rule it out, deny
the folder in Claude Code's own settings:

```json
{ "permissions": { "deny": ["Read(~/Documents/Private/**)"] } }
```

That covers Claude's file tools, and not every command it may run in a shell.

The hook is silent in an agent that Upheap or an extension of `grove` runs.

The plugin is in [plugins/grove](../../plugins/grove).
