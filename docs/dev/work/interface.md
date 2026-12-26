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
- [x] Upheap on the library: its buttons (`buttons.ts` builds them from the library's looks), fields, group labels,
      radii and colours, besides the key chip, titles, links, states and palette it had already.
- [ ] The Mac app and the command line: the destination's words.

## What isn't as ux.md has it yet

- **Upheap's overlays** (its dialog, sheet, popover and menus) are its own components on React Aria, and not parts of
  the library: no other app needs one yet.
- **Upheap's choice among a few** (`ChoiceButtons`) and the library's theme picker look the same and are two
  components, as Upheap's is React Aria's radio group.
- **A few filled buttons in Upheap** (Add item, the heap switcher's, the list's controls) are styled where they stand,
  with the tokens and the look of the main button, and not through `buttons.ts`.
- **The destination** in the app's bar has no words for a graph with no classifier, and the review can't say "stays
  on `<its name>`" for a graph on another computer.

## Design

The library is a folder of the shared package, not a package of its own: the apps already depend on
`@grove/web-shared`, and a second package would add a build target and a lock entry for nothing the folder doesn't
give. What it holds is the look and the behaviour of a part and nothing of an app: no fetching, no routes, no words but
a part's own.

A part with behaviour that a browser doesn't give, such as a dialog, a menu or a sheet, is React Aria's, as in Upheap.
The reader, the review and the bar need none of those today, so the library's first parts don't either, and an app that
uses none doesn't load React Aria.

Each app moves in a change of its own, and its browser tests say that nothing but the look changed.
