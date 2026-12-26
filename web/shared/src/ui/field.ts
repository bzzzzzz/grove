// The fields a person writes in (ux.md, Parts).

/** An input, a select or a text area: as tall as a button, and 16 px to a finger, so that iOS doesn't zoom. */
export const fieldClass =
  "min-h-9 w-full min-w-0 rounded-lg border border-line-strong bg-surface px-2.5 py-1.5 text-sm text-ink placeholder:text-muted disabled:opacity-50 pointer-coarse:min-h-11 pointer-coarse:text-base";

/** The label above a field. */
export const fieldLabelClass = "text-xs font-medium text-ink-soft";

/** What is said under a field: a hint, or why what it holds can't be taken. */
export const fieldHintClass = "text-xs text-muted";
export const fieldErrorClass = "text-xs font-medium text-overdue-ink";
