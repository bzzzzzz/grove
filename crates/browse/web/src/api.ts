// The reader's API (crates/browse/src/serve.rs): every graph's name, and a graph's records, children, blobs and
// names, all read through `grove`. A record is `grove get`'s JSON as it is (model-spec.md, RecordView).
import type { FieldDecl } from "@grove/web-shared/FieldInput";
import { ApiError, askJson, encodePath, graphBase, sending } from "@grove/web-shared/http";
import { signInAgain } from "@grove/web-shared/shell";
import type { TextPart } from "@grove/web-shared/RecordText";
import { queryOptions, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";

interface GraphEntry {
  name: string;
  usable: boolean;
  problem?: string | null;
}

interface RecordRef {
  path: string;
  id?: string;
  title: string;
}

interface LinkFrom {
  from: RecordRef;
  field: string;
  note?: string;
}

interface Problem {
  level: "error" | "warning";
  code: string;
  message: string;
  field?: string;
}

interface RecordView {
  name: string;
  path: string;
  /** Changes with the record: a save names the one its text was read at. */
  revision: string;
  title: string;
  aliases?: string[];
  /** The parts an agent wrote that nobody has confirmed, sorted (model-spec.md, Replaces and origin). */
  origin?: { unconfirmed?: string[] };
  /** The declared fields that the record lacks and that read as their default. */
  defaulted?: string[];
  fields: Record<string, unknown>;
  content?: { mediaType: string; extension: string; size: number; hash: string };
  resolved: { name: string; from: string };
  children: RecordRef[];
  inverses: Record<string, LinkFrom[]>;
  problems: Problem[];
}

export interface RecordAnswer {
  /** The graph it was asked of, as an answer stays on screen while the next one loads. Added here. */
  graph: string;
  record: RecordView;
  /** The declarations that hold for the record's fields, by name, as `grove describe` prints them. */
  declared?: Record<string, FieldDecl>;
  /** The names of the fields the record's type declares, in the type's order. */
  typeFields?: string[];
  text?: string;
  /** `markdown`, or `plain` for any other text, shown as code. */
  textKind?: "markdown" | "plain";
  /** A Markdown text's parts, which together are the whole text. */
  blocks?: TextPart[];
  /** Whether the text can be saved back (`saveText`). */
  editable?: boolean;
  /** Whether the record is a folder, which its text's relative links are read from. */
  folder?: boolean;
}

export interface Child {
  path: string;
  title: string;
  hasChildren: boolean;
  mediaType: string | null;
  extension: string | null;
}

/** Whether a record is only a file: it has content, and nothing under it. */
export const isFile = (child: Child) => child.mediaType !== null && !child.hasChildren;

/** A record's title, a file's with its extension. */
export const fullName = (child: Child) =>
  isFile(child) && child.extension ? `${child.title}.${child.extension}` : child.title;

const UNREACHABLE = "The reader can't be reached. Is grove browse serve running?";

const getJson = <T>(url: string) => askJson<T>(url, UNREACHABLE);

/** `?or=<path>`, the path the server tries when the first finds nothing, or nothing. */
const orQuery = (or: string | undefined) => (or === undefined ? "" : `?or=${encodeURIComponent(or)}`);

/** The URL of a record's bytes; with `or`, of the record there when `path` finds none. */
export function blobUrl(graph: string, path: string, or?: string): string {
  return `${graphBase(graph)}/blob/${encodePath(path)}${orQuery(or)}`;
}

/** The address the browser's own viewer shows a record's PDF from. */
export function pdfUrl(graph: string, path: string): string {
  return `${graphBase(graph)}/pdf/${encodePath(path)}`;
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
  /** Whether it is only near in meaning, and doesn't have the words. */
  byMeaning: boolean;
}

interface SearchAnswer {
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

const graphsQuery = queryOptions({
  queryKey: ["graphs"],
  queryFn: () => getJson<GraphEntry[]>("/api/graphs"),
});

/** The record at `path`; with `or`, the record there when `path` finds none. */
export function recordQuery(graph: string, path: string, or?: string) {
  return queryOptions({
    queryKey: ["record", graph, path, or],
    queryFn: async ({ client }) => {
      const answer = await getJson<Omit<RecordAnswer, "graph">>(
        `${graphBase(graph)}/records/${encodePath(path)}${orQuery(or)}`,
      );
      const found = { ...answer, graph };
      // It is shown at its own address, which needn't be asked for again.
      const own = answer.record.path;
      if (own !== path) client.setQueryData(["record", graph, own, undefined], found);
      return found;
    },
  });
}

/** The record's children: those that hold others first, then the files, each in the graph's order. */
export function childrenQuery(graph: string, path: string) {
  return queryOptions({
    queryKey: ["children", graph, path],
    queryFn: async () => {
      const children = await getJson<Child[]>(`${graphBase(graph)}/children/${encodePath(path)}`);
      return children.toSorted((a, b) => Number(isFile(a)) - Number(isFile(b)));
    },
  });
}

/** How many children a record has, and how many records are below it at any depth. */
export interface Count {
  path: string;
  children: number;
  below: number;
}

/** The counts of the record's children. */
export function countsQuery(graph: string, path: string) {
  return queryOptions({
    queryKey: ["counts", graph, path],
    queryFn: () => getJson<Count[]>(`${graphBase(graph)}/counts/${encodePath(path)}`),
  });
}

/** Whether this browser is signed in, which only saving needs. Asked again as the person comes back from signing in. */
export const sessionQuery = queryOptions({
  queryKey: ["session"],
  queryFn: async () => {
    const ask = () => getJson<{ signedIn: boolean }>("/api/session");
    const session = await ask();
    return !session.signedIn && (await signInAgain()) ? ask() : session;
  },
  staleTime: 0,
});

/** Replaces a record's text, unless the record has changed since `revision`: then an `ApiError` with the code
 * `conflict`. Its new revision. */
export async function saveText(graph: string, path: string, text: string, revision: string): Promise<string> {
  const saved = await askJson<{ revision: string }>(
    `${graphBase(graph)}/text/${encodePath(path)}`,
    UNREACHABLE,
    sending("PUT", { text, revision }),
  );
  return saved.revision;
}

/** Sets one field of a record, or with `null` takes it out, unless the record has changed since `revision`, as
 * `saveText` does. */
export async function saveField(graph: string, path: string, field: string, value: unknown, revision: string) {
  await askJson(
    `${graphBase(graph)}/fields/${encodePath(path)}`,
    UNREACHABLE,
    sending("PUT", { field, value, revision }),
  );
}

export interface Unconfirmed {
  path: string;
  title: string;
  parts: string[];
}

/** The records with a part that an agent wrote and nobody has confirmed. */
export function unconfirmedQuery(graph: string) {
  return queryOptions({
    queryKey: ["unconfirmed", graph],
    queryFn: () => getJson<Unconfirmed[]>(`${graphBase(graph)}/unconfirmed`),
  });
}

/** Confirms one part of a record that an agent wrote, or without `part` every one, unless the record has changed since
 * `revision`, as `saveText` does. */
export async function confirmPart(graph: string, path: string, part: string | undefined, revision: string) {
  await askJson(`${graphBase(graph)}/confirmed/${encodePath(path)}`, UNREACHABLE, sending("PUT", { part, revision }));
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

/** Asks again for what is on screen when the graph changes. Only while the page is seen: a browser opens few connections
 * to one server, and a page that comes back into view asks again anyway. */
export function useChanges(graph: string) {
  const client = useQueryClient();
  useEffect(() => {
    let source: EventSource | undefined;
    const follow = () => {
      if (document.visibilityState === "visible") {
        if (source) return;
        source = new EventSource(`${graphBase(graph)}/changes`);
        source.onmessage = () => void client.invalidateQueries({ predicate: (query) => query.queryKey[1] === graph });
      } else {
        source?.close();
        source = undefined;
      }
    };
    follow();
    document.addEventListener("visibilitychange", follow);
    return () => {
      document.removeEventListener("visibilitychange", follow);
      source?.close();
    };
  }, [client, graph]);
}
