# Product

What Upheap does and why: the core commitments the product makes, whether or not the code has caught up with them.
A commitment is a promise to a user, stated as an outcome, that only a product change could break. How it's built
is in [architecture.md](architecture.md), and how the web app behaves, screen by screen, in [ux.md](ux.md).

## Pitch

Upheap is a ranked todo list for a person, with more work than can ever be done. Everything goes in:
ideas, tasks, things to remember, each with how much it's needed and a rough size, impact and due date. Upheap ranks
it all by how much it's needed, how long it has waited, how close its deadline is and how much it's worth, and keeps
that ranking current as time passes. The top is what matters now, further down is what comes next, and the bottom
may never happen.

Part of that work can be handed to AI agents. A heap carries its project's context, the ranking decides what an
agent picks up, and an agent that needs the person leaves a question on the item and moves on. The project's own
files keep what it is, not how far along it is.

Upheap waits for the person. It shows what's important and what needs them when they come and look. It interrupts only
for what their agents need from them, and that can be muted.

It answers questions like:

- What's important right now, and what should I work on?
- What comes next? (Scroll down: the list stays in priority order.)
- Why is this item here, and why isn't it higher?
- What is waiting for me: which questions and requests can only I deal with?
- What should an agent pick up next? (By rules, the same way every time, without asking a model.)

What it is not:

- **Not a plan that gets finished.** A heap holds more than can be done. It orders the work and doesn't promise all
  of it.
- **Not something that interrupts.** Information appears when the person asks for it.
- **Not a model host.** It runs no models. It drives an agent command-line tool the person already has, on their own
  machine.
- **Not a wiki.** A heap's context is short and points at where the knowledge lives. Documents belong to items and
  are there to be reviewed, not kept up to date.
- **Not a team project tracker.** No assignees, sprints or boards.
- **Not a chat.** A question belongs to an item and stays with it.

## Distribution

1. Upheap is free and open source.
2. It runs on the person's own machine, from a graph of files (`grove upheap`). There is no hosted or paid tier.
3. The server exposes an API that any client can use. There are two clients, the web app and the `upheap`
   command-line client, and the API assumes neither.
4. Working with agents needs the server, which one person runs for themselves alone.

## Accounts and sign-in

1. The server makes one account when it first starts, the owner's, with the machine's username. Nobody signs up, and
   no account has a password.
2. The web app signs in through a link that works once, which `grove upheap open` makes and opens in the browser. A
   browser with no session shows a line saying to run it.
3. The command line, and a machine with no browser, sign in with a personal token the user makes in the web app, and
   revokes there. `grove upheap setup` makes the owner's own. A token has all the user's permissions.
4. An agent loop on another machine is let in by the person, each time it starts, with a code it shows. It can then only
   take work, and the agents it runs never get what it signed in with.

## Teams

1. A person forms teams.
2. Any user can create a team.
3. Every new user gets a personal team, shown as "\<their name\>'s team", with a first heap called "Personal". It holds
   as many heaps as they like.
4. A team owns its heaps, and can have more than one, and its own tags, used in all of them (Tags §2).
   Every team has one root heap, named after the team and made with it (on a graph, after the folder `grove upheap setup
   --folder` names); renaming the team renames it. Every other heap of the team sits under the root.
5. A heap belongs to exactly one team.

## Heaps

1. A heap is a collection of items with its own ranking and tags. Its team's tags work in it too
   (Tags §2).
2. Every heap is owned by a team (Teams §4–5). A personal heap is one in the user's personal team.
3. A person can have several teams and heaps, and switches between them.
4. Items have no assignee or owner. This is deliberate.
5. A heap has a context: text that says what the project is, points at where its knowledge lives, such as a
   repository or a wiki, and says where its work is reviewed and what finishing a piece means. Upheap stores the
   pointers and doesn't fetch what they point at.
6. Each person orders their own heaps: a priority they give each heap, theirs alone, decides how its items compare
   with their other heaps' wherever several heaps are shown together (all their items, what waits for them, and the
   agents' queue).
7. A heap can sit under another heap of the same team, at any depth, to group related heaps. Each heap keeps its own
   list, ranking and tags. A person can choose to see a heap's list together with the items of the
   heaps directly under it, merged by their own heap priorities (§6); it is off unless they ask for it. Every heap
   but the team's root sits under one (Teams §4).

## Items

