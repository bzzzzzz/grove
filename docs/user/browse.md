# Reading your graphs in the browser

`grove browse` is a reader for every graph in your configuration (`~/.config/typed-graph/config.toml`): `Life`, `Private`,
the Upheap graph, any other. It runs a small web server on your Mac and shows each graph's tree and each record, the
way Upheap shows a document. It only reads: nothing you do in it changes a graph, and it has no comments or editing.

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

It opens `http://127.0.0.1:4871/` in your browser. Grove.app opens it in a window of its own: choose Reader in its menu.
There ⌘R reloads, ⌘F finds in the page, ⌘[ and ⌘] go back and forward, a file you download goes to Downloads, and "Open in
Browser", at the top right, shows the same record in your browser. The reader can be turned on in the app too, under
Settings, or in its window when it is off.

`grove browse open --path /g/Life/Projects` opens that page instead, and `grove browse url`, with the same `--path`, only
prints the address. Both say so when the reader isn't running.

Without the service, run `grove browse serve` in a terminal and stop
it with Ctrl-C. Grove.app carries the reader too.

To keep a graph out of the reader, give the graph an `allow` that doesn't name `browse`, such as
`allow = ["classify"]`: it then isn't listed, and `grove` refuses it to the reader.

A page shows the graph as it is, and follows it: when a file changes, the page on screen changes within a moment, with no
reload.

The reader is quick when the service runs, as the service keeps your graphs read. With `grove browse serve` alone each
click reads the whole graph, which takes about half a second for a gigabyte.

## What it shows

- **Left:** the graph switcher, a search button and the graph's tree. A folder opens on click, and the open record is
  highlighted. On a phone the tree is behind the menu button at the top.
- **Middle:** the record: its title, its type and its fields, then its text, then its children and the records that
  link to it. A link in a field opens its record. A text that isn't Markdown, such as a `.toml` file, shows as code; an
  image shows as itself; any other file has a link to download it.

Each record has its own address, `/g/<graph>/<path>`, so you can bookmark it. Two graphs whose folders have the same name
are told apart by the folder each is in, `Notes (Work)` and `Notes (Home)`, in the switcher and in the address. A
bookmark made before the second one was added no longer opens.

### Links and images

- A Markdown link to another record, such as `[the plan](../Plan.md)`, opens it in place. It is read from where the
  text is first; if nothing is there, from the graph's root, as `grove check` reads it. A link to a website opens in a
  new tab.
- A wikilink, `[[Plan]]` or `[[Plan|the plan]]`, finds its record by name, `[[report.pdf]]` by name and extension, and
  `[[Projects/Plan]]` by path. A name that finds no record, or more than one, shows as plain text.
- An image in the text, `![a photo](photo.png)` or `![[photo.png]]`, loads when it is a record of the graph. An image
  from a website never loads: it shows as a link, so reading a note never tells a site that you read it.

## Search

Press ⌘K (Ctrl+K off a Mac), or the Search button, and type. The reader finds the records of the open graph where every
word appears, in the name, title, fields or text, as `grove search` does, best first. ↑ and ↓ move, Enter opens the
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
- There is no sign-in and no token. A program running as you can read your graphs' files directly anyway, so a token
  would add nothing against one.

The risk this leaves: **another account on the same Mac can read your graphs through the port**, since it reaches
`127.0.0.1` too. If other people have accounts on your Mac, leave the reader off, or run `grove browse serve`
only while you use it.
