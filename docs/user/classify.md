# Going over what is suggested

The classifier looks at what you drop in a graph's `Inbox` and suggests what to do with it: a place, a name, a type,
fields, a description, and links to it from other records. Nothing moves until you say so. You accept a suggestion,
change any part of it first, say what is wrong and get another, or reject it. The page for that is `grove classify`'s
own, on your Mac, in your browser or in a window of Grove.app.

## Opening it

Choose a graph with something to go over in Grove's menu, or click a notification: the page opens at that suggestion.
"Classifier", further down in the menu, opens the list of graphs. From a terminal:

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

The page has the graphs that list `classify` in their `extensions`, and those with suggestions from another agent. A
graph whose `allow` doesn't name `classify` isn't among them. Two graphs whose folders have the same name are told apart
by the folder each is in: `Notes (Work)` and `Notes (Home)`.

## Adding something

Drop files anywhere on a graph's page, or choose them, write what they are or where they belong if you like, and press
Add. They are copied to that graph's inbox, each with your comment, and a suggestion comes up once the classifier has
looked at them. The box says where they go when they are read: "goes to" and the program your graph's agent is, which
may send them on, "stays on this Mac" with a model on your own computer (on another device, that computer's name), or
"nothing is sent" while the classifier is off. With no file, what you write becomes a note of its own. A file can have
up to 256 MB. A folder can't be added here: put it on Grove's bar.

## Going over a graph

The list is at the side, or below in a narrow window. The open suggestion shows the classifier's reason, a form, and the
file: a text as the reader shows it, a picture, or for a PDF and other kinds the small picture that macOS makes of it.
When there is none, the name and size.

Everything in the form can be changed in place:

- **Goes in** takes any folder. One that isn't there yet is shown as "Adds the folder", with a line for what it is for.
- **Description** is the classifier's. What you wrote when you added the file stands below it.
- **Type** and the fields are those the place has. "Add a field" has the ones not used yet, and × takes one out.
- **Linked from** are other records that get a link to this one, with why.

What you change is saved when you accept, or with "Save for later". Looking at another suggestion meanwhile loses
nothing.

| Key | Does |
| --- | --- |
| A | Accepts: the folders are made, the file moves, and all of the form is written, together |
| T | Tells the agent what is wrong, in a line, and has it asked again. With nothing written, it only tries again |
| R | Rejects: asks, and then deletes the file in the inbox and the suggestion. That can't be undone |
| S or → | Skips |
| J, K or ↓, ↑ | Go down and up the list, and do nothing else |

There is a button for each. After a step the next suggestion comes. What you skipped stays in the list and doesn't come
up again by itself, and neither does one that is being asked about. The new answer takes the old one's place, with your
comments below it. This needs the service, which runs the classifier.

When the classifier found no place, or its answer couldn't be used, there is nothing to accept until you give a place.

When a step is refused, the page says why, and what you wrote stays. If the file or the suggestion changed since the
page read it, it is read again, so you see what you accept.

The same steps are in the terminal, with `grove classify review`.

## Suggestions of others

Any agent can suggest a change to a graph with `grove suggest`, such as a new document or a corrected text, and it waits
on the same page. It shows each change with what is there now and what will be, a text as the lines that differ. You can
edit a text, leave a change out, and accept or reject the rest. Rejecting one deletes only the suggestion, unless it is
about something in the inbox.

Suggestions are notes in the graph's `Inbox/Suggestions`. Searches and queries leave them out.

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
