// Search over the open graph, in a palette in the style of Upheap's Find (upheap/web/src/components/FindPalette.tsx):
// ⌘K or Ctrl+K, or the Search button, opens it; typing searches as `grove search` does; ↑↓ move, Enter opens the
// record in place, Esc closes.
import { messageOf } from "@grove/web-shared/http";
import { MAC, useWindowKeys } from "@grove/web-shared/keys";
import { paletteClass, SEARCH_DELAY_MS } from "@grove/web-shared/ui/palette";
import { useSettled } from "@grove/web-shared/useSettled";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { Search, X } from "lucide-react";
import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";

import { searchQuery, type Found } from "../api";

const rowClass =
  "flex min-h-11 w-full cursor-pointer items-center gap-2.5 rounded-lg px-2.5 text-left text-base sm:min-h-9 sm:text-sm";

/**
 * The palette, a modal at the top of the screen; on a phone it fills the width. Mounted while open, so each opening
 * starts with an empty field. Focus goes back where it was when it closes.
 */
export function SearchPalette({ graph, onClose }: { graph: string; onClose: () => void }) {
  const navigate = useNavigate();
  const [text, setText] = useState("");
  const [highlighted, setHighlighted] = useState(0);
  const listId = useId();
  const field = useRef<HTMLInputElement>(null);
  const words = text.trim();
  // The words the search is sent for, once typing has stopped.
  const settled = useSettled(words, SEARCH_DELAY_MS);
  useEffect(() => {
    const before = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    field.current?.focus();
    return () => before?.focus();
  }, []);
  const search = useQuery({
    ...searchQuery(graph, settled),
    enabled: settled !== "",
    placeholderData: keepPreviousData,
  });
  // The results answer what is typed now, not the previous words' rows that stay while the next load. Until then
  // Enter does nothing, so it never opens a row the person didn't see for these words.
  const asked = words !== "" && settled === words;
  const current = asked && !search.isPlaceholderData && search.data !== undefined;
  const error = asked && search.isError ? search.error : null;
  const pending = words !== "" && !current && !error;
  const rows: Found[] = current ? search.data.records : [];
  const at = Math.min(highlighted, Math.max(rows.length - 1, 0));
  // Each answer starts with its first row highlighted.
  const [answered, setAnswered] = useState(search.dataUpdatedAt);
  if (answered !== search.dataUpdatedAt) {
    setAnswered(search.dataUpdatedAt);
    setHighlighted(0);
  }

  const open = (row: Found) => {
    onClose();
    void navigate({ to: "/g/$graph/$", params: { graph, _splat: row.path } });
  };

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      onClose();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (rows.length === 0) return;
      const step = event.key === "ArrowDown" ? 1 : -1;
      setHighlighted((at + step + rows.length) % rows.length);
    } else if (event.key === "Enter") {
      event.preventDefault();
      const row = rows[at];
      if (row && !pending) open(row);
    }
  };

  const optionId = (index: number) => `${listId}-${index}`;
  return (
    <div className={`${paletteClass.overlay} inset-0`}>
      <button
        type="button"
        aria-label="Close the search"
        tabIndex={-1}
        onClick={onClose}
        className="absolute inset-0 cursor-default bg-black/40"
      />
      <div role="dialog" aria-modal="true" aria-label="Search" className={`${paletteClass.panel} relative`}>
        <div className={paletteClass.head}>
          <Search aria-hidden="true" className={paletteClass.icon} />
          <input
            ref={field}
            type="search"
            role="combobox"
            aria-label="Search"
            aria-expanded={rows.length > 0}
            aria-controls={listId}
            aria-activedescendant={rows.length > 0 ? optionId(at) : undefined}
            aria-autocomplete="list"
            autoComplete="off"
            spellCheck={false}
            placeholder={`Search ${graph}`}
            value={text}
            onChange={(event) => setText(event.target.value)}
            onKeyDown={onKeyDown}
            className={paletteClass.input}
          />
          <button
            type="button"
            aria-label={text === "" ? "Close" : "Clear"}
            onClick={() => (text === "" ? onClose() : (setText(""), field.current?.focus()))}
            className={paletteClass.clear(text === "")}
          >
            <X aria-hidden="true" className="size-4" />
          </button>
        </div>
        <div className={paletteClass.body}>
          {words === "" && (
            <p className={paletteClass.note}>
              Find a record by words of its title, fields or text, documents included.
            </p>
          )}
          {pending && <p className={paletteClass.note}>Searching…</p>}
          {error && (
            <p role="alert" className="px-2.5 py-2 text-sm text-overdue-ink">
              {messageOf(error, "The search failed.")}
            </p>
          )}
          {current && rows.length === 0 && <p className={paletteClass.note}>Nothing matches “{words}”.</p>}
          <ul id={listId} role="listbox" aria-label="Results" className={rows.length === 0 ? "hidden" : ""}>
            {rows.map((row, index) => (
              <li
                key={row.path}
                id={optionId(index)}
                role="option"
                aria-selected={index === at}
                onMouseMove={() => index !== at && setHighlighted(index)}
                onClick={() => open(row)}
                className={`${rowClass} ${index === at ? "bg-sunken" : ""}`}
              >
                <span className="min-w-0 flex-1 truncate">{row.title}</span>
                <span className="hidden max-w-[45%] shrink-0 truncate text-[13px] text-muted sm:inline">
                  {row.path}
                </span>
                {row.byMeaning && (
                  <span
                    className="shrink-0 text-xs text-muted"
                    title="It doesn't have these words, but is near in meaning"
                  >
                    similar
                  </span>
                )}
                <span className="shrink-0 font-mono text-xs text-muted">{row.type}</span>
              </li>
            ))}
          </ul>
          {current && search.data.truncated && (
            <p className={paletteClass.more}>More records match. Keep typing to narrow them.</p>
          )}
        </div>
        <p aria-hidden="true" className={`${paletteClass.keys} hidden lg:pointer-fine:block`}>
          ↑↓ move · ↵ open · esc
        </p>
      </div>
    </div>
  );
}

/** Opens the palette on ⌘K, or Ctrl+K off a Mac, from anywhere on the page. */
export function useSearchShortcut(open: () => void) {
  useWindowKeys((event) => {
    if (event.key.toLowerCase() === "k" && (MAC ? event.metaKey : event.ctrlKey) && !event.altKey) {
      event.preventDefault();
      open();
    }
  });
}
