import { useMutation, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { api, ensureOk, heapOf, ifMatch, unwrap, type HeapRef } from "../client";
import type { HeapLink, HeapSuggestion } from "../schema";
import { heapKey, heapRecordKeys, waitingKey } from "./keys";
import { useWaiting } from "./me";

const pathOf = (suggestion: HeapSuggestion) => ({ path: { ...heapOf(suggestion), suggestion: suggestion.id } });

/** What waits, and the heap it is about. Waited for, so the answered suggestion is gone once the write is over. */
const invalidate = (queryClient: QueryClient, suggestion: HeapSuggestion) =>
  Promise.all(
    [waitingKey, ...heapRecordKeys(heapOf(suggestion))].map((queryKey) => queryClient.invalidateQueries({ queryKey })),
  );

/** The changes agents suggest to this heap, from what waits for the person. */
export const useHeapSuggestions = (heap: HeapRef): HeapSuggestion[] =>
  useWaiting().data?.suggestions.filter(
    (suggestion) => suggestion.heap.team_slug === heap.team && suggestion.heap.slug === heap.heap,
  ) ?? [];

/** What the heap becomes when the person changed what was suggested, and the heap's version that they saw. */
export type EditedSuggestion = { version: number; context: string | null; links: HeapLink[] };

/** Makes the heap what the suggestion says, or what the person made of it. */
export function useAcceptSuggestion() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async ({ suggestion, edited }: { suggestion: HeapSuggestion; edited?: EditedSuggestion }) =>
      unwrap(
        await api.POST("/api/v1/teams/{team}/heaps/{heap}/suggestions/{suggestion}/accept", {
          params: { ...pathOf(suggestion), header: edited && ifMatch(edited.version) },
          body: edited ? { edited: { context: edited.context, links: edited.links } } : {},
        }),
      ),
    onSuccess: (saved, { suggestion }) => queryClient.setQueryData(heapKey(heapOf(suggestion)), saved),
    onSettled: (_saved, _error, { suggestion }) => invalidate(queryClient, suggestion),
  });
}

/** Turns the suggestion down. `because` is what later runs are told. */
export function useDismissSuggestion() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async ({ suggestion, because }: { suggestion: HeapSuggestion; because: string }) =>
      ensureOk(
        await api.POST("/api/v1/teams/{team}/heaps/{heap}/suggestions/{suggestion}/dismiss", {
          params: pathOf(suggestion),
          body: { because },
        }),
      ),
    onSettled: (_answer, _error, { suggestion }) => invalidate(queryClient, suggestion),
  });
}
