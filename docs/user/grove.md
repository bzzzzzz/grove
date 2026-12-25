# Using grove

What each part does and how to set it up: the command line, the classifier, the service, Grove.app, the Telegram bot, the
reader, Upheap and the Obsidian plugin. What the project is for is in the [README](../../README.md).

## The commands

`grove`, the command-line tool, is in Rust. `cargo build` builds it. So far it reads, searches and writes a graph kept
as files, and prints JSON:

```
grove [--graph <dir>] init [<dir>]    # makes a folder a graph; the folder's files become its records
grove [--graph <dir>] get <ref>
grove [--graph <dir>] tree [<ref>] [--depth <n>]
grove [--graph <dir>] describe [<ref>]
grove [--graph <dir>] check [<ref>]
grove [--graph <dir>] query <query> [--scope <ref>] [--service]
grove [--graph <dir>] search <words> [--scope <ref>] [--type <type>]... [--service] [--replaced] [--by words|meaning|both]
grove [--graph <dir>] apply [--dry-run] [--revision <ref>=<rev>]... [--author <author>] [--reason <text>] [--as person|agent]    # the edits as JSON on stdin
grove [--graph <dir>] capture <file or folder> [--note <text>] [--tell]    # or --text <text>: copies it to the graph's Inbox
grove [--graph <dir>] <name> [<args>...]    # runs the extension grove-<name>, from beside grove or the PATH
grove watch                           # prints a line whenever the graph changes, until you stop it
grove serve [on|off|status]           # runs the extensions of your graphs whenever one changes
grove telegram setup|serve            # the Telegram bot, see From the phone
grove browse serve|open               # a reader of all your graphs in the browser, see Reading in the browser
grove home serve|open                 # the pages of all extensions under one address, see home.md
grove share add|link|list|remove <device>  # lets another computer or a phone of yours use graphs of this one
grove remote add <name> <address>     # uses the graphs of another computer, see remote.md
grove extensions [--status]           # lists the extensions and how each stands
grove extensions enable|disable <name>    # turns one on or off, see The service
grove graphs [--folders]              # lists the graphs of your configuration, and whether each can be used; what each holds
grove guide                           # every command with its flags, and instructions for agents, in one read
```

