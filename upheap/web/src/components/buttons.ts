// Token-styled buttons from the first-set mockups (WideAccount), for pages fitted to the first-set palette. Touch
// keeps 44 px targets.
export const buttonClass =
  "inline-flex items-center justify-center gap-2 text-sm font-medium disabled:not-aria-busy:opacity-40 pointer-coarse:min-h-11";
export const borderedClass = "border border-line-strong bg-surface text-ink hover:bg-sunken";
/** For buttons without a visible border, so they stand as tall as bordered ones beside them. */
const unborderedClass = "border border-transparent";

/**
 * Buttons 38 px tall, as tall as a 38 px input beside them, or in a dialog: the wide replace confirm, and Save and
 * Cancel on Account, and Sign out there.
 */
const compactClass = `${buttonClass} rounded-[9px] py-2`;
export const compactButtonClass = {
  primary: `${compactClass} ${unborderedClass} bg-ink px-3.5 font-semibold text-surface`,
  quiet: `${compactClass} ${unborderedClass} px-3 text-ink-soft hover:text-ink`,
  bordered: `${compactClass} px-3 ${borderedClass}`,
  danger: `${compactClass} ${unborderedClass} bg-overdue-ink px-3.5 font-semibold text-surface`,
  /** Bordered, in red: an action that ends something but needs no confirm, such as Sign out. */
  borderedDanger: `${compactClass} px-3 border border-line-strong bg-surface text-overdue-ink hover:bg-sunken`,
  /** Unbordered, in red: an action that asks first, such as Archive. */
  quietDanger: `${compactClass} ${unborderedClass} px-3 text-overdue-ink hover:bg-overdue-soft`,
  /** A square button with only an icon, which carries the `aria-label`: 36 px, 44 px to a finger. */
  icon: `${buttonClass} ${unborderedClass} size-9 shrink-0 rounded-[9px] text-ink-soft hover:bg-sunken hover:text-ink pointer-coarse:size-11`,
};

/** The chip's pill, shared by the rank and agent chips (ux.md, The item): 44 px tall where the pointer is coarse. */
export const chipClass =
  "inline-flex min-h-6 items-center rounded-full border border-line bg-sunken px-2 text-xs text-ink-soft outline-none hover:text-ink focus-visible:outline-2 focus-visible:outline-accent pointer-coarse:min-h-11 pointer-coarse:px-3";

/** The focus ring of a control of React Aria. */
export const focusClass = "outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-accent";

/** A link in a text or a row of its own, underlined, with a focus ring close around it. */
export const textLinkClass =
  "text-accent-ink underline underline-offset-2 outline-none focus-visible:outline-2 focus-visible:outline-accent";

/** The label above a field of an item's forms. */
export const fieldLabelClass = "text-xs font-medium text-ink-soft";

/** The box around a Markdown editor for a comment, a step's text or a question. */
export const editorBoxClass = "min-h-14 w-full rounded-lg border border-line bg-surface focus-within:border-accent";

/** Two buttons beside each other, on a phone each half the width. */
export const buttonPairClass = "flex gap-2 max-sm:grid max-sm:grid-cols-2";

/** A quiet button that reads as a line of text, often with an icon before it; each use picks the gap to that. */
export const textButtonClass =
  "-ml-1 flex min-h-9 items-center self-start rounded-lg px-1 text-sm text-ink-soft hover:text-ink pointer-coarse:min-h-11";

/** A plain text field that grows with its text; each use picks the least height. */
export const textAreaClass =
  "field-sizing-content w-full rounded-lg border border-line bg-surface px-2 py-1.5 text-base outline-none focus:border-accent";

/** A square button with only an icon, softer cornered than `compactButtonClass.icon`: in the item's pane and a popover. */
export const iconButtonClass =
  "flex size-9 items-center justify-center rounded-lg text-ink-soft hover:bg-sunken pointer-coarse:size-11";
