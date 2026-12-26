# One interface

Grove's look, parts and words are defined once, in [ux.md](../ux.md), and the web apps take their parts from one
library, `web/shared/src/ui/`, in place of each styling its own. The web comes first, then the Mac app and the command
line where they differ from the definition.

## Progress

- [x] The definition: [ux.md](../ux.md).
- [x] The library's first parts, in `web/shared/src/ui/`: the button and the one with only an icon, the key, the field,
      the titles, labels and the link, a row, the states, the two theme pickers, the palette's look and the destination
      mark.
- [x] The reader on the library.
- [x] The review on the library: its buttons, fields and the question before a delete.
- [x] The bar of `grove home` on the library.
- [ ] The destination beside the review's Add. Its server says only who reads the files, not whether that is a model
      on this computer.
- [ ] Upheap on the library. Its key chip, its titles and headings, its links, states and palette are the library's
      already; its buttons (`buttons.ts`), fields, overlays and theme picker aren't.
- [ ] The Mac app and the command line: the destination's words.

## What isn't as ux.md has it yet

- **A group's label** in Upheap is `muted` in some places and `ink-soft` in others, at two sizes and three letter
  spacings.
- **Upheap's radii and heights:** 9, 10 and 14 px beside the four of ux.md, and buttons of 38 px beside 36.
- **Upheap's theme picker,** on the Account page, is its own.
- **Two buttons with only an icon** in Upheap, beside the library's.
- **Titles:** the review's is 20 px, where a page's is 22.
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
