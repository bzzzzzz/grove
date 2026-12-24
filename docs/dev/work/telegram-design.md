# The Telegram bot

This designs a Telegram bot that takes a file, a picture or a thought from the owner's phone and puts it in the inbox
of one of their typed graphs, as Grove does on the Mac. The bot then says where the classifier filed it, and lets the
owner go over a filing it wasn't sure about without leaving the chat. Nobody else gets an answer from it. It is stage 3
of [the local service and the classifier](service-design.md), a quick stand-in for an iPhone app, and follows the
pattern [Grove](app-design.md) set.

## Background

A **typed graph** is a folder of ordinary files in which each file and folder is a **record** with a name, a type,
fields and links. The command-line tool `grove` reads and writes graphs. The examples have two on one Mac: `Life`, and
`Private`, with documents that mustn't leave it.

Each graph has an `Inbox` folder. The **classifier**, `grove classify`, looks at what is in it and asks a model, the
graph's **agent**, what each thing is and where it belongs. When the agent is sure, the thing moves to its place; when
it isn't, it stays in the inbox with a suggestion. Either way it waits for the owner to **go over** it: accept it,
send it back to the inbox, try again, or correct it. Each of those steps is a command (`grove classify list`,
`accept`, `back`, `retry`, `correct`), and the classifier's page takes the same ones. A step is refused, with one sentence saying
why, when the record changed since it was listed.

`grove capture` puts one file or a text in a graph's inbox, with an optional **note** in the owner's words on what it
is. The note becomes the record's `description`, which the classifier goes by. A service, `grove serve`, runs from
launchd at sign-in: it watches each graph named in `~/.config/typed-graph/config.toml` and runs that graph's extensions,
today only the classifier, whenever something changes. Each run looks for what there is to do, does it and ends. The
configuration also says each graph's agent: what is in `Life` may go to Claude; `Private` is read only by a model on the
Mac, and nothing in it is sent elsewhere.

Grove, the Mac app, carries `grove` and `grove-classify` inside it and links the command into `/usr/local/bin`. It asks
the classifier to tell of each capture, and a notification says where the thing went. The bot can't use that, as those
notices go to the Mac. It asks `grove get` about the capture's place in the inbox every 10 s, for up to 30 minutes, since
the classifier keeps that place as an alias of the record after it moves.

A Telegram bot is an account that a program drives through Telegram's HTTP API with a token from @BotFather, Telegram's
own bot for making bots. Anyone who finds a bot can write to it. The program can ask Telegram for new messages, so the
computer needs no address of its own; Telegram keeps them for a day at most. A bot can fetch files of up to 20 MB.
Buttons under a bot's message send the bot up to 64 bytes when pressed.

## The problem

On the phone, nothing goes into a graph. A receipt photographed in a shop, a link read on the train or a thought on a
walk waits until the owner is at the Mac, and is then in the phone's photos, a browser tab or forgotten. An iPhone app
would solve it, and is far off: it needs signing, an App Store account and a way for the phone to reach the graphs.

## The goal and the scope

**Long term:** handing something over is as quick from the phone as from the Mac. **This project** gets it from the
phone into `Life` now, with what exists: Telegram on the phone, and the Mac at home.

In scope:

- Texts, links, photos, files and videos sent to the bot, with the caption as the note.
- A reply once the classifier has filed it, or wasn't sure, or failed.
- Going over a filing in the chat: the steps the record offers, except correcting.
- Setting it up with one command, and the service keeping it running.

Out of scope for now:

- Choosing among several graphs in the chat (stage 2). Only `Life` may take what is sent today, so stage 1 has one.
- Voice messages (later): they need a transcription first.
- Correcting a filing in the chat (later): today it is a TOML text in an editor.

Out of scope for the project:

- `Private`, and any graph the owner doesn't name for the bot.
- Anyone but the owner.
- Reading or searching a graph from the chat.

Accepted risks:

