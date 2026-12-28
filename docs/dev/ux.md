# The interface

How Grove looks, behaves and speaks on its three surfaces: the web pages, the Mac app and the command line. It holds
what they share: the habits, the colours and what each means, type and shape, the parts, the words, and how one
surface hands on to the next. What a screen of Upheap does is in [upheap/ux.md](upheap/ux.md), what the app's bar
does in [app-design.md](work/app-design.md), and the commands in [cli-design.md](work/cli-design.md); the pages'
guides are in `docs/user/`. How to design a screen is in the engineering base (`engineering/design/ux.md` and
`cli.md` in the engineering-kit plugin), which this follows.

Exact sizes, class names and copy are the code's. This doc says a value only when the value is the rule.

## Habits

What makes a screen, a window or a command Grove's, whatever it is drawn with.

1. **Nothing moves until the person says yes.** The classifier suggests and files nothing. A text is saved on Save.
   What can't be undone asks first and names the thing.
2. **Say where it goes, before it goes.** Wherever something is handed over, the graph and its
   [destination](#the-destination) are in view before it is sent.
3. **One way in.** Every surface reads and writes through `grove`. So a rule the command line holds, such as a graph
   that only a model on this computer may read, holds on every surface, and no surface works one out for itself.
4. **Keys first, fingers equal.** What is done often has a key, shown on the control it presses. Everything a key does
   is a click or a tap away too, and on a touch screen the key is hidden and the control is 44 px.
5. **Quiet until it matters.** One number says how much waits, one notification says what became of a capture. Words
   that say something loads show only when it takes a while. A colour always means something.

## Colour

One set of tokens, in `web/shared/src/theme.css`, each named for its job. Dark mode swaps the values and never the
names, so no part names a colour of the palette.

| Token | Is |
| --- | --- |
| `canvas` | The page |
| `surface` | What lies on it: cards, fields, buttons, what floats |
| `sunken` | What lies under it: the sidebar, the rows of files, a field inside a floating panel |
| `line`, `line-strong` | A border between things; a border that has to show, as a button's or a field's |
| `ink`, `ink-soft`, `muted` | Titles and text; rows, labels and controls at rest; counts, hints and what stands in for content |
| `accent`, `accent-soft`, `accent-ink` | Amber: see below |
| `done` | Teal: see below |
| `overdue-soft`, `overdue-ink` | Red: see below |
| `scrim` | What dims the page behind a dialog, a sheet or the palette |

What each colour means, on every surface:

1. **Amber is where you are and what is under way:** the open record in a tree, the current tab, an item in progress,
   a switch that is on, the focus ring. Its ink is the colour of a link. It is at one fifth strength behind a row,
   and full only as a line: a ring, a tab's underline, a border.
2. **Amber is not the main button.** That is ink ([Parts](#parts), point 1), so that amber on a screen always says
   "here" and never "press this".
3. **Teal is done, and safe:** an item that is finished, text that was added, a file that stays on this computer.
4. **Red is what failed, what is overdue and what can't be undone:** an error's words, a button that deletes, the
   ground of a question that asks before deleting. Nothing else is red.
5. **Green belongs to the mark.** The icon is a pale tree with amber leaves on dark green
   (`packaging/icon/icon.mjs`). No control is green.
6. **An app's own colours stand beside these and take none of their meaning.** Upheap's tags leave out amber and red,
   and its agents are blue.
7. **The Mac app uses the Mac's colours,** as its bar and menu are the system's own: its green where a page has teal,
   its orange where a page has amber, its grey where a page has `muted`. The meaning is the page's.

## Type and shape

1. **One family, Inter,** in the pages. The Mac app has the system's font, and the command line the terminal's.
2. **Most of a page is 14 px.** 13 for what is secondary in a row, 12 for labels and notes, 11 for keys. A page's title
   is 22, and a record's or a document's own title 24, as the headings of its text step down from it. A field is
   16 px where the pointer is coarse, so that iOS doesn't zoom.
3. **Numbers that stand in a column are tabular.** A path, an address that isn't a link and code are monospaced.
4. **Four radii:** 6 for what is inside a control (a tile, a segment), 8 for controls and rows, 12 for cards and
   panels, 16 for what floats. A chip is a pill.
5. **Three heights:** a row is 32, a control 36, and both are 44 where the pointer is coarse. A small button beside a
   title is 32, and one in a phone's sheet is 52 and as wide as the sheet.
6. **Borders set things apart.** A shadow is only for what floats over the page: a palette, a dialog, a drawer, a
   toast.
7. **Focus is a 2 px amber ring, 2 px off the edge,** on everything that takes it but a field, whose border turns
   amber: a ring around a field would cover the label and the hint that sit close to it.
8. **Icons are Lucide's,** drawn in the colour of the text beside them: 16 px in a row or a button, 20 in a phone's
   bar.
9. **Movement says that something changed state,** and nothing else moves. With reduced motion it doesn't slide or
   turn.

## Parts

The parts every page is made of. In the web apps they are components in `web/shared/src/ui/`, and a page doesn't
restyle one: a need that a part doesn't meet changes the part.

That library is a folder of the shared package, which every app depends on already, and not a package of its own. It
holds the look and the behaviour of a part and nothing of an app: no fetching, no routes, no words but a part's own. A
part with behaviour that a browser doesn't give, such as a dialog, a menu or a sheet, is built on React Aria, which is
the package's optional peer: Upheap brings it, and the reader, the review and the bar, which use none of those parts,
don't load it. So the theme picker, which they do use, is the browser's own radio buttons. Upheap keeps two controls of
its own shape, the square Add tile and the toast, which take the tokens and aren't parts, as nothing else has them.

1. **Button.** Four looks, by what the press does. *Main* is filled with ink: the one a person most likely wants, and
   one on a screen. *Bordered* is every other. *Quiet* has no border, for what stands in a row of text. *Danger* is
   red: filled where it confirms what can't be undone, bordered or quiet where it only leads to that question. A
   button may show its key after its words. One with only an icon is square and carries its name for a screen reader.
2. **Key.** A small bordered chip with the key's name, on the control it presses or in a list of keys. Hidden where
   the pointer is coarse.
3. **Field.** As tall as a button, with a border that shows, amber while it has the focus and red when what it holds
   is refused. Its label is above it, and its hint or its error under it; an error is red and is announced. One for
   writing at length grows with its text.
4. **Label and heading.** A group's label is small capitals in `ink-soft`: Graph, Fields, Linked from. A section of a
   page has a heading in ink, under a line that sets it apart from the section above.
5. **Row.** In a tree or a list: an icon, a name, and what counts at the end. The open one has the amber ground.
6. **Card of rows.** What a record holds: a bordered card, a line between rows, the ones that hold others first with
   their count and a chevron, the files after them on `sunken`.
7. **Fact list.** A record's fields: a muted name, the value beside it, a dash for none, a link for a record.
   A field that can be changed has a pencil at its end. The fields a program keeps for itself are folded under More.
8. **Link.** In `accent-ink`, underlined. One that leaves Grove opens a new tab.
9. **States.** While something loads, the page keeps what it showed, dimmed, or says "Loading…" in its place, in
   both cases only after a moment. A press that saves shows a ring in the control until the answer has landed. An
   error stands where the content would be, in red, with what to do and the request's ID where there is one. An empty
   place says so in one muted line.
10. **Overlays are two kinds:** a centred dialog or a popover on a wide screen, a sheet from the bottom on a phone.
    The palette that ⌘K opens is at the top of the screen, and as wide as a phone's. A question before something that
    can't be undone is one of them, and a menu is a popover whose rows are its actions. The page behind is dimmed by
    `scrim`.
11. **Theme.** System, Light or Dark, as three segments, kept in the browser. Where there is no room for three, as
    in the bar of `grove home`, one button goes from one to the next. A theme picked in one page holds for the pages
    beside it.
12. **A choice among a few** is a row of segments or of bordered buttons, and the one picked is filled with ink. So
    is the theme's.
13. **The destination mark:** see [below](#the-destination).

## The destination

Where a graph's files go when something is handed over. It is said in the same words and with the same mark on every
surface, as `grove` works it out from the configuration:

| It | Words | Mark | Colour |
| --- | --- | --- | --- |
| A model on this computer reads them | Stays on this Mac | A lock | Teal; the Mac's green in the app |
| The graph is on another computer of the person's, and a model there reads them | Stays on `<its name>` | A lock | The same |
| A command reads them, which may send them on | Goes to `<the command's name>` | An arrow up and out | Amber; the Mac's orange in the app |
| No classifier is on for the graph | Nothing is sent | A circle with a line | Muted; the Mac's grey in the app |

The app's bar shows it beside the graph's name, and the page that takes files beside its Add button. On the command
line `grove ask --who` prints it with the agent, as `destination`: `{"kind": "stays", "on": "this Mac"}` or
`{"kind": "goes", "to": "claude"}`, and the classifier's `status` adds `{"kind": "nothing"}` for a graph it is off for.
The page and the app only put it in words. "Mac" is said only on a Mac; elsewhere it is "this computer".

## Words

1. **What a person would say across a table.** "2 to go over", not "2 pending review items". "Stays on this Mac", not
   "local inference".
2. **A message says what happened and what to do,** with the command where there is one: "This browser isn't let in.
   Run `grove home open`."
3. **A control says what the press does:** Accept, Reject, Save, Try again, Put in the bar, Throw away.
4. **One name for a thing, on every surface:**

   | Word | Is |
   | --- | --- |
   | graph, record, type, field, link | As [the model](work/model-design.md) has them |
   | inbox | Where what is handed over waits |
   | capture | One thing handed over |
   | note | The person's words on what it is. Kept as the record's description |
   | suggestion | What an agent proposes: a place, a name, a type, fields, links |
   | to go over | Suggested, and waiting for the person's yes |
   | waiting | In the inbox, and not looked at yet |
   | to confirm | Written in the graph by an agent already, and not confirmed by a person |
   | agent | The command or the model that a graph is asked through |
   | extension, page | A program `grove` runs, and what it shows in a browser |

5. **No code and no status number stands for the words.** An ID that helps to report an error is shown under them.

## Web

One look for every page: the reader, the review, the bar of `grove home` and Upheap.

1. **One app at every width:** a phone under 640 px, a tablet from 640, wide from 1024. The same parts, laid out
   for each.
2. **The same areas in the same places.** Wide: a sidebar on `sunken` with what there is to open, the content on
   `canvas`, and beside it a rail or a pane with what describes the open thing. Phone: one column under a top bar,
   whose button opens the sidebar as a drawer; an app that is worked in all day, as Upheap is, has tabs at the bottom
   instead.
3. **Every thing has an address,** so that Back, a reload and a bookmark work.
4. **A page follows what it shows.** When the file or the item changes, the page does, with no reload. A change that
   meets a draft never overwrites it: the page says so and lets the person choose.
5. **Search is ⌘K** (Ctrl+K off a Mac) wherever there is something to find.
6. **Nothing from outside loads by itself.** An image from a website shows as a link. HTML from a note runs in a
   sandbox, under a line that says so.
7. **In Grove.app a page is the same page,** in a window. It looks as it does in a browser.

## The Mac app

1. **It looks like the Mac:** the system's materials, font, menu and controls. Grove's own look is in its windows,
   which show the pages.
2. **A bar and a number.** The bar opens over any app with a key press and gives the keyboard back when it closes. The
   menu bar icon shows how many things are to go over, and becomes a warning when a capture failed.
3. **One field and four keys:** Enter sends, Shift-Enter is a new line, Tab changes the graph, Escape closes and keeps
   what is there. The graph and its destination are always in the bar.
4. **Its menu says in words how each graph stands** and opens the page for it. What the bar and the menu do is in
   [app-design.md](work/app-design.md).

## The command line

Its design is its grammar; `grove guide` prints all of it.

1. **It prints JSON on stdout,** for a program to read. What a person should know besides is a line on stderr.
2. **Every command takes `--graph`:** a folder, or the name of one in the configuration. Without it, the graph the
   current folder is in.
3. **A record is named by its path from the root, or by `id:<id>`.** Case doesn't matter, and a space matches any
   punctuation.
4. **Reading changes nothing. Writing is `apply`,** which takes the edits on stdin and writes all of them or none,
   and `--dry-run` writes nothing. `--as person|agent` says who wrote them.
5. **The same verbs for the same things.** A page has `serve`, `open` and `url`. What runs in the background has
   `on`, `off` and `status`. An extension is `grove <name>`, turned on with `enable` and off with `disable`.
6. **A refusal says why, in the words of [Words](#words).**

## From one surface to the next

No surface does everything. The app takes things in, the service works unseen, the pages are for reading and
deciding, and the command line is under all of them.

| To | Web | App | Command line |
| --- | --- | --- | --- |
| Hand something over | Drop files on a graph's page of the review | The bar | `grove capture` |
| Go over what is suggested | The review | The menu opens the review | `grove classify review` |
| Confirm what an agent wrote | To confirm, in the reader | The reader, in a window | A `confirm` edit of `grove apply --as person` |
| Find | ⌘K | Opens the reader | `grove search`, `grove query` |
| Read | A record's page | The reader, in a window | `grove get`, `grove tree` |
| Change a text | Edit, then Save | | `grove apply` |
| Know that something waits | A line on the review | The number, and a notification | `grove extensions --status` |
| Know where files go | The destination, beside Add | The destination, in the bar | `grove ask --who` |

1. **A hand-over opens the next surface at the thing,** not at its front page: a notification opens the review at
   that suggestion, the menu's line for a graph opens that graph.
2. **What one surface writes, the others show at once,** as all of them read the same files through `grove`.
3. **A thing has the same name, the same keys and the same states** wherever it shows: the review's Accept, Tell,
   Reject and Skip are A, T, R and S on its page and the same four steps in a terminal and in Telegram.
