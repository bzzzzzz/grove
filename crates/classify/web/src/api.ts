// The review's API (crates/classify/src/page/serve.rs): the graphs, what there is to go over in one, and the steps.
import { ApiError, askJson } from "@grove/web-shared/http";
import type { TextPart } from "@grove/web-shared/RecordText";
import { queryOptions } from "@tanstack/react-query";

/** A graph the classifier is on for: how it stands, or why that can't be told. */
export interface GraphEntry {
  name: string;
  problem?: string;
  attention?: number;
  line?: string;
  waiting?: number;
  last_run?: string | null;
}

export type Choice = "accept" | "correct" | "back" | "retry";

/** A record to go over, as `grove classify list` has it. */
export interface Item {
  path: string;
  state: "filed" | "unsure" | "failed";
  /** It was in its place already, and only its type and fields are the classifier's. */
  description: boolean;
  /** The name and place it has, or would get. No place when none fits, or there is no answer. */
  name: string;
  place: string | null;
  came_as?: string;
  type?: string;
  fields: Record<string, unknown>;
  why: string;
  choices: Choice[];
  revision: string;
  /** The agent is being asked about it again. */
  asking?: boolean;
  /** Why nothing came of asking it again. */
  refusal?: string;
}

export interface List {
  items: Item[];
  /** Where the captures went that the agent was asked again about. */
  moved: { from: string; to: string }[];
  /** How many captures wait for a run. */
  waiting: number;
  last_run: string | null;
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

const base = (graph: string) => `/api/graphs/${encodeURIComponent(graph)}`;

export const graphsQuery = queryOptions({ queryKey: ["graphs"], queryFn: () => ask<GraphEntry[]>("/api/graphs") });

export const listQuery = (graph: string) =>
  queryOptions({
    queryKey: ["list", graph],
    queryFn: () => ask<List>(base(graph)),
    // The answer to a question comes with the list.
    refetchInterval: ({ state }) => (state.data?.items.some((item) => item.asking) ? 2000 : false),
  });

/** The record's file at a revision, so a change is read again. */
export const contentQuery = (graph: string, { path, revision }: Item) =>
  queryOptions({
    queryKey: ["content", graph, path, revision],
    queryFn: () => ask<Shown>(`${base(graph)}/content?path=${encodeURIComponent(path)}`),
  });

const post = <T>(graph: string, step: string, body: object) =>
  ask<T>(`${base(graph)}/${step}`, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-CSRF-Protection": "1" },
    body: JSON.stringify(body),
  });

/** Does a step to the record as it was listed. The path it has then; asked again, it has the same for now. */
export const take = async (graph: string, step: "accept" | "back" | "retry", { path, revision }: Item) =>
  (await post<{ path: string } | null>(graph, step, { path, revision })) ?? { path };

/** The text a correction starts from. */
export const readDraft = async (graph: string, { path }: Item) =>
  (await ask<{ text: string }>(`${base(graph)}/correct?path=${encodeURIComponent(path)}`)).text;

export const correct = (graph: string, { path, revision }: Item, text: string) =>
  post(graph, "correct", { path, revision, text });

/** The image at `path`; with `or`, the one there when `path` finds none. */
export const imageUrl = (graph: string, path: string, or?: string) =>
  `${base(graph)}/image?path=${encodeURIComponent(path)}${or === undefined ? "" : `&or=${encodeURIComponent(or)}`}`;

export const thumbnailUrl = (graph: string, path: string) =>
  `${base(graph)}/thumbnail?path=${encodeURIComponent(path)}`;

/** A text's `block`th `html` block, served to frames only. */
export const frameUrl = (graph: string, path: string, block: number) =>
  `${base(graph)}/frame?path=${encodeURIComponent(path)}&block=${block}`;

/** Loads the page again when the session has ended: the server then says how to get back in, and Grove.app does it. */
export function leaveIfSignedOut(error: unknown) {
  // In development the app comes from Vite, which has no session, so it would load for ever.
  if (import.meta.env.PROD && error instanceof ApiError && error.status === 401) window.location.reload();
}
