# One interface

Grove's look, parts and words are defined once, in [ux.md](../ux.md), and the web apps take their parts from one
library, `web/shared/src/ui/`, in place of each styling its own. The web comes first, then the Mac app and the command
line where they differ from the definition.

## Progress

- [x] The definition: [ux.md](../ux.md).
- [ ] The library: the parts of ux.md as components in `web/shared/src/ui/`, from what the reader, the review and
      Upheap have today.
- [ ] The reader on the library.
- [ ] The review on the library, with the destination beside Add.
- [ ] The bar of `grove home` on the library.
- [ ] Upheap on the library.
- [ ] The Mac app and the command line: the destination's words.

## What isn't as ux.md has it yet

- **The main button** is an amber tint in the reader and the review, and ink in Upheap. It becomes ink.
- **A key's chip** has three looks: the shared button's, the search button's and Upheap's `Kbd`. Upheap's stays.
- **A group's label** is `muted` in some places and `ink-soft` in others, at two sizes and three letter spacings.
- **Upheap's radii and heights:** 9, 10 and 14 px beside the four of ux.md, and buttons of 38 px beside 36.
- **Three theme pickers:** the reader's segments, the bar's button, and the Account page's.
- **Two buttons with only an icon** in Upheap, and a third in the reader.
- **Titles:** a page's is 22 px in Upheap, and the review's is 20.
- **The destination:** the review's box says "read by claude" and "no model reads them now", and the app's bar has no
  words for a graph with no classifier.

## Design

The library is a folder of the shared package, not a package of its own: the apps already depend on
`@grove/web-shared`, and a second package would add a build target and a lock entry for nothing the folder doesn't
give. What it holds is the look and the behaviour of a part and nothing of an app: no fetching, no routes, no words but
a part's own.

A part with behaviour that a browser doesn't give, such as a dialog, a menu or a sheet, is React Aria's, as in Upheap.
The reader, the review and the bar need none of those today, so the library's first parts don't either, and an app that
uses none doesn't load React Aria.

Each app moves in a change of its own, and its browser tests say that nothing but the look changed.
