// The fields a person writes in (ux.md, Parts).

/**
 * The box of an input or a select: as tall as a button, with a border that shows. It shows the focus on its border,
 * as a ring around it would be cut off where a form scrolls. Each use gives it a width and a text size.
 */
export const fieldBoxClass =
  "min-h-9 min-w-0 rounded-lg border border-line-strong bg-surface px-2.5 py-1.5 text-ink outline-none placeholder:text-muted focus:border-accent disabled:opacity-50 aria-invalid:border-overdue-ink pointer-coarse:min-h-11";

/** A field of a form: as wide as its place, and 16 px to a finger, so that iOS doesn't zoom. */
export const fieldClass = `w-full text-sm pointer-coarse:text-base ${fieldBoxClass}`;

/** A text area for longer words, such as a comment: it grows with them, and each use picks its least height. */
export const writingClass =
  "field-sizing-content w-full rounded-lg border border-line-strong bg-surface px-2.5 py-1.5 text-base text-ink outline-none placeholder:text-muted focus:border-accent";

/** The label above a field. */
export const fieldLabelClass = "text-xs font-medium text-ink-soft";

/** What is said under a field: a hint, or why what it holds can't be taken. */
export const fieldHintClass = "text-xs text-muted";
export const fieldErrorClass = "text-xs font-medium text-overdue-ink";
