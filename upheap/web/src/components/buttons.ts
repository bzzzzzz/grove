// Token-styled buttons from the first-set mockups (WideAccount), for pages fitted to the first-set palette. Touch
// keeps 44 px targets.
import { buttonClass as look, iconButtonClass } from "@grove/web-shared/ui/Button";
import { linkClass } from "@grove/web-shared/ui/text";

export { iconButtonClass };
export { fieldLabelClass } from "@grove/web-shared/ui/field";

export const buttonClass =
  "inline-flex items-center justify-center gap-2 text-sm font-medium disabled:not-aria-busy:opacity-40 pointer-coarse:min-h-11";
/**
 * The buttons of every page of Grove, under the names Upheap's code has for them: beside a field, in a dialog, on
 * Account.
 */
export const compactButtonClass = {
  primary: look("main"),
  quiet: look("quiet"),
  bordered: look("bordered"),
  danger: look("danger"),
  /** Bordered, in red: an action that ends something but needs no confirm, such as Sign out. */
  borderedDanger: look("dangerBordered"),
  /** Unbordered, in red: an action that asks first, such as Archive. */
  quietDanger: look("dangerQuiet"),
  /** A square button with only an icon, which carries the `aria-label`: 36 px, 44 px to a finger. */
  icon: iconButtonClass,
};

/** A smaller one, in a line that asks before something is done. */
export const smallButtonClass = {
  primary: look("main", { small: true }),
  quiet: look("quiet", { small: true }),
  danger: look("danger", { small: true }),
};

/** The chip's pill, shared by the rank and agent chips (ux.md, The item): 44 px tall where the pointer is coarse. */
export const chipClass =
  "inline-flex min-h-6 items-center rounded-full border border-line bg-sunken px-2 text-xs text-ink-soft outline-none hover:text-ink focus-visible:outline-2 focus-visible:outline-accent pointer-coarse:min-h-11 pointer-coarse:px-3";

/** The focus ring of a control of React Aria. */
export const focusClass = "outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-accent";

/** A link in a text or a row of its own, with a focus ring close around it. */
export const textLinkClass = `${linkClass} outline-none focus-visible:outline-2 focus-visible:outline-accent`;

/** The box around a Markdown editor for a comment, a step's text or a question. */
export const editorBoxClass =
  "min-h-14 w-full rounded-lg border border-line-strong bg-surface focus-within:border-accent";

/** Two buttons beside each other, on a phone each half the width. */
export const buttonPairClass = "flex gap-2 max-sm:grid max-sm:grid-cols-2";

/** A quiet button that reads as a line of text, often with an icon before it; each use picks the gap to that. */
export const textButtonClass =
  "-ml-1 flex min-h-9 items-center self-start rounded-lg px-1 text-sm text-ink-soft hover:text-ink pointer-coarse:min-h-11";

/** A plain text field that grows with its text; each use picks the least height. */
export { writingClass as textAreaClass } from "@grove/web-shared/ui/field";
