---
name: find
description: >-
  Finds and reads what the person keeps in their Grove graphs, through the `grove` command-line tool: their projects, things, trips, people, books, notes, ideas and the links between them. Use when a task needs a fact the person may have written down ("what did I use for the last one", "which of my projects does X", "when was that trip", "what do I have on Y"), when they name Grove, a graph or a record in it, or when background on a thing of theirs would change the answer. Do not use for what is in the current repository's code, and do not use to write (grove:add) or to make a graph (grove:setup).
argument-hint: "[what to find]"
---

# Find it in the graph

$ARGUMENTS

Answer from what the person has written down. This skill only reads.

## 1. Know the tool and the graphs

1. Run `grove guide`, unless you have read it in this session. It is the source for every command here, and where it
   differs from this skill, the guide is right. If `grove` isn't found or has no `guide`, say that Grove isn't installed or
   is too old, and stop. Don't install it yourself.
2. Run `grove graphs --folders`, unless the session began with it. Pick the graph whose folders cover the question. Leave
   out any with `"models": "local"`, unless the person asked you to read it in this conversation.

## 2. Go in the way that fits

- **You have words:** `grove --graph <name> search "<words>"`. Every word must appear, so start with one or two rare ones,
  and try the names the person would use, in each language they write in. A word also matches inside longer ones, whole
  words first, so a short one can bring many records: read from the top. The text of documents counts too, such as PDF and Excel. If the
  person has a model for it, records near in meaning are among them, marked `"foundBy": "meaning"`: a question in plain
  words works then, but read such a record before you rely on it.
- **You have a kind or a condition:** `grove --graph <name> query '<query>'`, such as
  `from Trips where status = planned order by start`. `grove describe <folder>` says which types and fields there are to
  ask about.
- **You have a place:** `grove --graph <name> tree <folder> --depth 1`, then down. Never a tree without `--depth`.

Answers hold whole records. For a wide question, add `limit`, or keep only the paths and titles from the JSON.

## 3. Follow it

A record rarely stands alone. `grove get <path>` shows where to go next:

- `file` is where its text is: read that, as the answer leaves the text out.
- The link fields in `fields`, and `inverses`, which links to it from the other end: what a trip's things were made for,
  what else is for the same person.
- `sources`, where the real thing or its origin is, such as a repository. Go there for detail; the graph has only what
  has no better place.
- `children`, and the record above it, whose `description` says what the folder is for.

Two or three rounds are usually enough. If nothing turns up, say that it isn't in the graph, and don't fill the gap with a
guess.

## 4. Answer

- Give the answer first, then the path of each record it rests on, so the person can open it.
- Say when a record looks out of date, contradicts another, or is still unconfirmed (`origin.unconfirmed`): an agent wrote
  that and the person hasn't checked it.
- If you learned something the record gets wrong or lacks, and it belongs there, use `grove:add`.
