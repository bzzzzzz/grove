// Values of fields as `grove` prints them, read into what is shown.

import type { RecordView } from "./tg.ts";

export type Shown =
  | { kind: "text"; text: string }
  | { kind: "url"; url: string }
  /** `ref` is missing for a link that `grove` can't be asked about by what it says, as one into another graph. */
  | { kind: "link"; ref: string | undefined; label: string; note: string | undefined }
  | { kind: "source"; at: Shown; what: string | undefined }
  | { kind: "list"; items: Shown[] }
  | { kind: "group"; fields: [string, Shown][] };

export function readValue(value: unknown): Shown {
  return read(unwrap(value));
}

/** `grove` wraps the value of a field that isn't declared, or not valid for it, and each value in it, with its kind. */
function unwrap(value: unknown): unknown {
  if (Array.isArray(value)) {
    return value.map(unwrap);
  }
  if (!isObject(value)) {
    return value;
  }
  if ("kept" in value && "value" in value) {
    return unwrap(value.value);
  }
  return Object.fromEntries(Object.entries(value).map(([name, field]) => [name, unwrap(field)]));
}

function read(value: unknown): Shown {
  if (Array.isArray(value)) {
    return { kind: "list", items: value.map(read) };
  }
  if (!isObject(value)) {
    const text = String(value);
    return /^https?:\/\/\S+$/.test(text) ? { kind: "url", url: text } : { kind: "text", text };
  }
  if (isObject(value.to)) {
    return readLink(value.to, value.note);
  }
  if (isSource(value)) {
    return { kind: "source", at: read(value.at), what: typeof value.what === "string" ? value.what : undefined };
  }
  return { kind: "group", fields: Object.entries(value).map(([name, field]) => [name, read(field)]) };
}

function readLink(to: Record<string, unknown>, note: unknown): Shown {
  const shown = { kind: "link", note: typeof note === "string" ? note : undefined } as const;
  if (typeof to.path === "string") {
    return { ...shown, ref: to.path, label: to.path.split("/").at(-1) ?? to.path };
  }
  if (typeof to.id === "string") {
    return { ...shown, ref: `id:${to.id}`, label: to.id };
  }
  return { ...shown, ref: undefined, label: typeof to.name === "string" ? to.name : JSON.stringify(to) };
}

/** The fields a table of the records has a column for: each that one of them has, but for groups, too big for a cell. */
export function listColumns(records: RecordView[]): string[] {
  const columns = new Set<string>();
  for (const record of records) {
    for (const [name, value] of Object.entries(record.fields)) {
      if (readValue(value).kind !== "group") {
        columns.add(name);
      }
    }
  }
  return [...columns];
}

/** Whether it is a link out of the graph: where, of what kind, and maybe what is there and when to go. */
function isSource(value: Record<string, unknown>): boolean {
  const known = ["at", "kind", "what", "when"];
  return "at" in value && "kind" in value && Object.keys(value).every((key) => known.includes(key));
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}
