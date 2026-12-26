// The colour theme the user picked: System, the default, follows the device; Light and Dark set `data-theme` on <html>,
// which theme.css reads. Remembered per browser, in localStorage, since it's about the screen in front of the user. The
// inline script that `appHead` (../vite.ts) puts in each app's index.html applies it before the first paint, so it
// reads the app's key and sets the same attribute and colour scheme; keep the two in step. Storage can be blocked or
// unavailable, so every read and write is guarded, and then the theme is System. What's picked is read back from
// <html>, not storage, so the setting shows what's applied even when storage couldn't keep it.
import { Monitor, Moon, Sun, type LucideIcon } from "lucide-react";
import { useSyncExternalStore } from "react";

import { hearTheme, tellTheme } from "./shell";

export type Theme = "system" | "light" | "dark";

/** The themes to pick from, in this order. */
export const THEMES: readonly { id: Theme; label: string; Icon: LucideIcon }[] = [
  { id: "system", label: "System", Icon: Monitor },
  { id: "light", label: "Light", Icon: Sun },
  { id: "dark", label: "Dark", Icon: Moon },
];

const listeners = new Set<() => void>();

/** For useSyncExternalStore, which wants the same function on every render. */
function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** The theme applied to the page. */
function readTheme(): Theme {
  const theme = document.documentElement.dataset.theme;
  return theme === "light" || theme === "dark" ? theme : "system";
}

/** The theme this browser keeps under `key`, System when none is or storage can't be read. */
function readStoredTheme(key: string): Theme {
  try {
    const value = window.localStorage.getItem(key);
    return value === "light" || value === "dark" ? value : "system";
  } catch {
    return "system";
  }
}

/**
 * Sets or clears `data-theme` on <html>, and its colour scheme, which keeps the browser's own canvas and controls right
 * also before the CSS loads. System needs neither: the CSS follows the device then.
 */
function applyTheme(theme: Theme) {
  const root = document.documentElement;
  if (theme === "system") {
    delete root.dataset.theme;
    root.style.colorScheme = "";
  } else {
    root.dataset.theme = theme;
    root.style.colorScheme = theme;
  }
}

/** The theme an app keeps in localStorage under `key`, the one its index.html reads. */
export function themeKeptAs(key: string) {
  /** Applies `theme` now and remembers it for this browser. */
  function keepTheme(theme: Theme) {
    try {
      if (theme === "system") window.localStorage.removeItem(key);
      else window.localStorage.setItem(key, theme);
    } catch {
      // Not remembered, but it still holds until the page reloads.
    }
    applyTheme(theme);
    listeners.forEach((listener) => listener());
  }

  /** As the person picks one, which holds for the other pages beside this one too. */
  function setTheme(theme: Theme) {
    keepTheme(theme);
    tellTheme(theme);
  }

  return {
    /**
     * Follows a theme picked on Grove's own page, when that shows this one, or in another tab, which reaches this one as a `storage` event; a `null` key means the other
     * tab cleared all storage. Called once, at startup.
     */
    followThemeAcrossTabs() {
      hearTheme(keepTheme);
      const follow = () => {
        applyTheme(readStoredTheme(key));
        listeners.forEach((listener) => listener());
      };
      window.addEventListener("storage", (event) => {
        if (event.key === key || event.key === null) follow();
      });
      // A page restored from the back/forward cache missed the storage events while it was frozen.
      window.addEventListener("pageshow", (event) => {
        if (event.persisted) follow();
      });
    },

    /** The theme picked in this browser, System when none is, and the way to change it. */
    useTheme(): [Theme, (theme: Theme) => void] {
      const theme = useSyncExternalStore(subscribe, readTheme);
      return [theme, setTheme];
    },
  };
}
