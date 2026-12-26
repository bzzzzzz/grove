import { useInfiniteQuery } from "@tanstack/react-query";
import { api, unwrap, type HeapRef } from "../client";
import { byCursor, apiKey, heapPath } from "./keys";

/** Whose history to read: a heap's or a team's, or one entity's within it. */
export type AuditScope = { heap: HeapRef } | { team: string };

/**
 * A page-by-page history, newest first. Every write is audited, so `main.tsx` invalidates these after any mutation (`historyKeys`).
 */
export function useAuditLog(scope: AuditScope, entityId?: string) {
  const query = { entity_id: entityId };
  return useInfiniteQuery({
    queryKey:
      "heap" in scope
        ? apiKey("/api/v1/teams/{team}/heaps/{heap}/audit", { path: heapPath(scope.heap), query })
        : apiKey("/api/v1/teams/{team}/audit", { path: { team: scope.team }, query }),
    ...byCursor,
    queryFn: async ({ pageParam }) => {
      const page = { ...query, cursor: pageParam };
      const result =
        "heap" in scope
          ? await api.GET("/api/v1/teams/{team}/heaps/{heap}/audit", { params: { path: scope.heap, query: page } })
          : await api.GET("/api/v1/teams/{team}/audit", { params: { path: { team: scope.team }, query: page } });
      return unwrap(result);
    },
  });
}

/**
 * What happened in all the person's heaps, or in `team`'s, newest first, a page at a time, each entry with its heap.
 * One of `historyKeys`.
 */
export function useAcrossAuditLog(team: string | undefined) {
  const query = team === undefined ? {} : { team };
  return useInfiniteQuery({
    queryKey: apiKey("/api/v1/me/audit", { query }),
    ...byCursor,
    queryFn: async ({ pageParam }) =>
      unwrap(await api.GET("/api/v1/me/audit", { params: { query: { ...query, cursor: pageParam } } })),
  });
}

/**
 * The signed-in user's account history (their heap priority, default heap and item opening changes), newest first, a page at a
 * time. It is one of `historyKeys`, which `main.tsx` refreshes after any mutation. It loads once mounted, which the History
 * disclosure does only when it is opened.
 */
export function useAccountHistory() {
  return useInfiniteQuery({
    queryKey: apiKey("/api/v1/me/history"),
    ...byCursor,
    queryFn: async ({ pageParam }) =>
      unwrap(await api.GET("/api/v1/me/history", { params: { query: { cursor: pageParam } } })),
  });
}
