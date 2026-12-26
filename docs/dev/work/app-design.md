# Grove, the quick capture

This designs Grove, a small Mac app for handing over a file, a screenshot or a thought the moment it comes up, from
whatever app is in front. A key press opens a bar; what is dropped, pasted or typed there goes to the inbox of one of
the person's typed graphs, and a classifier gives it a name, a type and a place. The person no longer stops to think
where a thing belongs. It is stage 2 of [the local service and the classifier](service-design.md), and gives the
Telegram bot and an iPhone app, which come after it, a pattern to follow.

## Background

A **typed graph** is a folder of ordinary files in which each file and folder is a **record** with a name, a type,
fields and links. The command-line tool `grove` reads and writes graphs. The examples have two on one Mac: `Life`, and
`Private`, with documents that mustn't leave it.

Each graph has an `Inbox` folder. The **classifier**, a program named `grove classify`, looks at what is in it and asks
a model, the graph's **agent**, what each thing is and where it belongs, and suggests that. The file stays in the inbox
until the person has said yes. They go over the suggestions on the classifier's page, or with `grove classify review` in
a terminal. A service in the background, `grove serve`, has this done whenever something lands in an inbox.

Which agent a graph has is in the person's configuration, `~/.config/typed-graph/config.toml`. What is in `Life` may go
to Claude, a model on Anthropic's servers. `Private` is read only by a model on the Mac itself, and nothing
in it is sent elsewhere.

`grove capture` puts one file, folder or text into a graph's inbox from the command line, with a note in the person's
own words on what it is. The note matters: of 11 made-up files that say nothing by themselves, such as `IMG_4032.jpg`,
the model on the Mac would have filed 1 in the right place without a note and 9 with one.

The app would be built on this Mac, which has Xcode and no certificate for signing apps. It therefore runs here only,
and macOS may take a new build for another app and ask for its permissions again.

## The problem

Getting something into a graph today means finding the graph's `Inbox` in the Finder, or writing a command in a
terminal. A photo of a receipt, still open in Preview, takes: save it somewhere, open the graph's folder, drag it there.
Saying "for the fencing mask" takes the terminal. A thought has no file to drag at all. Each is enough work to leave it
for later, and what is left for later stays in `Downloads`, or is forgotten.

## The goal and the scope

**Long term:** most of a person's data lives in graphs, and handing something over is as quick from the phone as from
the Mac. **This project** makes it quick on the Mac. **Short term:** the owner uses it every day, which also gives the
classifier real things to file.

In scope:

- A bar, opened by a key press in any app, that takes files, folders, pictures and text.
- Choosing the graph, and an optional note.
- The number of things to go over, in the menu bar.
- The extensions: their pages in a window, what they offer in the menu, and their switches in Settings, as
  [extensions-design.md](extensions-design.md) has it.

Out of scope for now:

- An iPhone app (later). The code that isn't about the Mac is kept apart for it.

Out of scope for the project:

- Finding and reading what is in a graph. Obsidian, `grove` and the reader, an extension whose page the app only shows,
  do that.
- Deciding where a thing belongs. That is the classifier's.
- Other people's Macs, and so signing, an installer and updates.

Accepted risks:

1. **A private document can go to the wrong graph,** and from `Life` to Claude. The bar starts with the graph used last,
   as most captures go where the last one went. It is limited by the bar always showing the graph's name and where its
   files go, and by one key changing it.
2. **What was put in the bar and not sent stays on the Mac,** in Grove's own folder, private files included. It is
   worth it because closing the bar then loses nothing. It is limited by the bar showing what it still holds each time
   it opens, and by one key clearing it.

## What it gives

- "Hand this over without leaving what I'm doing."
- "Write the thought down before it's gone."
- "Say in four words what it is, and have it filed right."
- "See that something waits for me, without asking."

It isn't a notes app, a file manager or a clipboard history.

We'll know it worked by the share of new things in the graphs that came through Grove rather than by hand, and by the
share of captures that were given a note. Both baselines are taken in stage 1.

## How it's built

A native app in Swift, in this repository, beside the Rust tools. It writes to a graph only through `grove capture`.

One departure from the service's design, which has the drop box ask a few questions before it submits. Here there is
one text field and no questions: with a file in the bar the text is the note, and without one it is the thought. The
graph is always filled in. So nothing has to be answered, and the common case is two key presses and a few words.

