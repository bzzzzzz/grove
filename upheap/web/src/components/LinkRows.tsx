import { ArrowDown, ArrowUp, Plus, X } from "lucide-react";
import { useEffect, useRef } from "react";

import type { HeapLink } from "../api/schema";
import { inputClass } from "../pages/settingsForm";
import { compactButtonClass, textButtonClass } from "./buttons";
import { useFocusAfterRender } from "./useFocusAfterRender";

/** A link being edited: the heap's link with an ID of its own, so a row keeps its place in the form as others move. */
export type LinkRow = HeapLink & { id: number };

/** The rows to begin editing `links` with, and the links that the rows say. */
export const linkRows = (links: HeapLink[]): LinkRow[] => links.map(({ name, url }, id) => ({ name, url, id }));
export const linksOf = (rows: LinkRow[]): HeapLink[] => rows.map(({ name, url }) => ({ name, url }));

const fieldClass = `${inputClass} max-sm:basis-full`;

/**
 * A heap's named links as a form of rows, each with its name, its address and buttons to move and remove it, and Add a
 * link below. The caller holds the draft. With `autoFocus` and no rows, the focus goes to Add a link.
 */
export function LinkRows({
  rows,
  onChange,
  autoFocus = false,
}: {
  rows: LinkRow[];
  onChange: (rows: LinkRow[]) => void;
  autoFocus?: boolean;
}) {
  const addButton = useRef<HTMLButtonElement>(null);
  const focusAfterRender = useFocusAfterRender();
  const focusAdd = useRef(autoFocus && rows.length === 0);
  useEffect(() => {
    if (focusAdd.current) addButton.current?.focus();
  }, []);
  const nameInput = (id: number) => () => document.querySelector<HTMLInputElement>(`[data-link-name="${id}"]`);

  const change = (id: number, field: "name" | "url", value: string) =>
    onChange(rows.map((row) => (row.id === id ? { ...row, [field]: value } : row)));
  const move = (index: number, by: -1 | 1) => {
    const next = [...rows];
    const [moved] = next.splice(index, 1);
    if (moved) next.splice(index + by, 0, moved);
    onChange(next);
  };
  const add = () => {
    const id = Math.max(-1, ...rows.map((row) => row.id)) + 1;
    onChange([...rows, { id, name: "", url: "" }]);
    focusAfterRender(nameInput(id));
  };
  const remove = (index: number) => {
    // The focus goes to the row that takes its place, else the one before it, else "Add a link".
    const neighbour = rows[index + 1] ?? rows[index - 1];
    onChange(rows.filter((_, at) => at !== index));
    focusAfterRender(neighbour ? nameInput(neighbour.id) : () => addButton.current);
  };

  return (
    <>
      {rows.map((row, index) => (
        <div key={row.id} className="flex flex-wrap items-center gap-2">
          <input
            aria-label={`Link ${index + 1} name`}
            data-link-name={row.id}
            value={row.name}
            maxLength={200}
            onChange={(e) => change(row.id, "name", e.target.value)}
            className={`${fieldClass} sm:flex-1`}
          />
          <input
            aria-label={`Link ${index + 1} address`}
            inputMode="url"
            value={row.url}
            maxLength={2000}
            placeholder="https://…"
            onChange={(e) => change(row.id, "url", e.target.value)}
            className={`${fieldClass} sm:flex-[2]`}
          />
          <button
            type="button"
            disabled={index === 0}
            onClick={() => move(index, -1)}
            aria-label={`Move link ${index + 1} up`}
            className={compactButtonClass.icon}
          >
            <ArrowUp aria-hidden="true" className="size-4" />
          </button>
          <button
            type="button"
            disabled={index === rows.length - 1}
            onClick={() => move(index, 1)}
            aria-label={`Move link ${index + 1} down`}
            className={compactButtonClass.icon}
          >
            <ArrowDown aria-hidden="true" className="size-4" />
          </button>
          <button
            type="button"
            onClick={() => remove(index)}
            aria-label={`Remove link ${index + 1}`}
            className={compactButtonClass.icon}
          >
            <X aria-hidden="true" className="size-4" />
          </button>
        </div>
      ))}
      <button ref={addButton} type="button" onClick={add} className={`${textButtonClass} gap-2`}>
        <Plus aria-hidden="true" className="size-4" />
        Add a link
      </button>
    </>
  );
}
