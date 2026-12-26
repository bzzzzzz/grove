---
name: add
description: >-
  Keeps a fact in the person's Grove graph, through the `grove` command-line tool: adds a record for a thing, a project, a trip, a book, a link or an idea beside others of its kind, or corrects and completes one that is there. Use when the person asks to save, note or record something in Grove or in one of their graphs, or when the work turns up a fact or a memory (a decision and its reason, a preference, a lesson) about something the graph already covers that somebody will look for after this conversation and that has no better home. Do not use for session notes, progress, tasks that a tracker keeps, memories that only help with the task at hand, or what belongs in code, docs or a tracker, and do not use to build a graph from existing files (grove:setup).
argument-hint: "[what to keep]"
---

# Keep it in the graph

$ARGUMENTS

A graph is the person's own record. A wrong or needless entry costs them more than a missing one.

## 1. Does it belong?

When the person asked for it, it does: go to step 2. When it is your own idea, all of these must hold.

- **It is about something the graph covers:** a thing that is there or has a folder for its kind. A memory about one, such
  as why it was decided so or what was learned from it, goes on that thing's record.
- **Somebody will look for it** once this conversation is over, in days or in years, and expect it there. What is
  short-lived also needs a folder meant for it and a way to end, such as a status. A task goes in through the tool that
  keeps tasks.
- **It has no better place.** Look for one: the code, a repository's docs, the tracker, the page the person edits. If there
  is one, the graph gets at most a record with a link to it under `sources`.
- **It is known,** from the person or from something you read. A guess isn't a fact.

If one doesn't hold, don't write, and don't explain at length why not.

In a graph that is public, as a website or a public repository, write only what may be read by anyone.

Never write a password, a key or a token. Papers with personal numbers, health, money or legal matters go in a graph meant
for them, if there is one, and only when the person says so. If a folder's description says something stays out, it does.

## 2. Find the place

1. Run `grove guide`, unless you have read it in this session. Where it differs from this skill, the guide is right.
2. **Search first,** by its name and by other names for it. When there is a record already, add to that one. Two records of
   one thing are worse than none.
3. **Read the graph's own rules:** a `CLAUDE.md` at its root or in the folder, and the folder's `description`.
4. `grove describe <folder>` prints the types and fields that hold there and what a new child would be.
5. **Look at two or three of its neighbours** with `grove get`, and do as they do: how they are named, folder or file, which
   fields are filled in, how long the text is, what language it is in.

No folder fits: ask the person where it goes, with the place you would pick. When they aren't there to ask,
suggest your place with `grove suggest --by claude`, which `grove guide` explains: it waits until they accept it.
Don't make a folder at the top, a type or a field without asking.

## 3. Write it

- **It makes sense in the graph,** without this conversation. Its place, the record it is on and its links are its context:
  lean on them, link to what it needs, and don't repeat what they say. No "as discussed", and real dates, not "last week".
- **Short.** What it is in the `description`, what can be asked about in fields, and text only for what is left.
- **Linked.** Use the link fields the place has, to what it is for, made with or grown from, when you know it.
- **Sourced.** `sources` says where the thing itself is, or where the fact came from.
- **Only what you know.** Leave a field empty over guessing it.

Use `grove apply --as agent`, first with `--dry-run`. For a record that is there, pass its `--revision`, and change only
what the fact changes: what the person wrote stays, unless it is what they asked you to correct. Then look at `problems`,
`broken` and each record's `missing` in the answer, and put right what you caused.

## 4. Say so

One line for each record: what you wrote and its path. What you wrote is marked as an agent's until the person confirms it.
Never confirm it for them.