1. An item is a finishable piece of work with a title and an optional description.
2. An item can have an effort size and an impact, each on the scale S, M, L, XL.
   - Every item says how much it's **needed**, picked when it's added: what happens if it never gets done. Need is
     separate from impact, which is what doing the item gains; need is what skipping it costs, so an item nobody
     would miss can be valuable, and an urgent one can be small. The steps, from least to most needed:
     - **Idea:** kept so it isn't forgotten. Nobody has decided it's wanted, and nothing is lost if it never happens.
     - **Nice to have:** wanted, but nobody is waiting for it. Skipping it only misses a gain.
     - **Expected:** someone is counting on it. Skipping it lets them down.
     - **Critical:** it has to happen. Skipping it does real damage: an outage, a lost customer, a broken commitment.
   - Each step is told apart from the next by who is affected when the item is skipped: no one, no one yet, someone,
     or the team and the people it serves.
   - Need can be changed but not cleared.
3. An item can have a due time, given either loosely or as an exact deadline date.
   - A loose due time is picked from rough choices ("next week") rather than a date, and reads back in fuzzy terms
     such as "in a few days", "next week", "in a few weeks", "next month" or "in several months", with the term it
     was picked by.
   - A loose due time never becomes overdue. Once its date has passed, it keeps showing the nearest term, for example
     "in a few days".
   - An exact deadline can become overdue.
4. Effort, impact and due time can all be left unset; need can't. An unset value counts as the
   lowest-priority option, and the interface shows it as unset.
5. An item can have any number of tags, used to group similar items. A tag has a name and an optional description.
6. An item is always in one state: open, in progress, blocked, done or won't do. Done and won't do are closed
   (terminal) states. Items are never deleted. Work that won't happen is closed as won't do. A note that turned into
   other things is closed too, as became (Notes, tasks and reminders §6).
7. A closed item can be reopened within one week of being closed. After that it can't be reopened.
8. A blocked item can point to another item as the reason it's blocked. When that item is done, the blocked item goes
   back to open on its own. When it's closed as won't do or became, or moved to another heap, the blocked item stays
   blocked and waits for the person, who decides what happens to it. A blocked item can also say in words why it's
   blocked, when what it waits for isn't an item of the heap; the reason goes when the item leaves blocked.
9. An item can move to another heap, in any team, and keeps its context, steps, questions
   and history. Moved within its team, it keeps its team tags; its heap tags go to the target heap's tags of the
   same name, and the rest are dropped.

## Notes, tasks and reminders

1. An item is a note, a task or a reminder. All three are ranked together in one list, by the same factors.
2. A note is the item described above: it can be started, blocked and done on its own.
3. A task is a note with a checklist. Each step has a title and its own context, and is ticked when done.
4. A reminder has a date. It is out of the list until that date, and from then on is ranked like any item.
5. An item's description is its context, beside the heap's. Contexts, questions and replies are written in
   Markdown, and the web app shows them rendered.
6. A note can become a task, a step of a task that already exists, several tasks, or a new heap with its own
   context, tasks and notes. A reminder is resolved, or becomes a task. A task gains steps and is done like any
   item.

## Questions

1. A question is attached to an item, and is either a question to answer or a request to do something. An agent or
   a person can attach one. It can offer choices to pick from, and is replied to with the choices picked and a
   comment. A question can point at one of the item's documents. A document review is a question about one version
   of a document, answered on the document's page.
2. An item with an open question waits for the person. An agent never picks it up.
3. The person can see everything that waits for them, across their heaps, in one place.
4. Answering a question, or saying a request is done or can't be done, closes it. When an item's last open
   question closes, the item goes back to whoever asked.

## Working with agents

1. Work moves between stable states: points where an agent counts its part as finished and the item is the
   person's again. They are: a note as written; a note with its context filled in; a defined task, with its
   checklist and context, ready to be done; done. A note too big for a task becomes a defined heap instead.
2. An agent's turn takes one item from one stable state to the next and stops there, or, for a note the person
   sends straight to a defined task, to defined. A note that comes out of its turn defined enough (one clear piece
   of work, with nothing to ask) also becomes a defined task in that turn. An item with an open question is in the middle of a turn, and the
   agent carries on once the person has answered.
3. The person sends an item on by telling the agent to go one stable state further, a note straight to a defined
   task, or all the way to done.
4. A heap can be set so agents prepare what's added without being asked: each new item is taken one stable state
   forward, or to a defined task when it is that clear, by the agent of the person who added it. Preparing never includes doing a defined task; that always needs the person's word.
