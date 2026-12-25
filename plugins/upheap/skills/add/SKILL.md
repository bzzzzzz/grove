---
name: add
description: >-
  Adds notes, tasks and reminders to Upheap, the person's ranked todo list, through the `upheap` command-line tool: one item or several, and a new heap when they ask for one. Use when the person wants something done or remembered after this conversation ("remind me on Friday", "put it on my list", "add a task to", "let's do that later"), names Upheap in such a request, or agrees to an item you offered. Do not use for the steps of work you are doing now, for facts with nothing to do about them, for what belongs in a project's own tracker, or to work on, list or close items.
argument-hint: "[what to add]"
---

# Add to Upheap

$ARGUMENTS

Put what the person asked for into Upheap, with the fields that are known. This skill only adds: it doesn't start or
close anything, or do the work.

## 1. Know the tool and the heap

1. Run `upheap guide show`, unless you have read it in this session. Where it differs from this skill, the guide is right.
   Then run `upheap heap list`. If either fails, stop, say what to do, and keep what they wanted to add in your reply:
   - Not found: Upheap isn't installed. Grove.app installs it (Settings › Install the grove command). Don't do it yourself.
   - Exit 4: there is no token. They run `grove upheap setup`.
   - Exit 5: the server doesn't answer. They run `grove upheap serve`.
   - Exit 6: pass on the message.
2. Pick the heap: the one they named, or the one whose name fits, or whose context does (`upheap heap show <heap>`). Ask
   first only if two fit equally. Make a new one (`upheap heap add`) only when they asked for it in words.
3. Run `upheap item search "<words>"`. If it is there already, say so, and offer to complete that one.

## 2. Decide what it is

Their word wins. Otherwise:

- **Reminder:** something to come back to at a time. Use `--reminder`, with a date worked out from today, or a rough
  choice such as `next-week`, and no `--due`.
- **Task:** work with a result that they want done. Use `--task`.
- **Note:** everything else. Unsure between a note and a task: a note. It can become a task later.

Add what they listed and nothing more. Don't split one item into several.

## 3. Write it

A person reads it later, often on a phone, with this conversation forgotten. Be short and plain, put the main point first,
and never write "as discussed".

- **Title:** the thing or the result, in a few words of theirs.
- **Context of a note or a reminder:** what they said and what this conversation established. No causes, plans or solutions
  of your own.
- **Context of a task:** the problem, what done looks like, what is decided, and where the work is. Mark what you inferred
  as an assumption. Add a `--step` for each part that is known, and don't invent a breakdown.
- **Effort,** whenever it can be judged: `s` up to an hour, `m` up to a day, `l` up to a week, `xl` more.
- **Need, impact and due,** only when they said or plainly implied them. `idea`: nobody decided that it's wanted.
  `expected`: someone counts on it. `critical`: skipping it does real damage.
- **Tags** that the heap has and that fit (`upheap tag list --heap <heap>`). Make none.

Add a task in one call:

    upheap item add "<title>" --heap <heap> --task --effort m --context-file <file> --step "<step>" -q

## 4. Ask after, not before

Once it is added, nothing is lost. Then ask together, and briefly, what is missing: for a task, what done means and its
limits; for a note or a reminder, only what it can't be understood without. Put the answers in with `upheap item edit`. If
nobody can answer now, leave it on the item with `upheap question ask`.

## 5. Report

A line for each item: its key, title and heap, and what you set. Then what you assumed. Don't start the work.
