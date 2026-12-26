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
- [x] The destination beside the review's Add: its server says where the files go, and the box shows the mark.
- [x] Upheap on the library: its buttons (`buttons.ts` names the library's looks), fields, group labels, radii and
      colours, besides the key chip, titles, links, states and palette it had already.
- [x] Upheap's overlays and its choice among a few are the library's: the sheet, the question before an action, the
      menu, the panel that is a popover or a sheet, the saving ring, and the row of choices.
- [ ] The Mac app and the command line: the destination's words.

## What isn't as ux.md has it yet

- **The destination through a share.** The review's page says "stays on this Mac" of the computer that serves it. Read
  from another computer through `grove share`, it should say that computer's name, which the page's server doesn't
  know.
- **The destination in the app's bar** has no words for a graph with no classifier.

## Design

The library is a folder of the shared package, not a package of its own: the apps already depend on
`@grove/web-shared`, and a second package would add a build target and a lock entry for nothing the folder doesn't
give. What it holds is the look and the behaviour of a part and nothing of an app: no fetching, no routes, no words but
a part's own.

A part with behaviour that a browser doesn't give, such as a dialog, a menu or a sheet, is built on React Aria. It is
the package's optional peer: Upheap brings it, and the reader, the review and the bar, which use none of those parts,
don't load it. So the theme picker, which they do use, is the browser's own radio buttons, and the row of choices, with
the same look, is React Aria's.

Upheap keeps two controls of its own shape: the square Add tile in its rail and in a phone's tabs, and the toast. They
take the tokens and aren't parts, as nothing else has them.

Each app moves in a change of its own, and its browser tests say that nothing but the look changed.