5. Outside those two cases an agent never picks an item up. At any moment an item is with people or with one
   person's agent, and the list shows which, and whose.
6. An agent refines and does: it fills in context, turns a note into tasks, asks, adds steps, and does the work,
   ticking the steps as it goes. It works from its heap's context and the contexts of the heaps above it, so what
   holds for a whole tree of heaps is written once, at its top.
7. An agent that makes several tasks says which block which. A blocked task is never given to an agent. It can be
   sent while blocked: the agent holds it and takes it on its own once it is unblocked, so the person needn't come
   back to send it when its blocker is done.
8. An agent's question, its request for a review and its failure reach the person as a notification, which they can
   mute. An agent's progress and results wait in Upheap until they look. The person can see what their agent has done
   across their heaps as one short history of results.

## Review

1. An agent never marks its own work done. It asks for a review: a request on the task with a link to where the
   work is, such as a pull request or a document.
2. The person reviews where the work lives, and replies in Upheap: approved, or changes asked. Their comments stay
   where the work is: on a pull request, on the pull request; on an Upheap document, on the document, where the
   review is answered too, with Approve or Request changes beside the comments.
3. Changes asked sends the task back to the agent, which changes the work and asks again. There is no limit on
   rounds.
4. A task can need several reviews, as when one change lands as several pull requests. When the agent has nothing
   left to do on it and every review it asked for is approved, it proposes closing, and the task is done when the
   person agrees. Work with nothing to review is closed the same way, from the proposal alone.

## Documents

1. An agent or a person publishes a document to an item, from the command line, and gets a link to it. The person reads it in the web app, and the item lists its documents.
2. A published version never changes. A change is the document's next version, and every earlier version stays
   readable.
3. The person comments on a document, on one of its blocks or on the whole of it, and replies in
   threads. A comment stays with the version it was made on, and shows on later versions where its block is
   unchanged. Comments are never changed or deleted.
4. While an agent has the item, only the person and that agent publish to it and comment on its
   documents, as for the rest of the item (The agent loop §6).
5. A document carries Mermaid diagrams, images, and mockups and widgets in HTML, drawn live in a sandbox, in the web app. Nothing a document carries runs as the reader or in the app.

## The agent loop

1. The command-line client gives the next item for a person's agent by rules alone: the heaps' ranking, limited to
   items handed to that person's agent (§5) that aren't blocked and don't wait for them. The same state gives the same answer, and
   no model is asked.
2. It reads and writes everything an agent needs: both contexts, checklists, questions, and the moves between
   kinds.
3. It runs the loop on the person's machine: finds what's next, starts the agent tool the person named with the
   item and its contexts, and waits when there is nothing or everything waits for the person.
4. The person says which heaps their agent takes work from, and it takes work from no other. A heap made out of an
   item in one of those heaps is included, and so are the heaps made below it.
5. An item sent to an agent goes to the agent of the person who sent it, whoever wrote or edited it before.
6. From the send until the agent's turn ends, only the person and that agent change it:
   its context, steps, fields and state, its comments, its documents and their comments, and the replies to its
   questions.
7. The person can take an item back from their agent. That ends the turn and opens the item, and what the agent
   changed stays.
8. An agent that finds a heap's context or links wrong suggests the change, and only the person makes it. What it finds
   about another item it says there, in a comment that names where it comes from.
9. An agent on another machine knows only of the heaps near its item, and of the graphs that the person opened to it.

## Priority

1. Each item has a combined priority score based on need, age, deadline proximity, effort and impact, and the heap's
   tag order. Each factor has a weight, set per heap. The weights are the heap's whole ranking policy; there is no
   separate policy setting.
   An unset value counts as the lowest-priority option (Items §4), and ties go to the older item, unless one
   blocks a longer chain.
2. **Age** counts from the item's creation, including any time spent in progress or blocked. Items are not expected
   to stay in those states long. A reopened item keeps its original creation time. How fast an item ages depends on
   its need: an idea ages slowly, so old ideas don't climb past fresh work someone is waiting for, and a critical
   item ages fastest.
   - **Need** also counts on its own: the more an item is needed, the higher it ranks. A critical item pulls about as
     hard as an exact deadline that has just passed; an idea adds nothing.
