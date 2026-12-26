// The keys a page hears wherever the focus is.
import { useEffect, useEffectEvent } from "react";

/** Whether the keyboard is a Mac's, which has ⌘ where the others have Ctrl. */
export const MAC = /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);

/** Calls the latest `onKey` for every key pressed on the page while the component is there. */
export function useWindowKeys(onKey: (event: KeyboardEvent) => void) {
  const hear = useEffectEvent(onKey);
  useEffect(() => {
    const listen = (event: KeyboardEvent) => hear(event);
    window.addEventListener("keydown", listen);
    return () => window.removeEventListener("keydown", listen);
  }, []);
}