It depends on:

- **`grove` and `grove-classify`,** which Grove.app carries in `Contents/Helpers` and runs first; the ones in
  `~/.cargo/bin` and Homebrew's folders are used only when the bundle has none, as under `swift run`. The app and its
  `grove` then always match. Checked when the app starts.
- **Two answers they don't give yet:** which graphs there are, and for each, where its files go and how many things
  wait. They are the first piece of stage 1.
- **The service being on,** for a capture to be filed without being asked. With it off, captures wait in the inbox.

## Concepts

From the tools it builds on:

- **Graph, inbox, classifier, agent, review:** as in Background.
- **Note:** the person's words on what a thing is or where it belongs. It becomes the record's `description`.

This design's own:

- **Bar:** the small window that a key press opens over any app.
- **Draft:** what is in the bar and not sent: its items, its text and its graph. There is one.
- **Item:** a file, a folder or a picture in the draft.
- **Capture:** one item, or a text alone, sent to a graph.
- **Destination:** where a graph's files go when they are classified: nowhere off this Mac, or to a named program, such
  as `claude`.

## Golden path

1. Put Grove on the Mac. It finds the graphs already configured, and shows in the menu bar.
2. See something worth keeping: a receipt in an email. Copy it.
3. Press ⇧⌥Space. The bar opens over the email, with the graph used last and an offer to add what was copied.
4. Press ⌘V. The receipt is in the bar.
5. Type "for the fencing mask" and press Enter. The bar closes, and the email has the keyboard again.
6. Within a minute a place, a name and a type are suggested for the receipt. A notification says which.
7. Click it, or later see "2" in the menu bar, and say yes to the two.

## Commitments

Core ones are in **bold**.

Capturing

1. **The bar opens in any app with one key press, and gives the keyboard back when it closes.**
2. **What was sent is in the graph's inbox, or still in Grove with the reason why not.** It is never in neither.
3. **What was put in the bar stays until it is sent or the person clears it,** also through closing the bar and
   restarting the Mac.
4. The original of a file is never moved, changed or deleted.
5. Sending doesn't wait: not for the copy, nor for the classifier.

Privacy

6. **The bar always shows the graph and its destination before anything is sent.**
7. **Nothing is read from the clipboard until the person pastes.** Grove may see that a picture or a file was copied,
   not what is in it.
8. Grove itself sends nothing off the Mac.

Attention

9. The menu bar shows how many things wait for the person. Beyond it, one notification says what is suggested for each
   capture, or that nothing is, and one comes when a capture failed. Nothing else asks for attention.

## Actors

| Actor | May do |
| --- | --- |
| The person | Everything |
| Grove | Put things in an inbox, through `grove capture`. Nothing else in a graph |
| The service and the classifier | As before: they don't know of Grove |

## Workflows

**Capture a thing** (loop): steps 2 to 5 of the golden path. A file can be dragged into the bar instead, or onto the
menu bar icon, which opens the bar with it. A screenshot is taken as macOS takes it, then pasted or dragged.

**Capture a thought** (loop)

1. Press the keys, type, press Enter (commitments 1, 5).

**Collect from other apps** (loop)

1. With the bar open, switch to another app. The bar moves to the top right corner and stays above the windows.
2. Copy something there and click the bar, or drag it in. It takes the keyboard again where it is (commitment 3).

**Send it to another graph** (loop)

1. Before Enter, press Tab. The bar shows the next graph and its destination (commitment 6).

**Go over what is suggested** (loop)

