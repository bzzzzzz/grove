// The reader's API (crates/browse/src/serve.rs): every graph's name, and a graph's records, children, blobs and
// names, all read through `grove`. A record is `grove get`'s JSON as it is (model-spec.md, RecordView).
import { ApiError, askJson, encodePath } from "@grove/web-shared/http";
import type { TextPart } from "@grove/web-shared/RecordText";
import { queryOptions, useQuery } from "@tanstack/react-query";

export interface GraphEntry {
  name: string;
  usable: boolean;
  problem?: string | null;
}

export interface RecordRef {
  path: string;
  id?: string;
  title: string;
}

export interface LinkFrom {
  from: RecordRef;
  field: string;
  note?: string;
}

export interface Problem {
  level: "error" | "warning";
  code: string;
  message: string;
  field?: string;
}

export interface RecordView {
  name: string;
  path: string;
  title: string;
  aliases?: string[];
  fields: Record<string, unknown>;
  content?: { mediaType: string; extension: string; size: number; hash: string };
  resolved: { name: string; from: string };
  children: RecordRef[];
  inverses: Record<string, LinkFrom[]>;
  problems: Problem[];
}

export interface RecordAnswer {
  record: RecordView;
  text?: string;
  /** `markdown`, or `plain` for any other text, shown as code. */
  textKind?: "markdown" | "plain";
  /** A Markdown text's parts, which together are the whole text. */
  blocks?: TextPart[];
  /** Whether the record is a folder, which its text's relative links are read from. */
  folder?: boolean;
}

export interface Child {
  path: string;
  title: string;
  hasChildren: boolean;
  mediaType: string | null;
}

const getJson = <T>(url: string) => askJson<T>(url, "The reader can't be reached. Is grove browse serve running?");

const graphBase = (graph: string) => `/api/graphs/${encodeURIComponent(graph)}`;

/** `?or=<path>`, the path the server tries when the first finds nothing, or nothing. */
const orQuery = (or: string | undefined) => (or === undefined ? "" : `?or=${encodeURIComponent(or)}`);

/** The URL of a record's bytes; with `or`, of the record there when `path` finds none. */
export function blobUrl(graph: string, path: string, or?: string): string {
  return `${graphBase(graph)}/blob/${encodePath(path)}${orQuery(or)}`;
}

/** The URL of the bytes of the one record named `name`, as an embed by name finds it. */
export function namedBlobUrl(graph: string, name: string): string {
  return `${graphBase(graph)}/named-blob?name=${encodeURIComponent(name)}`;
}

/** The address of a record's `n`th `html` block, served to frames only. */
export function frameUrl(graph: string, path: string, block: number): string {
  return `${graphBase(graph)}/frames/${encodePath(path)}?block=${block}`;
}

export interface Found {
  path: string;
  title: string;
  type: string;
}

export interface SearchAnswer {
  records: Found[];
  /** More were found than the server sends. */
  truncated: boolean;
}

/** The records where every word of `words` appears, best first, as `grove search` finds them. */
export function searchQuery(graph: string, words: string) {
  return queryOptions({
    queryKey: ["search", graph, words],
    queryFn: () => getJson<SearchAnswer>(`${graphBase(graph)}/search?q=${encodeURIComponent(words)}`),
    // A search answers what was typed; it isn't asked again on focus.
    refetchOnWindowFocus: false,
  });
}

export const graphsQuery = queryOptions({
  queryKey: ["graphs"],
  queryFn: () => getJson<GraphEntry[]>("/api/graphs"),
});

/** The record at `path`; with `or`, the record there when `path` finds none. */
export function recordQuery(graph: string, path: string, or?: string) {
  return queryOptions({
    queryKey: ["record", graph, path, or],
    queryFn: () => getJson<RecordAnswer>(`${graphBase(graph)}/records/${encodePath(path)}${orQuery(or)}`),
  });
}

export function childrenQuery(graph: string, path: string) {
  return queryOptions({
    queryKey: ["children", graph, path],
    queryFn: () => getJson<Child[]>(`${graphBase(graph)}/children/${encodePath(path)}`),
  });
}

/** The path of the one record a name finds, as a wikilink finds it; `null` when none or several do. */
export function resolveQuery(graph: string, name: string) {
  return queryOptions({
    queryKey: ["resolve", graph, name],
    queryFn: async () => {
      try {
        const found = await getJson<{ path: string }>(`${graphBase(graph)}/resolve?name=${encodeURIComponent(name)}`);
        return found.path;
      } catch (error) {
        if (error instanceof ApiError && (error.status === 404 || error.status === 409)) return null;
        throw error;
      }
    },
  });
}

export const useGraphs = () => useQuery(graphsQuery);
