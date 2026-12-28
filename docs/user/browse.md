# Reading your graphs in the browser

`grove browse` is a reader for every graph in your configuration (`~/.config/typed-graph/config.toml`): `Life`,
`Private`, the Upheap graph, any other. It runs a small web server on your Mac and shows each graph's tree and each
record, the way Upheap shows a document. It changes only what you save: [a record's text](#editing) and
[its fields](#changing-a-field), and what you [confirm](#confirming-what-an-agent-wrote).

## Starting it

Turn it on:

```sh
grove extensions enable browse
```

This adds a `[browse]` table to the configuration, and the service then keeps the reader running, within a few seconds.
If the service isn't set up yet, run `grove serve on`. The table may name a port; 4871 is the default.

```toml
[browse]
port = 4871
```

To turn it off, run `grove extensions disable browse`. To open it:

```sh
grove browse open
```

It opens `http://127.0.0.1:4871/` in your browser. Grove.app opens it too: choose Reader in its menu. To have
it with the other pages under one address, turn on [`grove home`](home.md).
There ⌘R reloads, ⌘F finds in the page, ⌘[ and ⌘] go back and forward, a file you download goes to Downloads, and "Open in
Browser", at the top right, shows the same record in your browser. The reader can be turned on in the app too, under
Settings, or in its window when it is off.

`grove browse open --path /g/Life/Projects` opens that page instead, and `grove browse url`, with the same `--path`,
prints the link it would open. The link signs that browser in, which [saving](#editing) needs, and works once, within a
minute. Both say so when the reader isn't running.

Without the service, run `grove browse serve` in a terminal and stop
it with Ctrl-C. Grove.app carries the reader too.

To keep a graph out of the reader, give the graph an `allow` that doesn't name `browse`, such as
`allow = ["classify"]`: it then isn't listed, and `grove` refuses it to the reader.

A page shows the graph as it is, and follows it: when a file changes, the page on screen changes within a moment, with no
reload.

The reader is quick when the service runs, as the service keeps your graphs read. With `grove browse serve` alone each
click reads the whole graph, which takes about half a second for a gigabyte.

## What it shows

- **Left:** the graph switcher, a search button and the graph's tree. At each level, the records that hold others come
  first, then the files. A folder opens on click, and the open record is highlighted. On a phone the tree is behind the
  menu button at the top.
- **Middle:** the record: its title, its text and its children. The children that hold others come first, each with how
  many records are directly in it and, when there are more below those, how many in all; then the files, named with
  their extensions, as in the tree. A text that isn't Markdown, such as a `.toml` file, shows as code; an image shows as
  itself; any other file has a link to download it.
- **Right:** what describes the record: its type, its file's kind and size, its fields and the records that link to it.
  A link in a field opens its record. Fields that a program keeps for itself, as Upheap does all of its own, are
  folded under More, which a click opens. In a narrower window, and beside a table or a PDF, which take the whole width,
  these are above and below the text.

Each record has its own address, `/g/<graph>/<path>`, so you can bookmark it. Two graphs whose folders have the same name
are told apart by the folder each is in, `Notes (Work)` and `Notes (Home)`, in the switcher and in the address. A
bookmark made before the second one was added no longer opens.

### Tables and PDFs

- A `.csv` or `.tsv` file shows as a table, with its first row as the header. The cells may be separated by commas,
  semicolons or tabs. A long table shows 500 rows at first, and more when you ask. A file that can't be read as a table
  shows as text.
- A PDF shows in the page, in your browser's own viewer. It can also be opened in a tab of its own or downloaded. A
  browser with no viewer, as on most Android phones, gets only the links.

### Light and dark

At the foot of the sidebar, or of the tree on a phone, pick System, Light or Dark. System, the default, follows your
device. The choice is kept in that browser only, so Grove.app's window has its own.

### Links and images

- A Markdown link to another record, such as `[the plan](../Plan.md)`, opens it in place. It is read from where the
  text is first; if nothing is there, from the graph's root, as `grove check` reads it. A link to a website opens in a
  new tab.
- A wikilink, `[[Plan]]` or `[[Plan|the plan]]`, finds its record by name, `[[report.pdf]]` by name and extension, and
  `[[Projects/Plan]]` by path. A name that finds no record, or more than one, shows as plain text.
- An image in the text, `![a photo](photo.png)` or `![[photo.png]]`, loads when it is a record of the graph. An image
  from a website never loads: it shows as a link, so reading a note never tells a site that you read it.

## Editing

A record whose text is Markdown, plain text, TOML, JSON, CSV, code or another known kind of text has an **Edit** button
beside its title. It opens the text as it is written, without the block of fields at its top, which stays as it is. A
Markdown text is styled as you type, with its marks still there. Nothing is saved until you press **Save**, or ⌘S
(Ctrl+S off a Mac). Leaving with something unsaved asks first.

- **When the file changes while you edit,** in another program or by an agent, the page says so and doesn't save over it.
  You choose: take the file's text, or save yours over it.
- **Saving needs you to be signed in,** and reading doesn't. Opening the reader from Grove's menu or with
  `grove browse open` signs that browser in for a week, or until the service starts again. A page opened from a bookmark
  says so when you press Edit; sign in, come back to it, and what you typed is still there.
- **It is saved by `grove apply`,** as your change, so an agent's text you edited no longer counts as unconfirmed, and a
  graph that commits its changes commits this one.
- **What can't be edited here** has no button: a text of more than 1 MB, one that isn't UTF-8, or one whose lines end in
  two different ways, as the browser would change more of it than you did.

### Changing a field

A field with a pencil at its end can be changed on the page. Press the pencil, change the value, and press Enter or
**Save**. Escape or **Cancel** leaves it as it was, and in a text, Shift-Enter is a new line. Nothing is saved until
then. A field that the record's type declares and the record lacks shows with a dash, and is filled the same way;
emptying a field, or picking **Choose…** in a list of choices, takes it out. As a text, it is saved by `grove apply` as
your change, and it needs you to be signed in.

When the field changes elsewhere while you have it open, the page says what it changed to, and Save puts yours in its
place. A save made before the page has read such a change is refused: check the value and save again.

A list, a group, a source, a field that no declaration names and the fields under More have no pencil, and a list, a
group or a source that the record lacks doesn't show.

## Confirming what an agent wrote

What an agent writes in a graph with `grove apply --as agent` is there at once, and is marked until a person has
confirmed it. **To confirm**, under the search button, lists the records of the graph that have such a mark, with the
parts that have it; with none, the line isn't there.

A record's page shows those parts under **Written by an agent**, each with what it holds. “Taken out” is for a part that
the agent emptied. While you edit the text they aren't there. **Confirm** takes the mark off one part and **Confirm all** off every one; nothing else of the record
changes. When something is wrong, change it: a text or a field you save here is yours, and its mark goes too.

Confirming needs you to be signed in, as [saving](#editing) does. When the record changed after the page showed it,
nothing is confirmed, and the page shows it as it is now: look again and confirm.

This isn't what an agent suggests with `grove suggest`, which changes nothing before you accept it: that is on
[the classifier's page](classify.md).

## Search

Press ⌘K (Ctrl+K off a Mac), or the Search button, and type. The reader finds the records of the open graph where every
word appears, in the name, title, fields or text, as `grove search` does, best first. Part of a word is
enough, and Latin letters find Cyrillic words and the other way round: `ola` finds “Viola” and “Оладьи”. The text of documents
counts too, such as PDF, Word and Excel. A row marked “similar” doesn't have the words but is near in meaning, where
[a model is set up for that](grove.md#searching). ↑ and ↓ move, Enter opens the
record, Esc closes. It shows the best 50; more words narrow the rest.

## Diagrams and HTML blocks

- A fenced block with the info string `mermaid` draws as a diagram. Mermaid runs in a hidden, sandboxed frame with no
  access to the reader, and the diagram comes back as a picture, in which nothing runs. A diagram can't load anything
  from the network.
- A fenced block with the info string `html` shows live, as a small page in a frame, under the line "HTML from this
  note, shown in a sandbox." This is for mockups and widgets you keep in notes. The frame is locked down as Upheap's
  are: its own scripts don't run, it can't load or send anything, and it has no origin, so it can't read the reader's
  pages, call the reader, or leave the frame. A block of more than 256 KB shows as its code.

Only top-level blocks count: a fence inside a list, a quote or another, longer fence stays code.

## Security

The reader shows private graphs, so it is careful about who may ask it.

- It listens on `127.0.0.1` only. Nothing on your network can reach it.
- It answers only its own pages. Every request must name the reader's own address (`127.0.0.1:<port>` or
  `localhost:<port>`) as its `Host`, and a browser's request must come from the reader's own pages, or be typed in the
  address bar (`Sec-Fetch-Site`). So a web page you visit can't read your graphs through it, even by pointing its own
  domain name at your Mac. No answer allows another site to read it.
- Its pages can't be shown in a frame on another site, and they send no `Referer`.
- Reading takes no sign-in and no token. A program running as you can read your graphs' files directly anyway, so a
  token would add nothing against one.
- Saving takes a sign-in: a link that `grove browse` gets from the reader by a secret in your Keychain, which only
  programs running as you can read. So another account on the Mac can't change your graphs through the port.

The risk this leaves: **another account on the same Mac can read your graphs through the port**, since it reaches
`127.0.0.1` too. If other people have accounts on your Mac, leave the reader off, or run `grove browse serve`
only while you use it.
