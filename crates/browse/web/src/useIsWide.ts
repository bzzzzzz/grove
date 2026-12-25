import { useSyncExternalStore } from "react";

// Tailwind's `xl`, from which Upheap's document page has its rail too.
const wide = window.matchMedia("(min-width: 80rem)");

function subscribe(onChange: () => void) {
  wide.addEventListener("change", onChange);
  return () => wide.removeEventListener("change", onChange);
}

/** Whether there is room for a rail beside a record. */
export const useIsWide = () => useSyncExternalStore(subscribe, () => wide.matches);
