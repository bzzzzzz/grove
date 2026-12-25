// The bar, and below it a frame for each page that was opened. A frame stays when another page is shown, so coming back
// finds it as it was, with what was half written.
//
// Which page is shown is in the address, and the page's own path after its name. Going on inside a page makes an entry of
// the browser's history by itself, in the frame, so here the address only follows it; switching makes one here.
import type { FromPage, FromShell } from "@grove/web-shared/shell";
import type { Theme } from "@grove/web-shared/theme";
import { useCallback, useEffect, useRef, useState, type MouseEvent } from "react";

import { keepLast, keepPlace, readAddress, readPlaces, writeAddress, type Place } from "./address";
import { askAddress, readPages, type Page } from "./api";
import { ThemeButton } from "./ThemeButton";
import { useTheme } from "./theme";

/** A page that was opened. */
interface Opened {
  /** Changes when it is loaded anew, at an address asked for again. */
  turn: number;
  /** Where it is, or is to be. */
  path: string;
  title?: string;
  /** What the frame loads, once it is known. */
  address?: string;
  problem?: string;
}

declare global {
  interface Window {
    /** Shows a page, at a path of it when the address has one: `/browse/g/Life`. For Grove.app, which has no other way in. */
    groveShow?: (address: string) => void;
  }
}

const currentAddress = () => location.pathname + location.search + location.hash;

export function App() {
  const [pages, setPages] = useState<Page[]>();
  const [problem, setProblem] = useState<string>();
  const [opened, setOpened] = useState<Record<string, Opened>>({});
  const [current, setCurrent] = useState<string>();
  const [theme, setTheme] = useTheme();
  const frames = useRef(new Map<string, HTMLIFrameElement>());
  // The latest, for what is called by the browser.
  const now = useRef({ opened, current, theme });
  useEffect(() => {
    now.current = { opened, current, theme };
  });

  const open = useCallback((name: string, path: string) => {
    const turn = (now.current.opened[name]?.turn ?? 0) + 1;
    const change = (more: Partial<Opened>) =>
      setOpened((before) =>
        before[name]?.turn === turn ? { ...before, [name]: { ...before[name], ...more } } : before,
      );
    setOpened((before) => ({ ...before, [name]: { turn, path, title: before[name]?.title } }));
    askAddress(name, path).then(
      (address) => change({ address }),
      (error: unknown) => change({ problem: error instanceof Error ? error.message : "It can't be opened." }),
    );
  }, []);

  /** Shows a page. `enter`: as the person switches to it, which Back undoes. */
  const show = useCallback(
    ({ name, path }: Place, enter: boolean) => {
      const there = now.current.opened[name];
      const to = path ?? there?.path ?? readPlaces().places[name] ?? "/";
      if (!there || there.path !== to || there.problem !== undefined) open(name, to);
      if (enter && name !== now.current.current) history.pushState(null, "", writeAddress(name, to));
      else history.replaceState(null, "", writeAddress(name, to));
      setCurrent(name);
      keepLast(name);
    },
    [open],
  );

  const look = useCallback(
    () =>
      readPages().then(
        (found) => {
          setProblem(undefined);
          // The same ones make nothing new.
          setPages((before) => (JSON.stringify(before) === JSON.stringify(found) ? before : found));
          return found;
        },
        (error: unknown) => {
          // Its server says how to get back in.
          if (error instanceof Error && "status" in error && error.status === 401) location.reload();
          setProblem(error instanceof Error ? error.message : "Something went wrong.");
          return undefined;
        },
      ),
    [],
  );

  const started = useRef(false);
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    const pages = look();
    const place = readAddress(currentAddress());
    // A page that the address names doesn't wait for the list.
    const first = place
      ? Promise.resolve(place)
      : pages.then((found) => {
          const { last } = readPlaces();
          const name = (found?.find((page) => page.name === last) ?? found?.[0])?.name;
          return name === undefined ? undefined : { name };
        });
    void first.then((place) => place && show(place, false));
  }, [look, show]);

  useEffect(() => {
    // An extension may have been turned on or off meanwhile.
    const seen = () => {
      if (document.visibilityState === "visible") void look();
    };
    const back = () => {
      const place = readAddress(currentAddress());
      if (!place) return;
      setCurrent(place.name);
      keepLast(place.name);
      // The frame goes back by itself, and says so. Until then it is where it was, which the address may not know: WebKit
      // keeps the one from before the page went on.
      const there = now.current.opened[place.name];
      if (there) history.replaceState(null, "", writeAddress(place.name, there.path));
      // As after a reload.
      else open(place.name, place.path ?? "/");
    };
    document.addEventListener("visibilitychange", seen);
    window.addEventListener("popstate", back);
    window.groveShow = (address) => {
      const place = readAddress(address);
      if (place) show(place, true);
    };
    return () => {
      document.removeEventListener("visibilitychange", seen);
      window.removeEventListener("popstate", back);
      delete window.groveShow;
    };
  }, [look, open, show]);

  useEffect(() => {
    const hear = (event: MessageEvent<FromPage | null>) => {
      const said = event.data;
      const [name, frame] = [...frames.current].find(([, frame]) => frame.contentWindow === event.source) ?? [];
      if (name === undefined || frame === undefined || typeof said?.grove !== "string") return;
      const answer = (message: FromShell) => frame.contentWindow?.postMessage(message, event.origin);
      if (said.grove === "at") {
        const { path, title } = said;
        if (!path.startsWith("/")) return;
        setOpened((before) => (before[name] ? { ...before, [name]: { ...before[name], path, title } } : before));
        keepPlace(name, path);
        if (name === now.current.current) history.replaceState(null, "", writeAddress(name, path));
        answer({ grove: "hello", address: location.origin + writeAddress(name, ""), theme: now.current.theme });
      } else if (said.grove === "theme") {
        setTheme(said.theme);
      } else {
        void signIn(name).then((ok) => answer({ grove: "signed-in", ok }));
      }
    };
    window.addEventListener("message", hear);
    return () => window.removeEventListener("message", hear);
  }, [setTheme]);

  useEffect(() => {
    tellTheme(frames.current.values(), theme);
  }, [theme]);

  const shown = current === undefined ? undefined : opened[current];
  const title = pages?.find((page) => page.name === current)?.title ?? current;
  useEffect(() => {
    document.title = shown?.title || title || "Grove";
  }, [shown?.title, title]);

  const address = shown?.address;
  useEffect(() => {
    // The keys go to the page, and it looks again at what may have changed, as a window that comes to the front does.
    if (current !== undefined && address !== undefined) frames.current.get(current)?.contentWindow?.focus();
  }, [current, address]);

  const pick = (event: MouseEvent, name: string) => {
    // To a tab or a window of its own.
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    show({ name }, true);
  };

  const isMissing = pages !== undefined && current !== undefined && !pages.some((page) => page.name === current);
  return (
    <div className="fixed inset-x-0 top-(--seen-top,0px) flex h-(--seen-height,100%) flex-col">
      <header className="flex shrink-0 items-center gap-1 border-b border-line bg-sunken pt-[env(safe-area-inset-top)] pr-[max(env(safe-area-inset-right),0.5rem)] pl-[max(env(safe-area-inset-left),0.5rem)]">
        <img src="/favicon.svg" alt="" className="mr-1 hidden size-5 rounded sm:block" />
        <nav aria-label="Pages" className="flex min-w-0 flex-1 gap-0.5 overflow-x-auto [scrollbar-width:none]">
          {pages?.map(({ name, title }) => (
            <a
              key={name}
              href={writeAddress(name, opened[name]?.path ?? "/")}
              aria-current={name === current ? "page" : undefined}
              onClick={(event) => pick(event, name)}
              className="flex h-9 shrink-0 items-center border-b-2 border-transparent px-3 text-sm font-medium text-ink-soft hover:text-ink aria-[current]:border-accent aria-[current]:text-ink pointer-coarse:h-11"
            >
              {title}
            </a>
          ))}
        </nav>
        <ThemeButton theme={theme} onPick={setTheme} />
      </header>
      <main className="relative min-h-0 flex-1">
        {Object.entries(opened).map(([name, page]) =>
          page.address === undefined ? null : (
            <iframe
              key={`${name} ${page.turn}`}
              ref={(frame) => {
                if (!frame) return;
                frames.current.set(name, frame);
                return () => {
                  if (frames.current.get(name) === frame) frames.current.delete(name);
                };
              }}
              src={page.address}
              title={pages?.find((one) => one.name === name)?.title ?? name}
              allow="clipboard-read; clipboard-write; fullscreen"
              // Not `display: none`, in which a page forgets how far it was scrolled.
              className={`absolute inset-0 size-full border-0 ${name === current ? "" : "invisible"}`}
            />
          ),
        )}
        {shown && shown.address === undefined && shown.problem === undefined && (
          <p className="late py-16 text-center text-muted">Opening {title}…</p>
        )}
        {shown?.problem !== undefined && current !== undefined && (
          <Trouble
            what={isMissing ? `There is no page called ${current}, or it is off.` : `${title} can't be opened.`}
            why={isMissing ? undefined : shown.problem}
            onRetry={() => {
              void look();
              open(current, shown.path);
            }}
          />
        )}
        {!shown && problem !== undefined && <Trouble what={problem} onRetry={() => location.reload()} />}
        {!shown && pages?.length === 0 && (
          <p className="px-6 py-16 text-center text-muted">
            No extension that is on has a page. <code className="font-mono">grove extensions enable browse</code> turns
            the reader on.
          </p>
        )}
      </main>
      {/* Below the page, where a phone has its own bar for the thumb: a page in a frame can't tell. */}
      <div className="h-[env(safe-area-inset-bottom)] shrink-0 bg-canvas in-[.has-keyboard]:hidden" />
    </div>
  );
}

