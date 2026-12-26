import { useSyncExternalStore } from "react";

/** A phone's width, under Tailwind's `sm`: where an overlay is a sheet from the bottom. */
export const PHONE = "(max-width: 639.98px)";

/** Whether the media query matches, kept current as the window changes. */
export function useMedia(query: string): boolean {
  return useSyncExternalStore(
    (onChange) => {
      const list = window.matchMedia(query);
      list.addEventListener("change", onChange);
      return () => list.removeEventListener("change", onChange);
    },
    () => window.matchMedia(query).matches,
  );
}
