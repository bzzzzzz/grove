# Extensions: one way in for all of them

An extension is a program named `grove-<name>` that `grove` runs ([cli-design.md](cli-design.md#extensions)). This
designs how one tells `grove` what it is, so that the service can keep it running, Grove.app can show it, and a graph
can say who may use it, without any of them knowing an extension by name.

## Background and the problem

Four extensions are built: the classifier, the Telegram bot, Upheap and the reader. `grove` names three of them in its
code, to run them outside a graph and to keep them running. Grove.app knows the classifier's commands, and has no way
to open Upheap or the reader. Each extension keeps its secret in the Keychain with code of its own, and serves pages
with a copy of the same guard. Two rules hold only by habit: that the bot never reaches a graph of private documents, `Private`, and that only
a model on this computer reads it. The first is a list in the bot's own table; the second, a setting only the classifier
follows.

## The goal and the scope

One standard way for an extension to join the app. With it: extensions that describe
themselves, a menu and settings drawn from that, their pages in a window of the app, notifications, the review as a page,
and per graph which extensions may use it and which models may read it.

Out of scope: interfaces of an extension's own inside the app, other than a web page; settings forms; schedules; buttons
on notifications; an extension opening another's records.

**Accepted risk.** Extensions run as the person and could read the files directly. The access and model rules stop
mistakes and bugs, not a program that means harm.

## How it's built

```
 extension ──describe, status, url──► grove ──extensions (JSON)──► Grove.app: menu, settings, window
     │                                  ▲                                          ▲
     └──── get, apply, ask, secret, notify ┘ ──────────── a notice's file ─────────┘
```

Everything goes through commands that print JSON, as the rest of `grove` does. The app knows only `grove`.

### What an extension answers

`grove-<name> --describe` prints one JSON object, touches nothing and needs no graph:

```json
{
  "api": 1,
  "title": "Reader",
  "about": "Read every graph in the browser",
  "scope": "person",
  "serves": true,
  "page": true,
  "status": true,
  "needs": [{"config": "graph", "title": "A graph for the tasks"}, {"secret": "token", "title": "The owner's token"}],
  "setup": ["setup"],
  "actions": [{"title": "Look for changes", "run": ["scan"]}]
}
```

Only `api`, `title`, `about` and `scope` are required. Unknown keys are ignored; an `api` above what `grove` knows is an
extension that isn't run, and is listed with why.

| Key | Means |
| --- | --- |
| `scope` | `person`: runs outside any graph. `graph`: runs on one, and `grove serve` runs its `changed` on each graph that lists it |
| `serves` | It has a `serve` that runs until stopped, which the service keeps running while it is on, outside any graph |
| `page` | `url [--path <path>]` prints an address that opens it, on this computer only. Fails when its server doesn't answer |
| `shareable` | Its page may be opened [from another machine](remote-design.md#devices): it shows and changes only what is of the graphs named in the header `Grove-Graphs`, when that is there |
| `status` | `status` prints `{"attention": 4, "line": "4 to go over"}`; for `scope: graph`, of the graph it runs on. One of scope `person` that is about one graph adds its folder as `graph` |
| `needs`, `setup` | What must be there before it can be on: keys of its table in the configuration, and secrets of its own. And the arguments of the command that asks for them in a terminal |
| `actions` | What the app's menu offers beside the page. The app runs one in Terminal, as it may ask something, so what the page or its window does already isn't one |

`serve`, `url` and, for one with a `page`, `open` run outside a graph for any scope. One of scope `graph` that `serves` has one
`serve`, kept while any graph lists it, beside its runs on each. The other commands of a `graph` extension get their graph as today.

`grove` asks for the description when a person or a program runs an extension without `--graph`, to know whether to look
for a graph. It doesn't when `--graph` names one: the extension then runs on that graph. One that can't describe itself
in five seconds still runs by hand, on a graph.

### Which extensions there are

`grove` describes those beside its own binary, and those the configuration names, looked for on the PATH: by a table of
its own, or in a graph's `extensions`. A table without such a program, such as `[notices]`, is no extension's. It never
runs every `grove-*` it finds on the PATH, since describing one runs it. One that is only on the PATH runs by hand, on a
graph, whatever its scope.

`grove extensions` prints them as an array, by name:

```json
{
  "name": "telegram",
  "description": {"api": 1, "title": "Telegram bot", "scope": "person", "...": "..."},
  "on": true,
  "state": "failing",
  "why": "ended with exit status: 1",
  "retry_at": "2026-12-23T10:15:00+01:00",
  "muted": false
}
```

- `description`: what it says of itself, with the defaults filled in. None when it is unusable.
- `on`: for `person`, its table is in the configuration, without `enabled = false`; for `graph`, some graph lists it.
- `state`: `off`, `needs_setup` (with the needs that are `missing`, also when it is off), `stopped` (on, and the service
  isn't running it), `running`, `failing` or `unusable` (both with `why`). A failing `serve` has `retry_at`; a failing
  run on a graph is tried again at the next change.
- `graphs`: for `graph`, those that list it, each with `name`, `root` and, when it isn't run there, the `problem`.
- `muted`: whether its notices are dropped.

With `--status` it also asks each that is on for its `status`, for at most five seconds. `status`, on the extension or on
each of its graphs, is then `attention` and `line`, or `problem`.

`grove extensions enable|disable|mute|unmute <name>` writes the configuration, keeping its comments and order, and prints
the extension as the list does. A `graph` extension takes `--graph`, or the graph of the current folder. Disabling a
`person` extension writes `enabled = false` and leaves its settings; its setup turns it on again. Muting puts its name in
a list:

```toml
[notices]
muted = ["upheap"]
```

What is on is the person's to say: with a chain (see [below](#which-graphs-it-may-use)) these four are refused as
`not_allowed`, and only the list is given. One whose program is gone can still be turned off.

Enabling is refused, with what to run, while a need is missing, and for a graph whose `allow` doesn't have it.

**The service** watches the configuration. It starts what was turned on, stops what was turned off, and starts a `serve`
again when its table changed; a run on a graph ends first. A configuration that can't be read, or is gone, is said in the
log, and what it said before holds. One that runs and can't describe itself any more goes on, and that is said. What lacks
a need, can't describe itself or has a table and no program is looked at again after a minute, then after longer
and longer, up to an hour. When the service is stopped it ends what it runs, and kills after three seconds what doesn't
end; all stay in its process group, so launchd ends them too if the service crashes.

**Its log** holds what the extensions print from `serve` and `changed`. So these never print a record's name or content,
what a person wrote or what a model said: only what happened, how often, and what kind of failure it was. The detail is
kept where the person looks for it, as the classifier's in its `status`.

It tells what it runs in `~/.local/state/typed-graph/service.json`, and holds a lock on `service.lock` beside it for as
long as it lives, so the file of a service that is gone isn't believed. A second `grove serve` waits for the first to
end.

### Which graphs it may use

A graph's entry may say which extensions may use it:

```toml
[[graphs]]
root = "~/Documents/Private"
extensions = ["classify"]
allow = ["classify", "browse"]
models = "local"
```

Without `allow`, any may. `allow = []` is none.

`grove` tells an extension who it is in `GROVE_EXTENSION`, as the chain of those that led to it: the classifier run by
the bot gets `telegram,classify`. Every command on a graph, with that variable set, refuses unless all in the chain are
allowed there, so the bot can't reach `Private` through the classifier. The refusal is `not_allowed`. `grove graphs` leaves
out what the chain may not use. A person's own `grove` has no chain, and is never refused; an extension they run on a
graph that doesn't allow it is refused before it starts. The service doesn't start one there either, and says so.

- The graph is found by the folder itself, its device and number, however its path is written. A graph named twice needs both entries to allow.
- A graph that isn't in the configuration is unrestricted, unless its folder is in one that is, or holds one: then that
  one's `allow` counts, since these are its files.
- With a chain, a configuration that can't be read allows nothing, nor does a link to one that leads nowhere. With no
  configuration at all, nothing is restricted.
- A rule that wouldn't be followed makes the configuration one that can't be read: a key of `[[graphs]]` that isn't known
  and isn't a table, `allow` or `models` anywhere but right under a `[[graphs]]`, or a list of tables by another name.

### Which models may read it

`models = "local"` on a graph's entry allows only a model that runs on this computer. `grove ask` is the one way an
extension asks a model about a graph's content:

```
grove --graph <root> ask         stdin: {"question": "...", "schema": {...}, "record": "Inbox/scan0042"}
                                 stdout: the answer, as the agent gave it
grove --graph <root> ask --who   {"agent": ["claude", "-p", "..."], "destination": {"kind": "goes", "to": "claude"}}
                                 or {"ollama": "qwen3.5:9b", "destination": {"kind": "stays", "on": "this Mac"}}
```

It copies the record's files to an empty folder, without symlinks and what the settings ignore, and asks the graph's
agent, a command or a model of Ollama ([the contract with it](service-design.md#parts)). What a command prints on its
error output passes through. In place of `record`, `sample` is a text to try the agent with, given as the file
`sample.txt`. `--who` prints the agent as the configuration names it and asks nothing: the classifier words its question
by it, and shows the agent in its `status`. With it comes the [destination](../ux.md#the-destination), where the files
go when the agent is asked, so that no extension or page works that out for itself.

**Which agent.** The first of these that is set:

| | In the configuration |
| --- | --- |
| 1 | `ask.agent` or `ask.ollama` on the graph's entry |
| 2 | `classify.agent` or `classify.ollama` on the graph's entry |
| 3 | `agent` or `ollama` under `[ask]` |
| 4 | `agent` or `ollama` under `[classify]` |

The `classify` ones are where the agent was named before others could ask it, so a configuration from then works. An
empty one counts as set, and is no agent. It is an error, and nothing is asked, when one table names both, when the graph
is in the configuration twice, when a key of `ask`, `classify` or a graph's entry isn't known, when a graph's
entry or an agent is in another table, such as `[graph]`, and when the graph isn't in the configuration but an entry with an agent or `models` leads to no graph: that may be the one that was meant.

**What `models = "local"` refuses.** Any command, whatever it runs, since `grove` can't tell where a command sends what
it reads. A model that Ollama asks its servers about is refused for every graph. Both refusals come before the graph is
read or a file is copied. The entries that count for a folder are the same as for `allow`, and one of them saying it is
enough. Any other value of `models` makes the configuration one that can't be read, and then nothing is asked.

**Refusals** are `{"code", "message"}` as the last line on stderr:

| Exit | Code |
| --- | --- |
| 1 | `io`: the copy couldn't be made |
| 2 | `invalid_question`: the input isn't as above. It says where, and never repeats what is there |
| 3 | `too_much` for a local model; `unsupported`, for the graph's root |
| 5 | `agent_not_started`, `agent_failed`; `ollama_failed`, which a model on a server is too |
| 6 | `no_agent`, `invalid_config`, `not_local` |

**Limit.** An agent that Upheap's `upheap work run` starts is the person's own tool in a folder of their choosing. It
isn't asked through `grove`, and the rule doesn't reach it.

### Secrets

`grove secret set <name>` reads a secret from stdin, one line of ASCII, and keeps it in the login Keychain; `get` prints
it; `has` says by its exit code, 0 or 4. The
item is the service `grove-<extension>`, account `<name>`, as Upheap's and the bot's are now, so theirs are found. The
extension is the last of the chain, so without `GROVE_EXTENSION` the command refuses. `delete` deletes it. Where there is no
Keychain it is a file ([other machines](remote-design.md#where-there-is-no-macos)). Whether one is there is asked
without reading it, which never prompts.

### Notices

```
grove notify         stdin: {"title": "Call the bank", "body": "A question for you", "open": "/i/UP-12", "key": "UP-12"}
```

Only `title` is required. A click opens the extension's page at the path `open`, or shows the file `reveal`, a full path,
in the Finder; a notice has one of them at most. One with the `key` of an earlier one from the same extension takes its
place. It comes on stdin, as `ps` shows arguments to every account on the computer, and nothing it says is ever
logged or repeated in a refusal.

`grove` writes it with the extension's name, the last of the chain, as `"extension"`, to a file of its own in
`~/.local/state/typed-graph/notices/`: the folder's mode is 0700 and the file's 0600, and it is written aside and then
moved there, so nobody reads half of one. Its name is a ULID and `.json`, in the order of time.

- Without a chain it is refused as `not_an_extension`. The service itself leaves its notices as `service`.
- For one that is muted nothing is written, and the command succeeds.
- `title` and `key` are cut to 200 characters and `body` to 500, and a control character becomes a space. An `open` or
  `reveal` of more than 4096 bytes is left out.
- `open` is checked as `url --path` checks a page, by the same code (`crates/pages`): it starts with one `/`, with no `/`
  or `\` after it, and holds no control character; what an address can't hold is encoded. A wrong one, two targets, an
  empty title and a key that isn't known are refused as `invalid_notice`, with exit 2.
- At most 100 wait: the oldest go first. One older than a day is deleted unshown, by `grove notify` or by the app.

Grove.app watches the folder, and at its start takes what waits there. It deletes each file and shows it, with the
extension's title under the notice's; a file it can't read as a notice, or of more than 64 KB, is deleted only.
A `reveal` outside the configured graphs does nothing. When the person refused notifications, the files are deleted all the
same.

**From another machine:** the extension `remote`, and no other, may say in `from` whose a notice is, `classify@home`. See
[graphs on another machine](remote-design.md#notices), also for the copy that is left for other machines.

**The service** sends one when a `serve` has failed three times in a row, about three minutes after the first, with the
extension's title and nothing it printed. The next comes only after a run that lasted a minute, or other settings.
`service` can be put in `muted` by hand.

**`grove capture --tell`** asks for a notice about what becomes of that capture. It leaves a note in the graph's
`.typed-graph/tell/`: a file with `{"path": "Inbox/scan0042.pdf"}`, written under the lock that filing the capture
takes too. Where the graph's entry lists no extension, it leaves none, as nothing would be told.

The classifier, when it suggests something for such a capture, takes the note away and sends the notice, with the notes'
folder locked from before the change until after: of two runs at once, the one that made the change tells, once. After a
run over the inbox it drops the notes whose capture doesn't wait any more, and those older than three days. Any `grove
capture` drops the old ones too, so none stays where the classifier was turned off. The notices:

| | Title | Body | A click |
| --- | --- | --- | --- |
| Suggested | Suggested for Life | Its name in the inbox, and the place | Opens `/g/<graph>/<record>`, in the review |
| Unsure | Life isn't sure where it goes | Its name in the inbox | The same |
| Failed | Life couldn't find a place for it | Its name in the inbox, and why | The same |

Grove.app captures with `--tell`, so a run
over a whole folder stays silent.

**Upheap** tells what the person's agents leave for them. The server reads what waits before and after each change that an
agent makes in its run, or that the loop makes, from the source `grove upheap status` counts. What the person does in the
web app or the command line, and what comes from the graph's files, tells of nothing. The title is the item's, the key its
key, and a click opens its page:

| | Body |
| --- | --- |
| A question or a request | "Asks: …" or "Asks you to do this: …" |
| A review, or a proposal to close | "Ready for your review: …" or "Proposes to close it: …" |
| A failed run | "Its agent's run failed: " and why. Not one the person stopped |
| The third in a row, where the item is stuck | "Its agent failed 3 times in a row: " and why |

They are sent after the answer to the agent, one after another, and one that can't be sent is only missed. Three things
aren't told: a run that reached its stage and asked nothing, as it waits for nobody; a run that went quiet and was never
finished, as nothing happens at that moment; and what an agent does with the person's own token outside a run, as it can't
be told from the person.

### Pages

The app has one window for each page, or one for all while `home` is on ([below](#one-address)): a web view that opens what `url` prints. It loads only `http` addresses at
`127.0.0.1` or `localhost`, on the port `url` gave; any other link opens in the browser. The page gets no way to call the
app. Downloads are saved to Downloads. When the extension isn't running, the window says so, with a button that turns it on.
The path the app gives `url` holds the query and the fragment too, as it stands in an address. A page that needs a sign-in
answers 401 or 403 without one, and the app then asks for a new link. Upheap's pages don't: its web app is sent to anyone,
finds out from its API that the session is gone, as after a restart of the server, and shows a page that says so. Reloading
the window signs in and goes to the app.

A path starts with one `/`, followed by neither `/` nor `\`, and has no control characters. The command refuses any other,
and a server that signs in checks it again.

The servers share a crate, `crates/local`: the guard on `Host` and `Sec-Fetch-Site`, serving the web app with its
headers, HTML blocks and their frames, the one-time sign-in codes, and a session in memory, the port in the
configuration, and the parts and files of a record. A page that writes needs a sign-in. The reader needs one only to
save a text: anyone who reaches its port may read, as before it could write, so a bookmark still opens. A code is good
for a minute, once, and stands for the page to land on, which the link itself doesn't name. The command that makes a
link gets its code from the running server, and shows who it is by a secret both can read.

### One address

`grove home`, an extension like the others, holds all pages under one address, with a bar to switch between them. It lists
what is on and has a `page`, asks each extension's `url` for a link, and shows that in a frame. `/browse/g/Life` is
`/g/Life` of the page of `browse`. A phone gets the same web app from `grove share`
([remote-design.md](remote-design.md#a-phones-browser)), which answers the same two requests, `GET /api/pages` and
`GET /api/pages/<name>/address?path=`.

- **Frames, and not folders of one server.** Each page keeps its own server, sign-in and origin. In folders of one origin
  every app would need to know its folder, and a script of one page could do anything on another. A frame that was opened
  stays, so switching loses nothing and is instant.
- **Who may frame a page:** only this one, at `http://127.0.0.1:<port of [home]>`, which every page names in
  `frame-ancestors` (`crates/local`, `shell`). The guard lets a frame on another port open a page, by `GET` alone, and the
  browser shows it only in the right one. A server reads the port when it starts. `share` and `remote` put the address of
  their own end in its place.
- **Getting in.** Whoever is let in here can open every page signed in, so nothing is told without the cookie, which
  `grove home url` leads to with a link that works once. It is good for 90 days and outlives a restart, so that a bookmark
  works: the hashes are in `~/.local/state/typed-graph/home/browsers.json`.
- **What a page and this one say to each other**, by `postMessage`, in `web/shared/src/shell.ts`. A page of any extension
  can do the same; one that says nothing is shown all the same, but its place isn't in the address and isn't kept.

  | From the page | |
  |---|---|
  | `{"grove": "at", "path", "title"}` | Where it is: at the start, and at each change |
  | `{"grove": "theme", "theme"}` | The person picked `system`, `light` or `dark` |
  | `{"grove": "signed-out"}` | Its session has ended. It gets a new one without being loaded again |

  | To the page | |
  |---|---|
  | `{"grove": "hello", "address", "theme"}` | The answer to `at`. `address` is the page's folder here, for links to another tab |
  | `{"grove": "theme", "theme"}` | It was changed, for all pages |
  | `{"grove": "signed-in", "ok"}` | The answer to `signed-out` |

- **Grove.app** goes to a page in the open window by calling `groveShow(address)` on it, as loading it again would lose what
  is half written in the others.
- **A phone's keyboard and margins** aren't told to a frame. So this page takes the part of the screen that is left, and keeps
  the margins itself.

Upheap uses the crate for all but the guard and the session. Its API takes a session or a token on every request and a
header of its own on every write, and its sessions are in its database. Its `domain` takes only the part that knows no
HTTP.

### The review

The review is a page of the classifier: `grove classify serve`, on port 4872 or `[classify] port`, signed in through the
link `url` prints. [The guide](../../user/classify.md) says what it does. `/` lists the graphs, `/g/<graph>` goes over
one, and `/g/<graph>/<record>` opens it at a record, with or without the file's extension.

- **Its graphs** are those `grove graphs` gives it that list `classify` in their `extensions`, and those that only allow
  it and have suggestions, which another agent made. They are read at each request, so a change to the configuration
  holds at once.
- **Its steps** are those of `grove suggestions`, each at the `basis` the page was shown, and two that change a
  suggestion first: `correct` puts the form in its place, and `change` gives one edit another value or takes it out.
  What is changed in the form is saved when it is accepted.
- **A comment** only marks the suggestion as asked, and a dropped file or a note is only captured: the service then runs
  the classifier, as for any change to the graph. While something waits or is asked, the page reads the list every
  three seconds. So without the service, nothing comes.
- **A dropped file** is sent as the body of a request, up to 256 MB, with its name and the comment in headers. It is
  written to a folder of its own and captured from there. A name that isn't only a name is refused.
- **What a browser can't draw** gets the thumbnail that macOS's `qlmanage` makes, of a copy that is deleted after, in
  `~/.local/state/typed-graph/classify-pictures/`, which the server empties when it starts and stops: a file is up to 256 MB, two are made at once, and each has ten seconds. A picture is sent as it is up to
  64 MB, a text is shown up to 1 MB. Anything else shows its name and size.
- **The secret** that `url` shows the server is its own `token`, made at the first start, once the port is taken, so of
  two servers only one makes it.
- **The log** has the start, and failures by their kind.

The app's own review window and all it knew of the steps are gone. It still names the classifier in one place: it asks
`grove classify status` of each graph, for where captures go, which the bar shows, and how many wait or are to be gone
over, and the graph's line in the menu opens the classifier's page.

Capturing stays the app's own: the bar, its keys and the drops on the icon need the Mac's interfaces, and must be instant.

## Choices

- **A command, not a manifest file.** An extension is one executable; a file beside it could be missing or out of step.
- **`allow` on the graph, not a list on each extension.** The rule is about `Private`: it is said once, there, and holds
  for the extension installed next year.
- **No `allow` means any.** A configuration of today keeps working.
- **`--who`, not an agent in each answer.** The question for a command differs from the one for a local model, so it is
  needed before asking.
- **Notices as files, not a socket.** They wait when the app isn't running, and nothing has to listen.
- **A note on the capture's path, not a field on the record.** It is about one person's Mac, and would be in the graph's
  history. That the capture waits, was moved or is gone is seen by looking.
- **`enabled = false`, not a deleted table.** Turning the bot off mustn't forget its owner.

## Stages

- [x] 1. Descriptions, `grove extensions`, the service using them, `allow`, `grove secret`.
- [x] 2. `grove ask` and `models`.
- [x] 3. The app's menu and settings.
- [x] 4. The shared crate, `url`, and the app's window.
- [x] 5. `grove notify` and `capture --tell`, with Upheap, the classifier and the service using them.
- [x] 6. The review as a page.
