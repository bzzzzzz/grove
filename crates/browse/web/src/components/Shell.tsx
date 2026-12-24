// The reader's shell, in Upheap's look (docs/dev/upheap/ux.md, Layout): on a wide screen a sidebar with the graph
// switcher and the tree beside the record; on a phone a bar at the top, whose button opens the tree as a drawer.
import { Link, useNavigate } from "@tanstack/react-router";
import { BookOpen, Menu, Search, X } from "lucide-react";
import { useCallback, useState } from "react";

import { useGraphs } from "../api";
import { RecordPage } from "./RecordPage";
import { MAC, SearchPalette, useSearchShortcut } from "./SearchPalette";
import { Tree } from "./Tree";

/** The graphs, as a native select: one tap on a phone, the keyboard on a computer. */
function GraphSwitcher({ graph }: { graph: string }) {
  const graphs = useGraphs();
  const navigate = useNavigate();
  const listed = graphs.data ?? [{ name: graph, usable: true }];
  return (
    <label className="flex flex-col gap-1">
      <span className="px-1 text-xs font-semibold tracking-wide text-ink-soft uppercase sm:text-[11px]">Graph</span>
      <select
        aria-label="Graph"
        value={graph}
        onChange={(event) => void navigate({ to: "/g/$graph/$", params: { graph: event.target.value, _splat: "" } })}
        className="h-9 cursor-pointer rounded-lg border border-line bg-surface px-2 text-sm font-medium text-ink pointer-coarse:h-11"
      >
        {listed.map((entry) => (
          <option key={entry.name} value={entry.name} disabled={!entry.usable} title={entry.problem ?? undefined}>
            {entry.name}
            {entry.usable ? "" : " (can't be read)"}
          </option>
        ))}
      </select>
    </label>
  );
}

function Brand() {
  return (
    <div className="flex items-center gap-2 px-1 font-semibold tracking-tight">
      <BookOpen aria-hidden="true" className="size-5 text-accent" />
      Grove
    </div>
  );
}

/** The button that opens the search, with its key on a wide screen. */
function SearchButton({ onSearch }: { onSearch: () => void }) {
  return (
    <button
      type="button"
      onClick={onSearch}
      className="flex h-9 items-center gap-2 rounded-lg border border-line bg-surface px-2.5 text-sm text-ink-soft hover:text-ink pointer-coarse:h-11"
    >
      <Search aria-hidden="true" className="size-4" />
      <span className="flex-1 text-left">Search</span>
      <kbd
        aria-hidden="true"
        className="hidden rounded border border-line-strong px-1 font-sans text-[11px] text-ink-soft lg:pointer-fine:inline"
      >
        {MAC ? "⌘K" : "Ctrl K"}
      </kbd>
    </button>
  );
}

function Navigation({ graph, path, onSearch }: { graph: string; path: string; onSearch: () => void }) {
  return (
    <nav aria-label="Records" className="flex flex-col gap-4">
      <GraphSwitcher graph={graph} />
      <SearchButton onSearch={onSearch} />
      <div className="flex flex-col gap-0.5">
        <Link
          to="/g/$graph/$"
          params={{ graph, _splat: "" }}
          activeOptions={{ exact: true }}
          className="flex min-h-8 items-center rounded-lg px-2 text-sm font-medium text-ink-soft hover:bg-line/60 hover:text-ink data-[status=active]:bg-accent/20 data-[status=active]:text-accent-ink pointer-coarse:min-h-11"
        >
          {graph}
        </Link>
        <Tree graph={graph} current={path} />
      </div>
    </nav>
  );
}

export function Shell({ graph, path, or }: { graph: string; path: string; or?: string }) {
  // The drawer is open on the page it was opened on, so going to a record closes it.
  const [drawerAt, setDrawerAt] = useState<string | null>(null);
  const drawerOpen = drawerAt === `${graph}/${path}`;
  const [searching, setSearching] = useState(false);
  const openSearch = useCallback(() => {
    setDrawerAt(null);
    setSearching(true);
  }, []);
  useSearchShortcut(openSearch);
  return (
    <div className="lg:bg-[linear-gradient(to_right,var(--sunken)_50%,var(--canvas)_50%)]">
      <div className="min-h-dvh sm:flex lg:mx-auto lg:max-w-[92rem]">
        <aside
          aria-label="Graph and tree"
          className="sticky top-0 hidden h-dvh w-72 shrink-0 flex-col gap-5 overflow-y-auto border-r border-line bg-sunken px-3 pt-4 pb-4 sm:flex"
        >
          <Brand />
          <Navigation graph={graph} path={path} onSearch={openSearch} />
        </aside>
        <div className="min-w-0 flex-1 bg-canvas">
          <header className="sticky top-0 z-10 flex items-center gap-2 border-b border-line bg-canvas/95 px-2 pt-[env(safe-area-inset-top)] backdrop-blur sm:hidden">
            <button
              type="button"
              aria-label="Open the tree"
              aria-expanded={drawerOpen}
              onClick={() => setDrawerAt(`${graph}/${path}`)}
              className="flex size-11 items-center justify-center rounded-lg text-ink-soft hover:bg-line/60"
            >
              <Menu aria-hidden="true" className="size-5" />
            </button>
            <span className="min-w-0 flex-1 truncate font-semibold">{graph}</span>
            <button
              type="button"
              aria-label="Search"
              onClick={openSearch}
              className="flex size-11 items-center justify-center rounded-lg text-ink-soft hover:bg-line/60"
            >
              <Search aria-hidden="true" className="size-5" />
            </button>
          </header>
          <main className="mx-auto max-w-3xl px-4 pb-24 sm:px-6 lg:mx-0 lg:max-w-none">
            <RecordPage key={`${graph}/${path}?${or ?? ""}`} graph={graph} path={path} or={or} />
          </main>
        </div>
      </div>
      {searching && <SearchPalette graph={graph} onClose={() => setSearching(false)} />}
      {drawerOpen && (
        <div className="fixed inset-0 z-20 sm:hidden">
          <button
            type="button"
            aria-label="Close the tree"
            tabIndex={-1}
            onClick={() => setDrawerAt(null)}
            className="absolute inset-0 bg-ink/30"
          />
          <div
            role="dialog"
            aria-label="Graph and tree"
            className="absolute inset-y-0 left-0 flex w-[85vw] max-w-80 flex-col gap-4 overflow-y-auto bg-sunken px-3 pt-[max(env(safe-area-inset-top),0.75rem)] pb-[max(env(safe-area-inset-bottom),1rem)] shadow-xl"
          >
            <div className="flex items-center justify-between">
              <Brand />
              <button
                type="button"
                aria-label="Close the tree"
                onClick={() => setDrawerAt(null)}
                className="flex size-11 items-center justify-center rounded-lg text-ink-soft hover:bg-line/60"
              >
                <X aria-hidden="true" className="size-5" />
              </button>
            </div>
            <Navigation graph={graph} path={path} onSearch={openSearch} />
          </div>
        </div>
      )}
    </div>
  );
}