`init` writes only `graph.toml` and prints what `check` prints. An extension gets the graph's root as `GROVE_ROOT`, the
`grove` that ran it as `GROVE_BIN`, the version of the commands as `GROVE_API` and who it is as `GROVE_EXTENSION`. A `<ref>` is a path from the graph's
root, or `id:<id>`. Without `--graph`, `grove` looks upwards from the current folder for `graph.toml`. For a graph in
your configuration (see [the service](#the-service)), the name of its folder will do: `--graph Life`. A `<query>` is in
the query language of [the specification](../dev/work/model-spec.md#the-query-language), such as
`where type = note order by title`.

To have Claude Code look things up in your graphs and keep what is worth finding again, install [the plugin](claude-code.md).
Tell any other agent to run `grove guide` first, for example in its `AGENTS.md`: the guide says how to find, read and
change records, and to mark what it writes as an agent's.

## Searching

`grove search` and the reader's ⌘K find the records where every word appears: in the name, title, aliases, fields or
text. Part of a word is enough, and Latin letters find Cyrillic words and the other way round.

The text of documents is searched too: PDF, Word, Excel, PowerPoint, OpenDocument, EPUB, saved mail, web pages, and any
file that is text itself. The old `.doc` and RTF are read on a Mac only. A scan or a picture holds no text, so it is found
by its name and fields.

With the service running (`grove serve on`), files are read in the background as they change, and an answer takes
hundredths of a second. Without it a search reads what is new first, which takes seconds.

**By meaning.** With a model for it, a search also finds what says the same in other words or in another language:
“pancakes for breakfast” finds “Оладьи”. The model runs on this computer, so nothing leaves it, and a graph with
`models = "local"` is searched so too. Install [Ollama](https://ollama.com), have it running, and get the model, about
600 MB to download:

```
ollama pull embeddinggemma
```

Then name it in `~/.config/typed-graph/config.toml`:

```toml
[search]
model = "embeddinggemma"
```

The service then reads the graphs for their meaning: notes in seconds, a shelf of books in some minutes, once. Records
found only so have `"foundBy": "meaning"`, and `--by words` leaves them out. Another embedding model of Ollama's works
too; when you change it, everything is read again. One that Ollama runs on its servers is refused.

What was read is kept in `~/.local/state/typed-graph/search/`, where only you can read it. It can be deleted at any time,
and it goes by itself when a graph leaves your configuration.

## Leaving things out

A file or folder whose name starts with a dot isn't part of the graph, nor is anything in it. To leave out others, such
as the workspaces of a coding project whose page is in the graph, name them in `.service/settings/.node.toml`:

```toml
type = "settings"
ignore = ["Code/*/workspaces", "**/node_modules", "**/*.psd"]
```

Each is a path from the graph's root, where `*` is any text in one name and `**` any number of folders. `grove` doesn't read
what is left out, the service doesn't react to it and the classifier's agent isn't given it. Deleting or moving the
folder it is in, through `grove` too, takes it along.

## The classifier

The classifier files what you drop into a graph's `Inbox` folder: an agent says what each file is and where it
belongs, and `grove` checks that the graph can take it. It is an extension of its own, so install both. Grove.app carries both.
[Homebrew](../../README.md#try-it) installs the app and puts `grove` in the terminal. Settings › Install the grove command
puts `grove` and Upheap's `upheap` there, in `/usr/local/bin`. Without the app, from a checkout:

```
cargo install --path crates/grove
cargo install --path crates/classify
```

For a short name, `ln -s grove ~/.cargo/bin/tg`.

```
grove classify on              # once for each graph: adds the Inbox folder and the fields it writes, tries the agent
grove classify run             # files what waits in the inbox
grove classify run Inbox/scan  # one file, also one that failed or wasn't sure before
grove classify run Projects    # describes what is filed already: a type and fields for all in there that has no type
grove classify review          # goes over what was filed and what wasn't: accept, correct or send back
grove classify open            # the same in the browser, for all your graphs, while the service runs
grove classify list            # what is to go over, as JSON, in the order the review goes
grove classify accept <path> --revision <rev>   # for an app, as the review's keys: confirms a record
grove classify back <path> --revision <rev>     # puts a filed record back in the inbox
grove classify retry <path>                     # asks the agent again about one that failed
grove classify correct <path> --draft           # prints the text to correct; with --revision <rev>, reads it on stdin
grove classify ask <ref>       # prints the answer about one file and writes nothing
grove classify status          # where the captures go, and how many wait, are unsure, failed or filed
```

A file the agent is sure of moves to its place, with a type, a name and fields, and is marked as written by an agent.
One it isn't sure of stays in the inbox with its best answer, and one whose answer can't be used stays with the reason,
both under `classify` in the file's metadata. A name already taken gets a number.

The page, its keys and its security are in [classify.md](classify.md).

In the review, accepting marks what the agent wrote as confirmed by you. Correcting opens the place, the type, the name
and the fields in your editor (`$VISUAL`, `$EDITOR`, or `vi`). Sending back puts the file in the inbox under its old
name, without what the agent wrote on it.

What is filed already can be described where it is: `grove classify run` with a folder, or `/` for the whole graph.
Names and places stay, and the review shows these too. There, going back leaves the file where it is, as it was before.

Comments you put in a metadata file stay when `grove` changes it. One on the line of a value goes when the value does.

To tell the agent what belongs in a folder, say so in the folder's `.node.toml`:

```toml
description = "Plain handles, 3 mm leather"
```

A file can also be captured from anywhere, with a note on what it is or where it belongs, or a thought written down:

```
grove capture ~/Downloads/IMG_4032.heic --graph Life --note "receipt for the fencing mask"
grove capture --text "A jig for punching belt holes" --graph Life
```

The file is copied, and a taken name gets a number. The note becomes the file's `description`, which the agent goes by
and which stays when the file is filed. A text becomes a Markdown note named by its first words.

The agent is a command you name in `~/.config/typed-graph/config.toml`. For Claude Code, installed and signed in:

```toml
[ask]
agent = ["claude", "-p", "--restricted", "--safe-mode", "--tools", "Read", "--strict-mcp-config",
         "--no-session-persistence", "--model", "haiku", "--json-schema", "{schema}"]
```

`grove ask` runs it, for the classifier or any other extension. The file itself, and the names of the folders and files in the graph, go to the model this command uses. The options
above hold Claude Code to reading the one file it is given. Any command will do that reads the question on its input,
finds the file in the folder it is started in and prints the answer as JSON; `{schema}` is replaced by the answer's
JSON Schema.

A note that holds a link, as the app sends one, is told to such a command as a link to open. For Claude Code to open it,
name `WebFetch` too: `"--tools", "Read,WebFetch", "--allowedTools", "WebFetch"`. The page's address then goes to
Anthropic, which fetches it, and what the page says may steer the answer. A local model isn't told.

## The service

With the service on, a file dropped in the inbox is filed within a minute, with no command. Name your graphs in the
same `~/.config/typed-graph/config.toml`, and the extensions to run for each:

```toml
[[graphs]]
root = "~/Projects/crafts"
extensions = ["classify"]
```

```
grove serve on     # has it run in the background, now and after each sign-in (macOS)
grove serve off    # stops it, for good
grove serve status # whether it runs in the background, as JSON
grove serve        # runs it in this terminal, until you stop it
```

The service follows the configuration: a change to it holds within a few seconds, and only what changed is started or
stopped. Run `grove serve on` again when you installed `grove` elsewhere or the agent's command moved, as it keeps the
`PATH` it was turned on with. What it does is in `~/Library/Logs/grove.log`:
how many files each run filed and what kind of failure stopped one, but no file's name and nothing the agent said, which
`grove classify review` and `status` show. What was dropped while it was off is filed
when it starts.

`grove extensions` prints each extension as JSON: whether it is on, whether the service runs it, and what is wrong when it
doesn't. `--status` adds what waits for you in it. Turning one on or off writes the configuration, with your comments kept:

```
grove extensions enable classify --graph Life   # one that runs on a graph, for that graph
grove extensions disable telegram               # one that runs by itself; its settings stay
```

A graph can say which extensions may use it. Any other is refused there, also when it goes through one that may: the
Telegram bot can't reach this graph by asking the classifier. Without `allow`, any may; `allow = []` is none. You
yourself are never refused. This stops mistakes, not a program that means harm, which could read the files itself.

```toml
[[graphs]]
root = "~/Documents/Private"
extensions = ["classify"]
allow = ["classify", "browse"]
```

When the agent can't be run, because you are offline or signed out, files wait in the inbox, and `grove classify review`
says why. They are tried again at the next change in the graph, when the service starts, or with `grove classify run`.

A graph can have an agent of its own, as `ask.agent` in its entry. Without one it gets the agent under `[ask]`. An agent
named under `classify` in either place, as it was before, counts where `ask` names none. `grove classify on` prints which
agent a graph has, and a change holds from the next question on.

The service also keeps your graphs read, so that `grove` and every app that uses it (the reader, Grove.app, Obsidian, the
classifier, the Telegram bot and Upheap) get an answer in milliseconds, and not after reading the whole folder. You see
no difference but the time: what is on disk is what you get, also right after a file changed. After you update `grove`,
run `grove serve on` once: a service of the old version doesn't answer the new one.

## A model on your own computer

For documents that shouldn't leave the computer, name a model that [Ollama](https://ollama.com) runs on it, in place of
a command. Install Ollama, 0.18 or newer, have it running and get the model, about 8 GB to download:

```
ollama pull qwen3.5:9b
```

```toml
[[graphs]]
root = "~/Documents/Private"
extensions = ["classify"]
models = "local"
ask.ollama = "qwen3.5:9b"
```

`models = "local"` has `grove` refuse any command for this graph, before it copies a file, also one you name by mistake.
It holds for every extension that asks through `grove`, and any other word there is an error.

The graph then never gets the agent under `[ask]`, also when Ollama isn't running: files wait until it is. A model
that Ollama runs on its own servers is refused. The model reads text, Word documents, pictures and the first three pages
of a PDF, and judges other files by their name. It makes more mistakes than a large hosted one, so look over what it
files. `qwen3.5:9b` needs about 11 GB of memory while it works.

macOS asks before a program reads `Documents`, `Desktop` or `Downloads`. For a graph in one of those, allow `grove` when
asked, or under Privacy & Security in System Settings.

## Grove

Grove, in `app/`, is a Mac menu bar app that hands a typed thought to a graph's inbox with `grove capture`. Install
it with `brew install --cask bzzzzzz/tap/grove`, or build it with `app/build-app.sh` (it needs cargo and npm) and copy
`app/.build/Grove.app` to `~/Applications`. Then open it. ⇧⌥Space opens the bar over any
app: Enter sends, Tab changes the graph, Esc closes and keeps what was typed. It posts a notification when a capture is filed or left unsure, and
macOS asks once whether to allow it. It also takes files, folders and pictures, dropped on the bar or pasted with ⌘V, with the
text as their note, or dropped on the menu bar icon, which opens the bar with them. Clicking a notification shows the filed file in the Finder
(its graph's folder when it has moved), or for one left unsure or failed opens the classifier's page at that record. The menu bar icon shows how many things wait for you; its menu says how many wait in each graph and
opens [the classifier's page](classify.md) for going over what was filed there, and names each capture that failed, which you can try again, put back in the
bar or throw away. Below the graphs the menu has the extensions that are on and have a page, such as the reader and the classifier: choosing one
opens it in a window of its own, or in one for all of them once you turn on [`grove home`](home.md), where links to other sites open in your browser and files are saved to Downloads. Settings in the
menu changes the keys, has it start at sign-in, and turns the extensions and their notifications on and off, or starts the setup of one
in Terminal; when `grove`, the configuration or the
service is missing, a window says what and the command that puts it right.

Extensions have notifications too, which open their page or a file; turn them off for each in Settings. The service posts one
when an extension it keeps running has failed three times in a row. To have one for a capture you make in a terminal, add
`--tell` to `grove capture`. What comes while Grove isn't running is shown when it starts, if it is less than a day old.

The app carries its own `grove`, `grove-classify`, `grove-telegram`, `grove-browse`, `grove-home`, `grove-upheap` and `upheap` in `Grove.app/Contents/Helpers` and runs those first; the ones in
`~/.cargo/bin` and the other folders are used only when it has none, as under `swift run`. `grove` finds its extensions
beside itself, so the one linked into `/usr/local/bin` does too. The terminal and Obsidian look in `~/.cargo/bin` before
`/usr/local/bin`, and a service turned on by another `grove` keeps running that one. So to switch, remove the cargo ones
with `cargo uninstall grove grove-classify grove-telegram grove-browse grove-home` (and `upheap`, `grove-upheap` if you installed them), then run `grove serve on` once.

`brew upgrade` closes Grove, so open it again, and run `grove serve on` to have the service use the new version. Before
moving from a Grove.app you built to Homebrew's, delete yours, so there is only one.

## From the phone

A Telegram bot takes what you send it into a graph's inbox, so a thought from a walk is where the classifier finds it.
It answers you only. It takes texts, and links, which are texts, and photos, files and videos of up to 20 MB. The
caption you send with one is its note, and an album shares its caption. Voice messages and other kinds are answered with
"Not saved". Once the classifier has sorted a capture, the bot answers it again, replying to your message: where it
was filed, or that it wasn't sure or failed, and why. It asks for up to 30 minutes after the capture, and forgets what
it was asking about when it restarts.

The notice carries buttons for the steps of the review: Accept, Send back and Try again, as the record offers them.
`/review` goes over everything still to go over, one record at a time, with the same buttons and Skip. A button from
before the bot restarted says so and asks you to send `/review`. Correcting is done on the Mac.

1. Make a bot: write to @BotFather in Telegram, send `/newbot` and keep the token it gives.
2. Name the graph the bot saves to as a `[[graphs]]` in `~/.config/typed-graph/config.toml`, as for the service above.
3. Run `grove telegram setup`. It asks which of your graphs the bot saves to, then for the token, which it checks and
   keeps in the macOS Keychain, not in a file. It then waits ten minutes for you to send `/start` to the bot from your
   phone: the account that does is the owner, and the only one the bot answers. Run it again to change the token or the
   owner. Telegram lets one program at a time read the bot's messages, so setup stops the service while it waits, and
   turns it on again at the end.
4. Run `grove serve on`, if the service isn't on: it keeps the bot running, and starts it with the next sign-in. Each
   text you send is saved, and the bot answers "In Life's inbox", or "Not saved:" with why. Messages from anyone else
   are marked as read and nothing else is done. Telegram holds what came while the Mac was off for up to a day. To
   try the bot without the service, run `grove telegram serve` in a terminal.

Setup writes the owner, and the graph if it asked, in the configuration:

```toml
[telegram]
owner = 123456789
graphs = ["~/Documents/Life"]
```

The bot saves to the first of `graphs`. Everything you send goes through Telegram's servers. To turn it off, run
`grove extensions disable telegram`, or revoke the token in @BotFather.

## Reading in the browser

`grove browse` reads every graph of your configuration in the browser: each graph's tree, and each record with its
fields, its text, its children and the links to it, in Upheap's look. Links in the text open their records, and images
from the graph load; ⌘K searches the graph; `mermaid` fences draw as diagrams and `html` fences show live in a sandbox.
It edits a text only when you save it, and answers only on `127.0.0.1`; pages from other sites are refused. Run `grove
extensions enable browse`, which adds the table below to the configuration, and the service keeps it running; `grove
browse open` opens it in the browser. It shows the graphs that allow it. Without the service, run `grove browse serve`
in a terminal. The guide, with what it shows and its security, is [browse.md](browse.md).

```toml
[browse]
port = 4871     # as without it
```

## Upheap

Upheap, a ranked todo list whose agents do the work in it, runs on a graph for you alone: its items are records in a
graph, and `grove upheap serve` answers its web app and its API on `127.0.0.1`, kept running by the service. Run `grove
upheap setup` (`--graph` names the folder, `~/Documents/Tasks` by default, which it makes with `grove init` if it isn't
there; `--folder`, the folder in it that holds the tasks, `Tasks` by default; `--port`, 4870), which names it in the
configuration, keeps a token for you in the Keychain, and points the `upheap` command line at the server. The service,
if it is on, then starts the server; if not, run `grove serve on`. `grove upheap open` opens the web app in the browser,
signed in, through a link that works once. The `upheap` command line talks to the server with the token, with nothing to
sign in to. The server puts that token back, named "This Mac", at every start, so revoking it in the web app lasts only
until the next start; to replace it, change it in the Keychain (the item `grove-upheap`, account `token`). The command
line sends it only to the server at the port in `[upheap]`. Edits to the graph's files are read again within a few
seconds. The graph may hold anything else beside that folder; Upheap leaves it alone.

To have agents work the list, leave a worker running in a terminal of its own. It claims the highest-ranked item sent to
an agent, runs Claude Code on it with the heap's context and a token that can do only what a run may, and records what
the agent did, asked or handed over for review:

```
upheap heap use tasks
upheap work run --tool claude --root ~/agent-runs
upheap item add "Rotate the staging certs" --need expected --effort s --send
```

Questions and reviews wait for you under Waiting for me in the web app. The plugin
`upheap` has an interactive session in Claude Code or Copilot CLI use the list ([its guide](upheap/claude-code.md)). The
[user's guide](upheap/README.md) covers ranking, the loop, what a run can reach, and tokens.

```toml
[upheap]
graph = "~/Documents/Tasks"
folder = "Tasks"   # in the graph; every heap is in it
port = 4870
```

## In Obsidian

A graph's folder opens in [Obsidian](https://obsidian.md) as a vault. The plugin in [obsidian/](../../obsidian) adds what
Obsidian can't read by itself. It only reads, and it asks `grove` for everything, so install `grove` first. It works on
a computer, not on a phone. To build it and put it in a vault, with Node 24 or later:

```
cd obsidian
npm ci && npm run build
mkdir -p ~/Projects/crafts/.obsidian/plugins/typed-graph
cp main.js manifest.json styles.css ~/Projects/crafts/.obsidian/plugins/typed-graph/
```

Then turn on "Typed graph" in Obsidian's settings, under Community plugins.

- **The side panel,** opened by the shapes icon in the left ribbon, shows the open file's type, fields, links both ways
  and problems, and marks what an agent wrote and nobody has confirmed. A link opens the record's file; a folder
  without one is shown in the panel, and a folder also shows the types to use in it, with their fields.
- **The block at the top of a note,** between two lines of `+++`, shows as a box with the note's type and fields. While
  editing, a click on it shows the text.
- **A query in a note** is a code block of the language `tg`, shown as a table with a column for each field found,
  but for groups of fields:

  ````
  ```tg
  where type = template and material ~ "leather" order by title
  ```
  ````

Obsidian doesn't know of the `.toml` beside a file. Moving or renaming a file in Obsidian leaves its type and fields
behind, so move such a file together with its `.toml`.
