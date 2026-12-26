// The review's API (crates/classify/src/page/serve.rs): the graphs, what there is to go over in one, and the steps.
import { askJson, graphBase, sending } from "@grove/web-shared/http";
import type { TextPart } from "@grove/web-shared/RecordText";
import type { Destination } from "@grove/web-shared/ui/Destination";
import { queryOptions } from "@tanstack/react-query";

/** A graph the classifier is on for, or with suggestions in it: how it stands, or why that can't be told. */
export interface GraphEntry {
  name: string;
  problem?: string;
  attention?: number;
  line?: string;
  waiting?: number;
  last_run?: string | null;
}

export type Choice = "accept" | "correct" | "comment" | "reject";

/** A folder that is made when the suggestion is accepted. */
export interface Folder {
  path: string;
  description: string | null;
}

/** A link to the record, kept on another one. */
export interface LinkFrom {
  from: string;
  note: string | null;
}

/** Where a record goes and what it is then (crates/classify/src/form.rs). */
export interface Form {
  /** `/` is the graph's root. */
  place: string | null;
  folders: Folder[];
  name: string;
  type: string | null;
  fields: Record<string, unknown>;
  links: LinkFrom[];
}

/** What one edit of a suggestion changes now. */
export interface Change {
  /** Its number, by which it is edited or taken out. */
  edit: number;
  kind: string;
  path?: string;
  title?: string;
  field?: string;
  before?: unknown;
  after?: unknown;
  /** What it overwrites has changed since this was suggested. */
  stale: boolean;
  /** The folder it makes is there already. */
  exists: boolean;
}

/** A suggestion to go over, as `grove classify list` has it. */
export interface Item {
  id: string;
  /** What was read of the suggestion and of what it changes: a step on anything else is refused. */
  basis: string;
  /** What it is about, or the suggestion itself when it is about nothing. */
  path: string;
  state: "open" | "asked" | "failed";
  /** The classifier made it, so it can be asked again. */
  ours: boolean;
  by: string | null;
  sure: boolean | null;
  title: string;
  why: string;
  about: { path: string; title?: string; inInbox: boolean; gone: boolean; changed: boolean } | null;
  /** Null when it does more or other than a form says. */
  form: Form | null;
  changes: Change[];
  comments: { at: string; text: string }[];
  problem: string | null;
  choices: Choice[];
  /** Of the record it is about, while that is there. */
  revision?: string;
  /** What the person wrote about the capture. */
  note?: string | null;
}

export interface List {
  items: Item[];
  /** How many captures wait for a run. */
  waiting: number;
  /** Who looks at them; null when nobody does. */
  agent: string | null;
  /** Where the files go when they are looked at. */
  destination: Destination;
  last_run: string | null;
}

export interface FieldDecl {
  kind: string;
  description?: string;
  many?: boolean;
  choices?: string[];
}

/** What a place declares for all that is in it. */
interface Declarations {
  types?: Record<string, { description?: string; fields?: Record<string, FieldDecl> }>;
  fields?: Record<string, FieldDecl>;
}

export interface Choices {
  places: { path: string; declares?: Declarations | null }[];
  /** Every record a link may be on. */
  records: string[];
}

/** What to show of a record's file. */
export type Shown =
  | { shown: "folder"; holds: number }
  | { shown: "image" | "thumbnail" | "file"; name: string; size: number; path: string }
  | {
      shown: "text";
      name: string;
      size: number;
      path: string;
      /** A Markdown text's parts, or any other text whole. */
      blocks?: TextPart[];
      text?: string;
      /** Whether the record is a folder, which its text's relative links are read from. */
      folder: boolean;
    };

const ask = <T>(url: string, init?: RequestInit) =>
  askJson<T>(url, "The review can't be reached. Is the classifier still on, and grove serve running?", init);

export const graphsQuery = queryOptions({ queryKey: ["graphs"], queryFn: () => ask<GraphEntry[]>("/api/graphs") });

/** How often the list is read while an answer is awaited, in ms; and once a run has failed, which may stay so. */
const SOON = 3000;
const LATER = 30_000;

export const listQuery = (graph: string) =>
  queryOptions({
    queryKey: ["list", graph],
    queryFn: () => ask<List>(graphBase(graph)),
    refetchInterval: ({ state: { data } }) => {
      const awaits = data?.agent != null && (data.waiting > 0 || data.items.some((item) => item.state === "asked"));
      if (!awaits) return false;
      return data.last_run ? LATER : SOON;
    },
  });

export const choicesQuery = (graph: string) =>
  queryOptions({ queryKey: ["choices", graph], queryFn: () => ask<Choices>(`${graphBase(graph)}/choices`) });

/** The file of the record a suggestion is about, at a revision, so a change is read again. */
export const contentQuery = (graph: string, path: string, revision: string) =>
  queryOptions({
    queryKey: ["content", graph, path, revision],
    queryFn: () => ask<Shown>(`${graphBase(graph)}/content?path=${encodeURIComponent(path)}`),
  });

const post = <T>(graph: string, step: string, body: object) =>
  ask<T>(`${graphBase(graph)}/${step}`, sending("POST", body));

/** What says which suggestion a step is on, as it was read. */
type Read = Pick<Item, "id" | "basis">;

export const settle = (graph: string, step: "accept" | "reject", { id, basis }: Read) =>
  post<null>(graph, step, { id, basis });

/** Has the agent asked again, with what the person says. */
export const comment = (graph: string, { id }: Read, text: string) => post<null>(graph, "comment", { id, text });

/** The suggestion with this form. */
export const correct = (graph: string, { id, basis }: Read, form: Form) =>
  post<Item>(graph, "correct", { id, basis, form });

/** The suggestion with another value for one edit, or without a value, without that edit. */
export const change = (graph: string, { id, basis }: Read, edit: number, value?: string) =>
  post<Item>(graph, "change", { id, basis, edit, value });

/** Puts a file in the inbox, with what the person says about it. */
export const addFile = (graph: string, file: File, note: string) =>
  ask<null>(`${graphBase(graph)}/file`, {
    method: "POST",
    headers: {
      "Content-Type": "application/octet-stream",
      "X-CSRF-Protection": "1",
      "Grove-Name": encodeURIComponent(file.name),
      "Grove-Note": encodeURIComponent(note),
    },
    body: file,
  });

export const addNote = (graph: string, text: string) => post<null>(graph, "note", { text });

/** The image at `path`; with `or`, the one there when `path` finds none. */
export const imageUrl = (graph: string, path: string, or?: string) =>
  `${graphBase(graph)}/image?path=${encodeURIComponent(path)}${or === undefined ? "" : `&or=${encodeURIComponent(or)}`}`;

export const thumbnailUrl = (graph: string, path: string) =>
  `${graphBase(graph)}/thumbnail?path=${encodeURIComponent(path)}`;

/** A text's `block`th `html` block, served to frames only. */
export const frameUrl = (graph: string, path: string, block: number) =>
  `${graphBase(graph)}/frame?path=${encodeURIComponent(path)}&block=${block}`;