1. **Telegram's servers see what is sent,** whichever agent the graph has. It is worth it for capture from anywhere
   now. It is limited by the bot saving only to the graphs the owner names for it, and by `Private` not allowing it
   ([extensions](extensions-design.md#which-graphs-it-may-use)).
2. **A message sent while the Mac is off for more than a day is lost,** as Telegram keeps it no longer. It is worth it
   for a stand-in until the iPhone app; the owner can send it again.
3. **Whoever holds the token can read what reaches the bot** and answer as it. It is limited by the token being only in
   the Mac's Keychain, and by @BotFather revoking it in one step.
4. **Strangers can find the bot and write to it.** They get no answer, and nothing they send is saved.

## What it gives

- "Send it from my phone, and stop thinking about it."
- "Say in four words what the photo is, and have it filed right."
- "Know where it went, and fix a wrong guess with one tap."

It isn't a chat with a model, a way to read the graphs, or a backup of the phone.

We'll know it worked by how many things a week come in through the bot, and by the share of them that were gone over in
the chat rather than at the Mac. Both baselines are taken in stage 1.

## How it's built

A new extension in Rust, `grove-telegram`, beside `grove-classify` in this repository, carried inside Grove.app like it.
It writes to a graph only through `grove capture` and the review's commands, and reaches Telegram over HTTP.

Two departures from the service's design:

- **The service keeps one extension running.** Until now, an extension is run for a graph when it changes, and ends.
  The bot instead runs for as long as the service does, as `grove telegram serve`, and is started again when it ends.
  It belongs to no one graph: the configuration names the bot's graphs in a table of its own.
- **It answers back.** The service's design has the bot only capture. Here it also says where a thing went and offers
  the review's steps, as Grove does on the Mac, because the owner wants to go over a filing from the phone.

It depends on:

- **The service being on,** for the bot to run at all. Without it, messages wait in Telegram for up to a day.
- **The macOS Keychain** letting the bot read its token when the service starts it, also after Grove.app is rebuilt.
  Checked in the first piece. The token is written and read through `/usr/bin/security`, not a Keychain library: the
  item's access list then names Apple's tool, whose signature doesn't change, so a rebuild of the bot doesn't make it
  ask.
- **The review's commands** as they are: `list` with the choices and the revision, and the steps refusing a stale
  revision.

## Concepts

From the designs it builds on:

- **Graph, inbox, classifier, agent, note, going over:** as in Background.
- **Capture:** one thing, or a text alone, put in a graph's inbox.
- **Followed capture:** one whose place in the inbox is asked about until it is sorted.

This design's own:

- **Owner:** the one Telegram account the bot answers, claimed at setup.
- **Bot's graphs:** the graphs the configuration lets the bot save to, in order. The first is where things go.
- **Notice:** the bot's reply once a capture is sorted: where it went, or why it didn't, with the record's buttons.
- **Buttons:** the review's steps the record offers, under a notice.

## Golden path

1. Make a bot with @BotFather, and run `grove telegram setup` on the Mac with its token. Send the bot `/start` from the
   phone. It answers that it now saves to `Life`.
2. In a shop, photograph a receipt and send it to the bot with the caption "for the fencing mask".
3. The bot answers "In Life's inbox" within seconds.
4. Within a minute it answers again: "Filed in Life: Crafts/Fencing/Mask receipt", with Accept and Send back.
5. Press Accept. The notice says it was accepted.

## Commitments

Core ones are in **bold**.

Capturing

1. **Every message from the owner gets an answer: in the inbox, or not saved and why.** A message is never silently
   dropped while the Mac is on.
2. **What is sent goes only to the bot's graphs.** A graph not named for the bot can't be reached from the chat, and
   `grove` refuses the bot a graph whose `allow` doesn't have it, also when it is named.
3. A caption is the note. An album's caption is the note of each of its items.
4. A text is captured as a text, whether it is a thought or a link.

Answering

5. **Only the owner gets an answer, and only what the owner sends is saved.**
6. Each capture gets one notice once it is sorted: where it was filed, that the classifier wasn't sure, or that it
   failed and why. A capture not sorted within 30 minutes gets none.

Going over

7. **A button does what the same step does at the Mac, to the record as the notice showed it.** If the record changed
   since, nothing is done and the notice says why.
8. `/review` goes over what is to go over in the bot's graphs, one record at a time, whoever captured it.

Setup

9. Setup is one command on the Mac and one message from the phone. The token is kept only in the Keychain.

## Actors

| Actor | May do |
| --- | --- |
| The owner | Everything, from the phone: capture, go over, review |
| The bot | Put things in the bot's graphs' inboxes, and take the review's steps the owner presses |
| Strangers on Telegram | Nothing. Their messages are read and ignored |
| Telegram | Carries the messages and files, and keeps them for a day |
| The service and the classifier | As before. The service also keeps the bot running |

## Workflows

**Capture from the phone** (loop): steps 2 and 3 of the golden path. A text, a link, a file or a video is sent the same
way, with or without a caption (commitments 1, 3, 4).

**Hear where it went** (loop): step 4. A notice that the classifier wasn't sure shows its suggestion: the heading, the
type, the place and the reason, under the photo it answers (commitment 6).

**Go over it in the chat** (loop)

1. Press a button under a notice: Accept, Send back, or Try again for one that failed. A notice that wasn't filed, and
   has buttons, ends with "Or correct it on the Mac" (commitment 7).
2. The notice changes to what was done, or says why it wasn't.

**Go over the rest** (loop)

1. Send `/review`. The bot shows the first record to go over, with its buttons and Skip (commitment 8).
2. Each press shows the next, until "Nothing to go over".

**Not saved** (recovery)

1. The bot answers why: too big for a bot (over 20 MB), a kind it doesn't take, such as a voice message, or the graph
   refused it (commitment 1).
2. The owner sends it from the Mac, or again once the cause is fixed.

**Old buttons** (recovery)

1. The owner presses a button under a notice from before the bot restarted.
2. The bot answers that the button is old and to send `/review`, which shows the record again.

**Set it up** (setup): step 1 of the golden path. The configuration gets a `[telegram]` table naming the graphs; setup
writes it with `Life` when it has none.

**Turn it off** (setup): `grove extensions disable telegram`, or revoke the token in @BotFather. What was captured stays.

Not core: choosing the graph per message, correcting in the chat, voice, and asking the bot about the graphs.

## Expectations

| Measure | How it's measured | Expectation | Serves |
| --- | --- | --- | --- |
| The answer "In the inbox" | From sending, the Mac awake, a file of up to 20 MB, p95 | Under 10 s | Loop: capture |
| Messages lost | From the owner, while the Mac was on, with no answer | None | Commitment 1 |
| The notice comes | After the classifier sorted the capture, p95 | Under 30 s | Loop: hear where it went |
| A button is done | From the press to the notice changing, p95 | Under 5 s | Loop: go over it |
| Strangers answered | Messages from others that got a reply or were saved | None | Commitment 5 |

## Behaviours

**A capture through the bot** has the states: received, in the inbox (followed), sorted (filed, unsure or failed),
gone over, or not saved. Received moves to in the inbox or to not saved; in the inbox moves to sorted, or is forgotten
after 30 minutes or a restart; sorted moves to gone over by a button or `/review`, at the Mac, or not at all.

Rules:

1. A message counts as the owner's only when it comes from the owner's account in a private chat with the bot. Every
   other message is marked as read with Telegram and nothing else is done.
2. The owner is claimed once: the first `/start` within ten minutes of setup. Setup run again claims again.
3. A message is marked as read with Telegram only after it was answered. A message that was being captured when the bot
   stopped is captured again when it starts, and may then be in the inbox twice.
4. A text becomes `grove capture --text`. A photo, a file or a video is fetched into a folder of the bot's own,
   captured, and deleted from that folder. A file keeps the name Telegram gives; a photo, which has none, is named by
   the time it was sent, such as `Photo 2026-12-20 14.22.jpg`. A name never places a file outside that folder.
5. The note is the message's caption. An item of an album without a caption of its own takes the album's: the caption
   of the item that carries one. The bot waits two seconds once for the rest of an album that came in part, and an item
   arriving later goes without the album's caption.
6. A capture is followed until it is sorted, and the notice answers the message the capture came from, so the photo
   is right above it.
7. The buttons are the steps the record offers, from `grove classify list`, without correcting. A press runs the step
   at the revision the notice showed. A refusal is shown on the notice, and the record as it is now is shown under it.
8. The bot remembers what its buttons stand for until it restarts. A button from before answers as in Old buttons.
9. Nothing the bot is told by Telegram is written anywhere but the inbox through `grove capture`, and its own folder for
   a file being fetched.

Defaults taken now, to look at after use:

- Any file kind is taken, as `grove capture` takes any. Reopen if things arrive that the classifier can't read.
- A message is answered even when it is the same thing sent twice. Reopen if duplicates become common.

Scenarios:

1. A photo with "for the fencing mask": captured with the note, "In Life's inbox", then "Filed in Life: …" with Accept
   and Send back (rules 4, 5, 6, 7).
2. An album of three photos, the caption on the second: all three are captured with that note, each gets its own
   notice (rule 5).
3. A link alone: captured as a text, and `Life`'s agent may read the page (rule 4).
4. A 30 MB video: "Not saved: a bot can fetch files of up to 20 MB. Send it from the Mac" (commitment 1).
5. A stranger sends a photo: nothing is saved, nothing is answered (rule 1).
6. The owner accepts a filing at the Mac, then presses Accept on the phone: the step is refused as changed since, and
   the notice says so and shows the record as it is now (rule 7).
7. The Mac restarts between the notice and the press: the button says it is old, and `/review` shows the record
   (rule 8).
8. The bot stops while fetching a photo: it is fetched and captured again at the next start (rule 3).
9. A voice message: "Not saved: voice messages aren't taken yet" (commitment 1).

Choices:

- **One graph, no question:** asking per message costs a tap each time, for a choice that today has one answer. Several
  graphs come with stage 2.
- **Marked as read after the answer, not before:** a message is then never lost to a crash, at the cost of a rare
  duplicate, which going over sends back.
- **Notices in memory:** a restart loses only notices, and `/review` covers the rest.

## Interface

| Entry | Flow steps | Frequency | Necessity |
| --- | --- | --- | --- |
| Sending to the bot | Capture | Daily | Core: the way in |
| "In the inbox" or "Not saved" | Capture, Not saved | Daily | Core: commitment 1 |
| Notice with buttons | Hear where it went, Go over it | Daily | Enabler: without it the phone never hears back |
| `/review` | Go over the rest, Old buttons | Weekly | Enabler: the recovery for old buttons |
| `/start` | Set it up | Once | Core: claims the owner |
| `grove telegram setup` | Set it up | Once | Core: the token |
| `grove telegram serve` | Run by the service | Constant | Core |

```
CHAT · answer to a capture                           daily · core
  ↳ (the photo)
  In Life's inbox
States: "Not saved: <why>".

CHAT · notice                                        daily · enabler
  ↳ (the photo)
  Filed in Life: Crafts/Fencing/Mask receipt
  Receipt · "for the fencing mask"
  [Accept] [Send back]
States: "Life isn't sure where it goes" with the heading, the type, the place and the reason, [Accept] [Send back];
"Life couldn't file it: <why>" with [Try again]; after a press, the line "Accepted" or
"Not done: <the refusal>" and the record as it is now. "Or correct it on the Mac" ends the two that weren't filed.
Next likely action: Accept.

CHAT · /review                                       weekly · enabler
  Life: <the heading>
  <the type, the description and the reason, as a notice has them>
  [Accept] [Send back] [Skip]
States: "Nothing to go over".
```

```
$ grove telegram setup
Token from @BotFather: ********
Kept in the Keychain. Now send /start to @<the bot> from your phone. Waiting… (ten minutes)
Answering <the account's name> only. It saves to Life. The service runs it.
```

Errors at setup are one sentence: a token Telegram doesn't know, no `/start` within ten minutes, or the service off
("Start it with grove serve on").

## Parts

```
phone ──Telegram──▶ grove-telegram ──grove capture / classify steps──▶ graph's inbox
                       ▲    │                                              │
       grove serve ────┘    └──grove get (follow)◀── classifier files ─────┘
```

| Part | Job |
| --- | --- |
| `grove-telegram` | Asks Telegram for messages, captures the owner's, follows them, sends notices and takes presses |
| `grove serve` | Starts the bot while it is on, and again when it ends |
| `grove`, `grove-classify` | As before: capture, the review's steps, what became of a capture |
| The Keychain | Holds the token, kept and read with `grove secret` |

Who owns each fact:

| Fact | Written by | Read by |
| --- | --- | --- |
| The token | Setup, into the Keychain | The bot, at start |
| The owner's account and the bot's graphs | Setup, into `config.toml` | The bot, at start |
| What a button stands for, what is followed | The bot, in memory | The bot |
| The record and its revision | The classifier and its steps | The bot, through `list` and `get` |

Contracts:

- **The service and the bot:** the service runs `grove telegram serve` with `GROVE_BIN` and prints each line it says
  into the service's log, as for any extension; it starts it again a minute after it ends. The bot is on as
  [any extension that runs outside graphs](extensions-design.md#which-extensions-there-are) is.
- **The configuration:** `[telegram]` with `owner` (the account's number) and `graphs` (roots, as the graphs' `root`).
  Readers ignore keys they don't know, so the table can grow.
- **The bot and `grove`:** the JSON of `capture`, `get` and `classify list`, and the steps' exit codes, as Grove uses
  them. Nothing new.
- **The bot and Telegram:** the Bot API over HTTPS, asking for messages with a long poll.

Where state lives: what the bot follows and what its buttons stand for live in its memory; a restart loses them, which
costs only notices. Which messages were answered lives with Telegram, as the offset the bot last marked.

Trust: the bot acts as the owner's Mac account, as the service does, with `grove`'s rights. The only input others act
on is a message, and only the owner's are used (rule 1). The token is the one credential; it is in the Keychain, and
never in a log or the configuration.

When a neighbour fails:

- **Telegram down or the network gone:** the bot keeps asking, waiting longer each time up to a minute. Messages wait in
  Telegram for a day.
- **`grove capture` refuses:** the answer says why (commitment 1).
- **The classifier off or slow:** the capture waits in the inbox, and no notice comes after 30 minutes.
- **The Mac asleep:** the service sleeps with it, and the messages are taken when it wakes.

Unproven mechanisms:

| Mechanism | Checked |
| --- | --- |
| The bundled `grove-telegram`, started by the service, reads the token from the Keychain without a prompt, also after a rebuild of Grove.app | Piece 1: an item written and read through `/usr/bin/security`, read again after a rebuild and a new ad-hoc signature of the reader, gave the token with no prompt in a terminal session. Piece 2 has the service start the bundled helper. Yes: seen when the installed Grove.app's service started the bot, on 2026-12-20. If each build asks, the token moves to a file only the owner can read |
| The Bot API allows the above: long poll, files of up to 20 MB, buttons with 64 bytes, a day of keeping | By its documentation |

## Stages

**Stage 1: from the phone into `Life`.**

1. **Setup and texts:** `grove-telegram` with `setup` and `serve`, run by hand; texts from the owner captured into the
   first of the bot's graphs and answered. Includes the Keychain check. Done when a text sent from the phone is in
   `Life`'s inbox and a stranger's isn't (commitments 1, 2, 5, 9).
2. **The service runs it:** `grove serve` keeps it running from `[telegram]`; Grove.app carries it. Done when, after
   signing in, a text sent from the phone lands with no terminal open.
3. **Photos, files and videos,** captions and albums, and the refusals. Done when scenarios 1 to 5 and 9 hold
   (commitments 3, 4).
4. **Notices:** following captures and answering once sorted. Done when scenario 1's notice comes (commitment 6).
5. **Going over in the chat:** buttons, `/review` and old buttons. Done when scenarios 6 and 7 hold (commitments 7, 8).
6. **Two weeks of use:** the expectations and both measures taken, and the defaults taken now read against what
   happened.

Pieces 2 to 6 wait for 1; 4 waits for 3; 5 for 4.

| Golden path | Piece |
| --- | --- |
| 1. Set it up | 1, 2 |
| 2. Send a photo | 3 |
| 3. "In Life's inbox" | 1, 3 |
| 4. The notice | 4 |
| 5. Accept | 5 |

| Core commitment or expectation | Piece |
| --- | --- |
| 1. Every message answered | 1, 3 |
| 2. Only the bot's graphs | 1 |
| 5. Only the owner | 1 |
| 7. A button does the step | 5 |
| Messages lost: none | 1, 3 |

The way back: turn the bot off, and the service stops it; revoke the token in
@BotFather and nothing can reach it. What it captured is in the inbox like any capture, and what it accepted can be
sent back at the Mac.

**Stage 2:** several graphs, with a button per graph under each message and the last used first.

**Later:** voice messages, transcribed on the Mac; correcting in the chat; a reply that adds to the note of a capture.

## Parked

Lower-level points to remember when the pieces are built:

- Telegram's limits on how often a bot may send.
- Where the offset is kept when the bot restarts: Telegram has it.