3. **Deadline proximity** rises as the due date approaches. Past an exact deadline the score jumps, and keeps
   climbing the longer the item is overdue. A loose due time never becomes overdue (Items §3): past its date, the
   score keeps rising, slowly.
4. **Blockers** take on the priority of the most important item they block, with a small boost, because finishing
   both takes more effort than finishing one. This carries through chains: if A blocks B and B blocks C, A can
   inherit C's priority. Blocking cycles are not allowed; the app refuses a block that would create one.
5. The score is calculated live when someone views the list. Once a list has been sorted, it doesn't reorder on its
   own during that session. When the user edits an item, that item moves to its new position right away, and the
   list may re-sort as a whole at that point.
6. Only an item's position is shown, never the score. Each item shows the biggest contributors to its position,
   which is how the app answers "why is this here?" and "why isn't this higher?"; there is no separate item-by-item
   comparison.
7. **Tag order:** a heap's tags can be put in an order. An item's highest-ranked tag lifts it when that tag
   is high in the order and pushes it down when it is low; an item with no ranked tag sits in the middle. The tag
   order has a weight like any other factor, and starts at 0, so ordering tags moves nothing until it is turned up.
8. **Placing by hand:** the person can put an item right above or below another one in the heap's
   list, without changing any of its fields, from the web app, the CLI or the API. It is part of the heap's one
   ranking, so it holds for agents too. It lasts until the item is placed again or its
   place is reset; field edits keep it. The ranking stays computed, so a placed item can drift a place or two over
   days as others age or near their deadlines. The list says the item was moved up or down, never by how much.
9. Effort and impact apply to every item. They share one weight: they count together as a single value-per-effort
   factor, so a small high-impact item ranks above a large item with the same impact. The exact combination is part
   of the formula.

The factors above are the commitment; the numbers aren't. The formula and its numbers live in the code, versioned
([decisions.md](decisions.md), decision 4).

## List items

The main view and the answer to "what should I work on?"

1. The app opens on this view, of the heap the person marked as their default when they have one, with items ordered
   by combined priority, highest first.
2. In-progress items stay pinned at the top in a compact form so they aren't forgotten. Blocked items are hidden by
   default. All other open items follow in priority order. Closed items appear only in the Closed items view.
3. The user can configure which non-closed states are pinned, shown, or hidden. Shown blocked items can be mixed in
   with the other items in the current sort order, or listed as a separate group sorted by priority.
4. The user can instead sort by any single parameter that has an order (for example deadline, need, effort or impact).
5. The user can search items by text and filter by state and tag. Filtering preserves the relative
   priority order of matching items.

## Tags

1. The person can create and rename tags and edit their descriptions. Tags can't be deleted, but a tag can be
   taken off any item.
2. A tag belongs to a heap or to its team. A heap tag works in that heap only. A team tag can be put on items in
   any heap of the team, and is one tag: renaming it or editing its description changes it in every heap at once.
   Every team has team tags, a personal team too.
3. In a heap, a tag name means one tag: no heap tag shares a name with a team tag of its team, ignoring case. Two
   heaps can each have a heap tag of the same name.
4. Making a team tag with a name that heap tags of the team have makes those heap tags into the team tag, in every
   heap: each item that carried one carries the team tag, and keeps its history. This is how a heap tag becomes a
   team tag. The person is shown which heaps and how many items it reaches before it happens, since it can't be
   undone.
5. In a heap, a team tag works wherever a heap tag does: on items, in the list's filter, and in the tag
   order. A person needn't know which kind a tag is to use it, and can see which kind it
   is.
6. A team's tags also filter the list across the team's heaps.

## Nothing is deleted

1. Items, tags and heaps can't be deleted.
2. An item that won't be done is closed with the **won't do** state instead.
3. Tags can be renamed and their descriptions edited, but not deleted. A tag can be taken off an item, which is
   recorded in the audit log like any other item edit.
4. Heaps are archived instead of removed. An archived heap is read-only and keeps its audit history,
   and it can be unarchived. Archiving a heap with heaps under it archives them with it, after the person
   confirms; unarchiving it brings back the ones that went with it, and leaves any archived earlier on their own. A
   team's root heap can't be archived.

## Audit log

1. Every action by the person is recorded in an audit log.
2. Each entry shows who made the change and what changed.
3. Entries can't be edited or deleted, and they are kept forever.
4. The person sees audit entries on the page where the action happens. For example, item and tag changes on the heap
   page, and heap configuration changes.
