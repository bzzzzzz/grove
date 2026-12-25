// Between a page and Grove's own page, `grove home`, which shows it in a frame under one address with the others
// (docs/dev/work/extensions-design.md, "One address"). Only that page may frame another: every server says so in
// `frame-ancestors`. So whoever is above is Grove's, and what is sent there needs no more care.
//
// Outside a frame nothing here does anything.
import type { Theme } from "./theme";

/** What a page tells the one above. */
export type FromPage =
  /** Where the page is, and its title: as it starts, and whenever either changes. */
  | { grove: "at"; path: string; title: string }
  /** The person picked a theme on the page. */
  | { grove: "theme"; theme: Theme }
  /** The page's session has ended: it asks for a new one, without being loaded again. */
  | { grove: "signed-out" };

/** What the one above tells a page. */
export type FromShell =
  /** The answer to its first `at`. `address` is the page's folder in Grove's address. */
  | { grove: "hello"; address: string; theme: Theme }
  | { grove: "theme"; theme: Theme }
  /** The answer to `signed-out`. */
  | { grove: "signed-in"; ok: boolean };

export const isFramed = window.parent !== window;

function tell(message: FromPage) {
  if (isFramed) window.parent.postMessage(message, "*");
}

/** Calls `hear` with what the one above says from now on; returns how to stop. */
function hearShell(hear: (message: FromShell) => void): () => void {
  const listener = (event: MessageEvent<FromShell | null>) => {
    if (isFramed && event.source === window.parent && typeof event.data?.grove === "string") hear(event.data);
  };
  window.addEventListener("message", listener);
  return () => window.removeEventListener("message", listener);
}

export function tellTheme(theme: Theme) {
  tell({ grove: "theme", theme });
}

/** Follows the theme picked for all pages. */
export function hearTheme(use: (theme: Theme) => void) {
  hearShell((message) => {
    if (message.grove === "hello" || message.grove === "theme") use(message.theme);
  });
}

/**
 * Has the one above follow where the page is. Called once, before the router is made: a router keeps the `pushState`
 * it finds.
 */
export function joinShell() {
  if (!isFramed) return;
  let told = "";
  const say = () => {
    const path = location.pathname + location.search + location.hash;
    const title = document.title;
    if (told === `${path}\n${title}`) return;
    told = `${path}\n${title}`;
    tell({ grove: "at", path, title });
  };
  for (const name of ["pushState", "replaceState"] as const) {
    const change = history[name].bind(history);
    history[name] = (...args) => {
      change(...args);
      say();
    };
  }
  window.addEventListener("popstate", say);
  window.addEventListener("hashchange", say);
  new MutationObserver(say).observe(document.head, { childList: true, subtree: true, characterData: true });

  let address: string | undefined;
  hearShell((message) => {
    if (message.grove === "hello") address = message.address;
  });
  // A link to another tab leads to the page in Grove's address, not to the page alone.
  window.addEventListener("click", (event) => {
    const link = event.target instanceof Element ? event.target.closest("a") : null;
    if (address === undefined || link?.target !== "_blank" || link.origin !== location.origin) return;
    // A file.
    if (link.pathname.startsWith("/api/")) return;
    event.preventDefault();
    window.open(address + link.pathname + link.search + link.hash, "_blank", "noopener");
  });
  say();
}

const PATIENCE = 20_000;
let asking: Promise<boolean> | undefined;

/** Has the one above sign the page in again; whether it is. Several requests that find out at once ask once. */
export function signInAgain(): Promise<boolean> {
  if (!isFramed) return Promise.resolve(false);
  asking ??= new Promise<boolean>((resolve) => {
    const done = (ok: boolean) => {
      stop();
      clearTimeout(late);
      asking = undefined;
      resolve(ok);
    };
    const stop = hearShell((message) => {
      if (message.grove === "signed-in") done(message.ok);
    });
    const late = setTimeout(() => done(false), PATIENCE);
    tell({ grove: "signed-out" });
  });
  return asking;
}

/** As `fetch`. In a frame, a request that is refused as nobody is signed in is sent again once somebody is. */
export async function fetchSignedIn(input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
  // A request can be sent once, and its body read once.
  const again = isFramed && input instanceof Request ? input.clone() : input;
  const response = await fetch(input, init);
  if (response.status !== 401 || !isFramed || !(await signInAgain())) return response;
  return fetch(again, init);
}
