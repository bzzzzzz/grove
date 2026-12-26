// The keys of the lists and of the pages around them (ux.md, The list §4).
import { useWindowKeys } from "@grove/web-shared/keys";

import { focusFirstRow } from "./ItemRow";

/** Whether a key was pressed by itself, and not to type. */
export function isPlainKey(event: KeyboardEvent): boolean {
  const target = event.target as HTMLElement | null;
  const typing = target?.closest("input, textarea, select, [contenteditable]");
  return !typing && !event.metaKey && !event.ctrlKey && !event.altKey;
}

/**
 * The keys of a list of items: the arrows start on the first row when nothing has the focus, and Escape calls `leave`,
 * when there is something to leave. The rows handle the arrows, `x` and `s` themselves.
 */
export function useListKeys(leave: (() => void) | undefined) {
  useWindowKeys((event) => {
    if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey) return;
    if (event.key === "ArrowDown" && document.activeElement === document.body) {
      event.preventDefault();
      focusFirstRow();
    } else if (event.key === "Escape" && leave && !document.querySelector("[role=dialog]")) {
      event.preventDefault();
      leave();
    }
  });
}