function Trouble({ what, why, onRetry }: { what: string; why?: string; onRetry: () => void }) {
  return (
    <div role="alert" className="mx-auto flex max-w-md flex-col items-center gap-4 px-6 py-16 text-center">
      <p className="font-medium">{what}</p>
      {why !== undefined && <p className="text-sm break-words text-ink-soft">{why}</p>}
      <button
        type="button"
        onClick={onRetry}
        className="h-9 rounded-lg border border-line-strong bg-surface px-4 text-sm font-medium hover:bg-sunken pointer-coarse:h-11"
      >
        Try again
      </button>
    </div>
  );
}

function tellTheme(frames: Iterable<HTMLIFrameElement>, theme: Theme) {
  // To whatever page is in the frame: a theme is no secret, and its origin is known only once it has spoken.
  for (const frame of frames) frame.contentWindow?.postMessage({ grove: "theme", theme } satisfies FromShell, "*");
}

/**
 * Signs in to a page that stays as it is: its link is spent in a frame nobody sees, whose cookie is the page's too. The
 * sandbox runs none of what the frame loads.
 */
async function signIn(name: string): Promise<boolean> {
  try {
    const address = await askAddress(name, "/");
    const frame = document.createElement("iframe");
    frame.setAttribute("sandbox", "allow-same-origin");
    frame.hidden = true;
    frame.src = address;
    await new Promise<void>((resolve, reject) => {
      frame.onload = () => resolve();
      frame.onerror = () => reject(new Error("not loaded"));
      document.body.append(frame);
    }).finally(() => frame.remove());
    return true;
  } catch {
    return false;
  }
}
