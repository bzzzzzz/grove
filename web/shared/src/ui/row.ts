// A row of a tree or a list at the side of a page (ux.md, Parts).

const rowBase = "flex min-h-8 min-w-0 items-center gap-1.5 rounded-lg px-2 text-sm pointer-coarse:min-h-11";

/** The row of what is open has the amber ground; any other shows that the pointer is over it. */
export function rowClass(isCurrent = false): string {
  return isCurrent
    ? `${rowBase} bg-accent/20 font-medium text-accent-ink`
    : `${rowBase} text-ink-soft hover:bg-line/60 hover:text-ink`;
}
