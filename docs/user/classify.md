# Going over what the classifier did

The classifier files what you drop in a graph's `Inbox`. You then go over it: accept a filing, correct it, or send it
back. The page for that is `grove classify`'s own, on your Mac, in your browser or in a window of Grove.app.

## Opening it

Choose a graph with something to go over in Grove's menu, or click the notification of a capture the classifier wasn't
sure of: the page opens at that record. "Classifier", further down in the menu, opens the list of graphs. From a
terminal:

```sh
grove classify open                    # the graphs, with how much there is to go over in each
grove classify open --path /g/Life     # one graph
grove classify url                     # prints a link that signs in, once, within a minute
```

The service keeps the page's server running while the classifier is on for any graph:

```sh
grove extensions enable classify --graph Life
grove serve on
```

Without the service, run `grove classify serve` in a terminal. The port is 4872; another one goes into the configuration
(`~/.config/typed-graph/config.toml`):

```toml
[classify]
port = 4872
```

The page has the graphs that list `classify` in their `extensions`, and whose `allow`, if they have one, names it too.
Two graphs whose folders have the same name are told apart by the folder each is in: `Notes (Work)` and `Notes (Home)`.

## Going over a graph

The list is at the side, or below in a narrow window. The open record shows its name, where it is or might go, the
classifier's reason, its type and fields, and the file: a text as the reader shows it, a picture, or for a PDF and other
kinds the small picture that macOS makes of it. When there is none, the name and size.

| Key | Does |
| --- | --- |
| A | Accepts: what the classifier wrote is confirmed |
| C | Corrects: the place, the type, the name and the fields, as text. ⌘Enter saves, Esc drops it |
| B | Sends back: the file is in the inbox again, under its old name |
| R | Tries again, for one that failed. It can take a minute; you can go on with others |
| S or → | Skips |
| J, K or ↓, ↑ | Go down and up the list, and do nothing else |

There is a button for each, and a record offers only what can be done with it. After a step the next record comes. What
you skipped or sent back stays in the list and doesn't come up again by itself.

When a step is refused, the page says why. A record that changed since the page read it is read again, so you see what
you accept. A correction that is refused keeps your text, so you can put a slip right and save again. If the
record itself changed since you began, that text can't be saved: copy what you need, cancel, and correct it again.

The list is read again when you come back to the window.

The same steps are in the terminal, with `grove classify review`.

## Not in it

- A link in a text to another record shows as its words. Use [the reader](browse.md) to follow it.
- An image embedded by name, `![[photo.png]]`, shows as its name. One by path shows.

## Security

- The server listens on `127.0.0.1` only, and answers only its own pages, not a site you visit.
- It asks for a sign-in, as the page changes your graphs. The link that `grove classify url` prints works once, within a
  minute. The session then lasts a week, or until the server starts again; Grove.app gets a new link by itself.
- `grove classify url` proves itself to the server with a secret in your login Keychain (the item `grove-classify`,
  account `token`), which the server makes at its first start. A program running as you can do the same. Another account
  on the Mac can't.
- Pictures are made from a copy of the file, in a folder only you can read, that is deleted right after, or when the
  server stops or starts again.
- Its log, in `~/Library/Logs/grove.log`, names no record and holds nothing of what the classifier said.
