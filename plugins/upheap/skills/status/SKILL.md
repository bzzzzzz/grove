---
name: status
description: >-
  Says where things stand in Upheap, the person's ranked todo list, through the `upheap` command-line tool: what is in progress, what waits for them, and what is next and why, in one heap or in all. Read-only. Use when the person asks about their list or their work as a whole ("what's on my list", "what should I do next", "what waits for me", "where are we in the launch heap") or names Upheap in such a question. Do not use for the state of a build, a branch, a pull request or the work of this session, and do not use to add, change or work on items.
argument-hint: "[team/heap | all]"
---

# Where things stand in Upheap

$ARGUMENTS

This skill only reads.

## 1. Know the tool

Run `upheap guide show`, unless you have read it in this session. Where it differs from this skill, the guide is right. If
a command fails, stop and say what to do: not found, Grove.app installs it (Settings › Install the grove command); exit 4,
they run `grove upheap setup`; exit 5, they run `grove upheap serve`; exit 6, pass on the message.

## 2. Read

One heap if they named it, or if this conversation is about what it holds. Otherwise all.

1. `upheap item list --all-heaps`, or `upheap item list --heap <heap>`: in progress first, then by rank, each with the
   reason for its place.
2. `upheap question list`, with `--heap <heap>` for one: what waits for them.
3. `upheap item show <item>` for each item in progress, and for the first one after them.

## 3. Report

Begin with one sentence: how much is under way, whether anything waits for them, and what is next. Then:

- **Waiting for you:** each question or request in a line. Leave it out when there is none.
- **In progress:** how far each got, such as "3 of 5 steps" or its last comment.
- **Next:** the top three, or five over all heaps, each with why it is there in a few plain words. For the first, what
  starting it takes.
- **Also:** in one line, how many more are open, and how many are blocked.

Give each item's key and its own title, and its heap when there are several. Keep it to a screen: don't list everything, or
explain the ranking. End by saying that `upheap:do-next` starts the next one.
