// The record that is gone over: what became of it and why, its type and fields, and its file.
import { FieldList, type Plain } from "@grove/web-shared/Fields";
import type { ReactNode } from "react";

import type { Item } from "../api";
import { Content } from "./Content";

/** Where the record is, or would go, as a sentence. */
function whereabouts(graph: string, item: Item): string {
  const place = item.place === "" ? graph : item.place;
  if (item.description) return `In ${place}; only its type and fields are the classifier's`;
  if (item.state === "filed") return `Filed in ${place}`;
  if (place !== null) return `In the inbox; might go in ${place}`;
  return item.state === "unsure" ? "In the inbox; no place fits it" : "In the inbox";
}

/** The record a field leads to, in words, as the review opens none but its own. */
function showRef(to: Plain): ReactNode {
  const words = to.path ?? to.name ?? to.id;
  return typeof words === "string" ? words : JSON.stringify(to);
}

/** `children` is what the last step came to, and the correction. `hidesAnswer` while it is being corrected. */
export function Details({
  graph,
  item,
  hidesAnswer,
  children,
}: {
  graph: string;
  item: Item;
  hidesAnswer: boolean;
  children: ReactNode;
}) {
  return (
    <article aria-label={item.name} className="flex flex-col gap-4">
      <header className="flex flex-col gap-1">
        <h2 className="text-xl font-semibold tracking-tight break-words">{item.name}</h2>
        <p className="text-sm text-ink-soft">
          {whereabouts(graph, item)}
          {item.came_as && item.came_as !== item.name && <span className="text-muted"> · came as {item.came_as}</span>}
        </p>
      </header>
      {children}
      {item.why && (
        <p className={`text-sm whitespace-pre-wrap ${item.state === "failed" ? "text-overdue-ink" : "text-ink-soft"}`}>
          {item.why}
        </p>
      )}
      {!hidesAnswer && (
        <div className="flex flex-col gap-2">
          <p className="text-sm">
            {item.type ? (
              <span className="rounded-md bg-accent/20 px-2 py-0.5 font-medium text-accent-ink">{item.type}</span>
            ) : (
              <span className="text-muted">no type</span>
            )}
          </p>
          {Object.keys(item.fields).length > 0 && <FieldList fields={item.fields} showRef={showRef} />}
        </div>
      )}
      <Content key={`${item.path}?${item.revision}`} graph={graph} item={item} />
    </article>
  );
}
