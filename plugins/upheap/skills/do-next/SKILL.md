---
name: do-next
description: >-
  Works on an item in Upheap, the person's ranked todo list, through the `upheap` command-line tool, with the person in the conversation: the top one that isn't started, or the one they name. Works a note out into its context and decides whether it becomes a task; does a task or a part of it, or tells the person how when an agent can't; and records progress on the item. Use when the person asks to do or continue something from their list ("do the next thing on my list", "work on k3x9a", "continue the upheap task") or names Upheap in such a request. Do not use for other work they ask for directly, and do not use to only add items or report status.
argument-hint: "[item | team/heap | all]"
---

# Do an item in Upheap

$ARGUMENTS

Move one item forward. Talk to the person here, and record in Upheap what has to outlast the conversation: afterwards, the
item alone tells the next reader where things stand.

## 1. Know the tool

Run `upheap guide show`, unless you have read it in this session. Where it differs from this skill, the guide is right. If
a command fails, stop and say what to do: not found, Grove.app installs it (Settings › Install the grove command); exit 4,
they run `grove upheap setup`; exit 5, they run `grove upheap serve`; exit 6, pass on the message.

## 2. Pick it

The item they named, or else the first open one in `upheap item list --heap <heap>`, or in `upheap item list --all-heaps`
when no heap was named and this conversation isn't about one. Pass over, and say so in a line:

- What is in progress, unless they asked to continue: it may be under way elsewhere.
- What waits for their answer. Tell them the question. If they answer now, record that with `upheap question reply` and
  take it.
- What an agent has (a `Turn:` line in `upheap item show`), and what is blocked.

Read `upheap heap show <heap>` for how work is done there, and `upheap item show <item>` in full. Say what you picked and
why, run `upheap item start <item>`, and begin without waiting for a go-ahead.

If you stop with no work under way on it, put it back with `upheap item reopen <item>`.

## 3. A note: work it out

1. Collect what bears on it: related items, the files and links it names, this conversation. Ask only what you can't write
   it down without.
2. Write its context with `upheap item edit <item> --context-file <file>`: what it is, why it matters, what is known, and
   what is still open. Keep their words, and mark what you inferred as an assumption.
3. Decide, or ask if the choice is theirs:
   - **A task,** when a result is wanted and you can say what done looks like: `upheap item to-task <item>`, "Done when" in
     the context, and a step for each part that is known.
   - **Still a note,** when nobody has decided on it.
   - **Closed,** when nothing is left to do (`upheap item done <item>`), or they say that it won't happen
     (`upheap item wontdo <item>`).
4. Set `--stage with_context`, or `--stage defined` for a task with its steps and no open question. Report, and go on to do
   it only if they say so.

## 4. A task: do it

1. **Is it defined?** If its context doesn't say what done looks like, settle that first, as for a note.
2. **Can you do it?** What needs their hands, accounts, money or judgment is theirs. Prepare what you can, such as a draft
   or the right form, tell them the steps, put those on the item, and open `upheap question request` for it.
3. **Do it the way it is done here:** by the heap's context, the project's own instructions, and the skills in this session
   that fit.
4. **Record as you go,** since a session can end without warning. Tick each step (`upheap step tick`), add the ones that
   turn up, and comment (`upheap comment add <item> --file <file>`) on what is done and where, what you decided and why, and
   what is left. Rewrite the context only when the task itself has changed.
5. **Ask here** when a call is theirs, and record the answer as a comment. If they can't answer now, use
   `upheap question ask` and stop that part.

Get a go-ahead here before anything that reaches other people or can't be undone: sending, publishing, merging, deleting,
paying, changing what is live. Its place on the list isn't one. New items are only for what they agreed to; offer the rest
in your report.

## 5. Leave it in the right state

- **Done:** what done looks like is met, and so is what the heap's context asks. `upheap item done <item>`.
- **Waiting for a person,** such as for a review: leave it in progress, with a comment that has the link, and
  `upheap question request`.
- **More is left:** leave it in progress, with a comment that says what is next.
- **It can't go on:** `upheap item block <item> --reason "<what it waits for>"`, or `--by <item>`.

## 6. Report

The key and title, what you did, with links, its state now, and what waits for them. Then name what is next in one line, and
stop: one item at a time, unless they asked for more.
