import type { KeyboardEvent } from "react";

/**
 * The keys of a title edited in place, which saves when it is left: Enter leaves it, and Escape puts the `saved` title
 * back first and keeps the item open.
 */
export const titleKeys = (saved: string) => (event: KeyboardEvent<HTMLTextAreaElement>) => {
  if (event.key !== "Enter" && event.key !== "Escape") return;
  event.preventDefault();
  if (event.key === "Escape") {
    event.stopPropagation();
    event.currentTarget.value = saved;
  }
  event.currentTarget.blur();
};