1. The menu bar shows a number. Its menu says how many wait in each graph.
2. Choosing one opens [the classifier's page](../../user/classify.md) for that graph, in a window as any extension's: the
   list, and one suggestion at a time with the capture's picture or text, and its place, name, type, fields and links in
   a form. A accepts, T has the agent asked again, R rejects, S or → skips.

**Interrupted** (recovery)

1. The person closes the bar with Escape, or the Mac restarts.
2. The next key press shows the draft as it was (commitment 3).

**A capture failed** (recovery)

1. The menu bar icon changes, and its menu names the capture and why.
2. The person has it tried again, sends it to another graph, or throws it away (commitment 2).

**Set it up** (setup)

1. Open the app. It asks nothing when `grove` and the configuration are found. Otherwise it says what is missing.
2. If wanted, change the keys, and whether it starts at sign-in.

Not core: capturing the page open in a browser, tags, choosing the place in the graph, and more than one draft.

## Expectations

| Measure | How it's measured | Expectation | Serves |
| --- | --- | --- | --- |
| The bar is ready to type in | From the key press, p95 | Under 0.2 s | Loop: capture |
| A thought is captured | From the key press to Enter, without the typing | Two key presses | Loop: capture a thought |
| A capture is in the inbox | From Enter, for a file of up to 100 MB, p95 | Under 3 s | Commitment 2 |
| Captures lost | Sent, and neither in an inbox nor shown as failed | None | Commitment 2 |
| The number is right | Time after something was suggested, while a capture of Grove's was waiting | Under 1 minute | Loop: go over |

A graph is read whole for each count. For two graphs of some hundreds of files that takes under a second.

## Behaviours

**A capture's states**

| State | Means | Moves to |
| --- | --- | --- |
| Draft | In the bar | Sending, or cleared |
| Sending | Handed over, and `grove capture` hasn't said it is done | Sent, or failed |
| Failed | Kept, with why | Sending, or thrown away |
| Sent | In the inbox. Grove keeps nothing of it | |

**Rules**

1. **Text with items is their note. Text alone is the capture,** and becomes a Markdown note named by its first words.
2. **Several items are several captures,** each with the same graph and note. A folder is one.
3. **An item is copied into Grove's own folder when it is put in the bar.** What is sent is what was there then, also
   when the original is changed or deleted before Enter.
4. **A capture is kept until `grove capture` says it is done.** One that was being sent when the app stopped is sent
   again at the next start. It may then be in the inbox twice, never not at all.
5. **The graph is the one last sent to.** The first time, the bar has none, and asks for one on Enter. One that has gone
   from the configuration is treated as none.
6. **The destination is read from the configuration each time the bar opens.** A graph with a model on the Mac shows
   "stays on this Mac". One with a command as its agent shows the command's name, "goes to claude", since Grove can't
   know what a command sends where. A graph that has no classifier says that nothing is sent.
7. **An offer to add what was copied** is shown when the clipboard holds a file or a picture that came after the bar was
   last closed. Text isn't offered. ⌘V takes whatever is there, offered or not: files and pictures as items, text into
   the text field.
8. **Pasted pictures are named** by the kind and the time, such as `Picture 2026-12-20 14.32.png`. A file keeps its
   name.
9. **The number counts** what the review would show: suggested, unsure, and failed. Captures that only
   wait for the classifier aren't in it, and are named in the menu.
10. **Sending with nothing in the bar** does nothing, and the bar stays.
11. **Each capture asks to be told of,** with `grove capture --tell`, and one notification says what is suggested for
    it, or that the classifier wasn't sure or failed. Grove shows it as it shows any extension's
    [notice](extensions-design.md#notices), also one that came while it wasn't running, if it is less than a day old.
    Without the service, nothing is suggested, and no notice comes; nor when the classifier's notifications are turned
    off in the settings. Clicking a notice opens the page of who sent it where the notice leads, for the classifier at
    the suggestion for that capture. One that names a file shows it selected in the Finder, or opens the graph's folder
    when it has moved on (the Finder rather than Obsidian, which suits only a graph that is a vault, and not a PDF).
12. **Files dropped on the menu bar icon** open the bar with them, taken as a drop on the bar is, and the keyboard is
    for the note.

13. **The bar stays while things are collected for it.** When another app gets the keyboard, it goes to the top right
    corner of the screen, above the windows, and takes drops there. A click on it gives it the keyboard. It closes on
    Escape, on its keys, or after a minute in the corner in which nothing was dropped on it, and keeps the draft.

**Scenarios**

1. *A thought becomes a note.* "belt jig" is typed, and then a photo is dragged in. The text is now the photo's note,
   and the field says so. Only the photo is captured (rule 1).
2. *The file goes first.* A download is dropped in the bar, and then deleted in the Finder. Enter still sends it
   (rule 3).
3. *A private document, after an idea.* The last capture went to `Life`. The bar says "Life, goes to claude". Tab
   changes it to "Private, stays on this Mac". The next time, it starts with `Private` (rules 5, 6; commitment 6).
4. *Three photos of one thing.* They are dropped together with "the mask, from all sides". Three captures go, each with
   that note. Put in a folder first, they would have been one (rule 2).
5. *The Mac goes to sleep while a film is copied.* The app was stopped. At the next start the film is sent again. If the
   first copy had just been done, there are two in the inbox (rule 4).
6. *A password was copied.* The bar opens and offers nothing, as it is text. Nothing has read it (rule 7; commitment 7).
7. *`grove` was removed.* Enter closes the bar, the capture fails, and the icon changes. Once `grove` is back, "try
   again" sends it (rule 4; commitment 2).

**Choices**

1. **One text field** instead of a field for the note and one for the thought. Nobody has both at once, and a second
   field would have to be skipped each time.
2. **Copying what is dropped** instead of remembering where it is. Files dragged from a browser or a screenshot are
   often gone a moment later.
3. **Twice rather than never,** when it isn't known if a capture was done. One too many is seen in the review.
4. **No picture taking of its own.** macOS does it well, and Grove would need leave to see the whole screen.

**Defaults taken now**

- The original stays where it was. If `Downloads` fills with what is captured already, an option to move it there to the
  Trash is worth having.
- There is no limit on the size of an item.
- Nothing warns about a private-looking file on its way to Claude. One document in the wrong graph would call for it.

## Interface

| Entry | Used in | Frequency | Necessity |
| --- | --- | --- | --- |
| The bar | Every capture | Constant | Core: the way in |
| The menu bar icon, with its number | Go over, a capture failed | Daily | Core: the only place that says something waits or failed |
| Its menu | Go over, a capture failed, set it up | Daily | Enabler: leads to the review and to a failed capture |
| Settings | Set it up | Once | Enabler: the keys may be taken by another app |
| What is missing | Set it up | Once | Enabler: without it, a Mac without `grove` is a dead end |
| An extension's page | Read, or work in it | Daily | Enabler: without it, the page is found by its port in a browser |

**The bar**

```
┌────────────────────────────────────────────────────────┐
│ [receipt.pdf ×]  [Picture 2026-12-20 14.32 ×]          │  items, only when there are any
│ What is it? Where does it belong?                      │  with items; else "Write it down, or drop a file"
│────────────────────────────────────────────────────────│
│ Life · goes to claude   ⇥ change      ⌘V add copied picture │  the offer, only when there is one
└────────────────────────────────────────────────────────┘
Keys: Enter sends · ⇧Enter new line · Tab next graph · Esc closes and keeps · ⌘⌫ clears all
States: empty, with items, a draft from before, no graph chosen yet.
Next likely action: typing, then Enter.
```

The same keys that open it close it. In the corner it looks the same (rule 13). A destination on the Mac and one off it
look different at a glance.

**The menu**

```
 ⬡ 2
┌──────────────────────────────────────┐
│ New capture                   ⇧⌥Space │
│──────────────────────────────────────│
│ Life: 2 to go over                   │  opens the classifier's page there
│ Private: nothing · 1 waiting          │  with why, when the last run ended early
│──────────────────────────────────────│
│ Reader                               │  each extension that is on and has a page: opens its window
│ Upheap: 3 to decide                  │  with what waits in it, or why it doesn't run
│   <an action>                        │  runs in Terminal
│──────────────────────────────────────│
│ ⚠ scan.pdf wasn't captured: <why>    │  Try again · Put in the bar · Throw away
│──────────────────────────────────────│
│ Settings…   Quit                     │
└──────────────────────────────────────┘
```

**Settings:** the keys, whether it starts at sign-in, and "Command line": a button that links `/usr/local/bin/grove`
to the bundled `grove`, behind the administrator password, and shows where `grove` points now. Without the link, the
app's `grove` and the terminal's drift apart. The graphs and their agents stay in the configuration, which the service
and the classifier read too.

Below them, the extensions, as `grove extensions` lists them: each one's title, what it is for, how it stands in words, a
switch, and one for its notifications. One that runs on a graph has a switch for each graph. One that lacks something has
"Set up…", which runs its setup in Terminal. A change that `grove` refuses is said under it. While the window is open it
is read again every three seconds, since the service takes a moment to start one.

**An extension's page:** one window for all while `home` is on ([One address](extensions-design.md#one-address)), else one
for each extension, with a web view that loads what `grove <name> url` prints.

- It loads only `http` at `127.0.0.1` or `localhost`, on the port of that address. A link to anything else on the web, or
  a `mailto:`, opens in the browser; any other kind does nothing. A link that asks for a new window gets one of the same
  kind when it is the page's own. A frame may also hold `data:` and what the page writes in it, and in the
  window for all, a page on any port of this Mac.
- The page can't call the app: it has no message handler and gets no script. Its data is kept, so a sign-in lasts.
- An address is asked for each time the window opens, on ⌘R, and for "Open in Browser", since a link that signs in works
  once. A page that answers 401 or 403 is opened again, once. An address is never logged.
- Files it offers are saved to Downloads, numbered when the name is taken.
- When there is no page it says why, with "Turn on", "Set up…" or "Try again".
- It remembers its size and place. ⌘F finds, ⌘[ and ⌘] go back and forward, ⌘W closes. While one is open, Grove is in the
  Dock and the app switcher. ⌘Q does nothing there: pressed to be done with a page, it would stop the capture too.

**What is missing:** one sentence on it and the command that puts it right, then "look again".

## Parts

```
the person ──► bar, menu ──► core ──► grove capture ──► a graph's inbox ──► the service, the classifier
                              │
                              ├──► grove: which graphs there are
                              └──► grove classify: destination, and how many wait
```

| Part | Job |
| --- | --- |
| The Mac app | The keys, the bar, the menu, the clipboard and dragging. Holds no rule |
| The core | The draft, the captures and their states, and the rules above. Knows nothing of the Mac, so that an iPhone app can have it |
| The line to `grove` | Runs the tools and reads what they print. An iPhone app, which can't run them, would replace this part |
| `grove`, new | Says which graphs the configuration names |
| `grove extensions` | Says which extensions there are and how each stands, and turns them on and off |
| `grove classify`, new | Says of a graph what its destination is, how many wait, and how many are to be gone over |

**Who owns each fact**

| Fact | Written by | Read by |
| --- | --- | --- |
| The draft, and captures not yet sent | The core, in Grove's own folder | The app |
| The graph last sent to, the keys | The core, the app | The app |
| The graphs and their agents | The person, in the configuration | `grove` and `grove classify`. Grove asks them, and doesn't read it |
| What is in an inbox | `grove capture`, and any app | The classifier |
| What became of a capture | The classifier, on the record, and in a notice | Grove, when the notice comes |
| The counts | Nobody: counted when asked | Grove, when it starts, when the menu opens, when a notice comes, when a page's window is left, and once a minute |

**Contracts**

1. **`grove capture --tell`:** a path or a text, a graph and a note. Exit 0 means it is in the inbox.
2. **Which graphs,** new, from `grove`: each one's name, its folder, and whether it can be used, and why not. JSON.
   `grove serve status` says whether the service runs: `{"running": true}`.
3. **How a graph stands,** new, from `grove classify`: the destination, as this Mac or the name of a program; how many
   wait, are suggested, unsure and failed; and why the last run ended, if it failed. JSON.

4. **What became of a capture,** and whatever else an extension has to say, from the files that `grove notify` leaves,
   as [extensions-design.md](extensions-design.md#notices) has them. Each is deleted when it is read.

5. **The extensions,** from `grove extensions` and `grove <name> url`, as [extensions-design.md](extensions-design.md)
   has them. Nothing in the app names an extension, but for the classifier: its `status` says how a graph stands, and a
   graph's line in the menu opens its page. The number
   adds what waits in those that run by themselves; one on a graph is counted with the graph. Setups and actions run in
   Terminal, through a `.command` file that deletes itself: that needs no permission to control Terminal, and an
   action may ask the person something.

A reader passes over what it doesn't know in any answer.

**Trust.** Grove acts as the person, with no credentials of its own. It puts things only where the person says, and
runs only `grove`, from a folder that the person installs programs in.

**When a neighbour fails**

| Neighbour | What happens |
| --- | --- |
| `grove` is missing, or too old | The bar opens and keeps the draft. What is missing is shown |
| The configuration can't be read | The same, with the mistake as `grove` words it |
| A graph's folder is gone, or the disk is full | The capture has failed, with why |
| The classifier is missing, or its agent down | Captures arrive and wait. The menu says why |
| The service is off | The same: they wait until it is on, or `grove classify run` |

**Unproven mechanisms**

| Mechanism | Checked |
| --- | --- |
| ⇧⌥Space can be had in every app without a permission | In part: macOS gives it out, and has no use of its own for it on this Mac. The app is told only of another app that holds it for itself alone; one that doesn't, or a shortcut of macOS's, is seen by trying it |
| It can be seen that a picture was copied without reading it | Yes: the kinds of what is on the clipboard are given without its content |
| ⌘V doesn't make macOS ask for leave each time | By its documentation: a paste by the person doesn't. Seen in the piece that takes items |
| `grove`, run by an app, can write into `Documents` after being allowed once, also after a new build | No: the first piece with a bar. If each build is asked about, the app is signed with a certificate made on this Mac |
| A grove inside Grove.app, run by the service, keeps leave for Documents across rebuilds | No: built, and tried once the bundled Grove.app is installed with its command linked |
| A screenshot can be dragged from macOS's small preview | No: the piece that takes items. Pasting is the way if not |
| An ad-hoc-signed app can start at sign-in through SMAppService | No: the piece with settings |
| The reader's guard lets a web view in | Yes: a web view sends `Sec-Fetch-Site`, `none` for what the app loads and `same-origin` for the page's own. A download sends none, so the guard must let a request without it in |
| Diagrams and HTML blocks draw in a web view | Yes, with the reader |
| The Downloads folder can be written after being allowed once | No: with the first download from the installed app |
| An app signed only on this Mac can show notifications | No: the first capture after it is installed. Its errors are in the system log |

## Stages

**Stage 1: capture on the Mac.** Each piece is one pull request.

1. **What the tools say:** contracts 2 and 3, as commands. Done when both graphs are listed with the right
   destination and counts (commitments 6, 9).
2. **A thought:** the app, the keys, the bar with its text and graph, sending and keeping what wasn't sent, and the
   checks on a Mac in CI. Done when a thought typed over any app is in the inbox of `Private` in `Documents`, and one
   sent with `grove` out of the way isn't lost (commitments 1, 2, 3, 5, 6, 8).
3. **Files and pictures:** dropping, pasting, the offer and the note. Done when scenarios 1 to 6 hold (commitments 4,
   7).
4. **The menu:** the number, what waits, opening the review, and failed captures. Done when scenario 7 holds
   (commitment 9).
5. **Settings,** what is missing, and starting at sign-in.
6. **Two weeks of use:** the expectations and both measures taken, and the defaults read against what happened. The
   Telegram bot doesn't wait for it.

| Golden path | Piece |
| --- | --- |
| 1. Put it on the Mac | 2, 5 |
| 2. Copy something | Nothing to build |
| 3. Open the bar | 1, 2, 3 |
| 4. Paste | 3 |
| 5. Say what it is, and send | 2, 3 |
| 6. It is filed | Built: `grove serve` and `grove classify` |
| 7. Go over what waits | 1, 4 |

Pieces 2 and 4 wait for 1; 3 to 5 wait for 2.

The way back: quit the app and delete it. What it captured are ordinary files in the inboxes, and dropping files there
goes on working. What wasn't sent is in its folder under `~/Library/Application Support`.

**Stage 2: going over suggestions in the app. Built,** first as a window of the app's own, and now as
[the classifier's page](extensions-design.md#the-review), which other extensions' pages made cheap: the app shows it and
knows none of its steps. The terminal review stays as the way without a browser. Grove.app also carries `grove` and
`grove-classify`, and the Settings button puts `grove` on the terminal's PATH.

**Later:**

- An iPhone app with the same core, at a low priority. How a capture gets from the phone to the Mac is open.
- A shortcut in the Finder and in the share menu of other apps.
- Signing with a real certificate and notarizing, and an installer or a disk image: needed before giving the app to
  another Mac.
- Turning the service on from the app. Undo after accept. Updating the app by itself.
- The page open in the browser, with its address.
- Moving the original to the Trash once it is captured.
- Suggesting the graph from what is in the bar.

## Parked

Thoughts from lower levels, kept for the pieces that will need them:

- An app opened from the Finder doesn't have the terminal's `PATH`, so it looks for `grove` in its bundle, then in
  `~/.cargo/bin` and where Homebrew puts programs.
- The terminal looks in `~/.cargo/bin` before `/usr/local/bin`, and a service turned on by another `grove`
  keeps running that one. Removing the cargo copies and running `grove serve on` once switches them to the app's.
- A file dragged from a browser or a screenshot may be promised, and written only after the drop.
