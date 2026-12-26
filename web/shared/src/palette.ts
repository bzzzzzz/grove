// The look of the palette that ⌘K opens, which is the reader's search and Upheap's Find. Only the look: Upheap's is of
// React Aria's components, and the reader has none of them.

/** How long after the last keystroke the search is sent. */
export const SEARCH_DELAY_MS = 150;

export const paletteClass = {
  /** Around the palette, over the page, whose edges and shade each app adds. */
  overlay:
    "fixed z-50 flex items-start justify-center px-2 pt-[max(env(safe-area-inset-top),0.5rem)] pb-2 sm:px-4 sm:pt-[10vh]",
  /** The palette: at the top of the screen, and on a phone as wide as it. */
  panel:
    "flex max-h-full w-full max-w-[560px] flex-col overflow-hidden rounded-2xl bg-surface text-ink shadow-xl sm:max-h-[80dvh]",
  /** The line with the field, its icon and its ✕. */
  head: "relative flex shrink-0 items-center border-b border-line p-2.5",
  icon: "pointer-events-none absolute left-5 size-4 text-muted",
  input:
    "h-10 w-full rounded-[9px] border-2 border-transparent bg-sunken pr-10 pl-9 text-base outline-none placeholder:text-muted focus:border-accent sm:text-sm [&::-webkit-search-cancel-button]:hidden",
  /** ✕. A phone has no Escape, so there it stays and closes the palette once the field is empty. */
  clear: (isEmpty: boolean) =>
    `${isEmpty ? "sm:hidden" : ""} absolute right-2.5 flex size-10 items-center justify-center rounded-xl text-ink-soft hover:text-ink`,
  /** What scrolls under the field. */
  body: "flex min-h-0 flex-1 flex-col overflow-y-auto px-1.5 pt-1 pb-2",
  /** What is said in place of results. */
  note: "px-2.5 py-2 text-sm text-muted",
  /** What is said under them. */
  more: "px-2.5 py-2 text-[13px] text-muted",
  /** The keys, at the foot. */
  keys: "shrink-0 border-t border-line bg-canvas px-3 py-2 text-[11px] text-muted",
};
