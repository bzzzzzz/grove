import { type QueryClient, useMutation, useQueryClient } from "@tanstack/react-query";
import { api, ApiProblem, unwrap, type HeapRef } from "../client";
import type { Item, SendToAgentRequest } from "../schema";
import { agentHeapsKey, itemKey, dropStuckRow, refreshLists, writeListedItem } from "./keys";

/**
 * Sends the item, of `heap`, to an agent. The answer is the whole item, with its turn, and replaces the cached one and
 * the lists' copies; sending needs no version, as a turn is its own row. A send refused because the
 * item was sent already fetches it again.
 */
export function useSendToAgent() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async ({ heap, item, body }: { heap: HeapRef; item: Item; body: SendToAgentRequest }) =>
      unwrap(
        await api.POST("/api/v1/teams/{team}/heaps/{heap}/items/{item}/turn", {
          params: { path: { ...heap, item: item.key } },
          body,
        }),
      ),
    onSuccess: (saved, { heap }) => writeListedItem(queryClient, heap, saved),
    onError: (error, { heap, item }) => {
      // Another send got there first: the item shows it.
      if (error instanceof ApiProblem && error.code === "turn_open") {
        void queryClient.invalidateQueries({ queryKey: itemKey(heap, item.key) });
      }
    },
    // Not returned: the mutation is done once the server has the turn, and the lists catch up after. The lists say
    // which items an agent has, and a turn moves an item's allowed actions.
    onSettled: (_saved, _error, { body }) => {
      refreshLists(queryClient);
      // A send that adds the heap changes the agent's heaps.
      if (body.accept_heap) void queryClient.invalidateQueries({ queryKey: agentHeapsKey });
    },
  });
}

/** Writes the item a stuck turn was settled on, and takes its row out of Waiting for me. */
async function writeSettledItem(queryClient: QueryClient, heap: HeapRef, saved: Item) {
  await writeListedItem(queryClient, heap, saved);
  dropStuckRow(queryClient, saved.id);
}

/**
 * Takes the item back from the agent. Taking back what no agent has is not an error: the item comes back as it is. A
 * stuck item's row leaves Waiting for me at once; the refetch below confirms it, and the questions the agent asked.
 */
export function useTakeBack(heap: HeapRef) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async (item: Pick<Item, "key">) =>
      unwrap(
        await api.DELETE("/api/v1/teams/{team}/heaps/{heap}/items/{item}/turn", {
          params: { path: { ...heap, item: item.key } },
        }),
      ),
    onSuccess: (saved) => writeSettledItem(queryClient, heap, saved),
    onSettled: () => {
      refreshLists(queryClient);
    },
  });
}

/**
 * Lets the agents try again at an item whose turn is stuck. The answer is the whole item, which replaces the cached one,
 * and its row leaves Waiting for me at once. A retry of a turn that is no longer stuck (someone took it back or retried
 * it first) fetches the item and the lists again.
 */
export function useRetryTurn(heap: HeapRef) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async (item: Pick<Item, "key">) =>
      unwrap(
        await api.POST("/api/v1/teams/{team}/heaps/{heap}/items/{item}/turn/retry", {
          params: { path: { ...heap, item: item.key } },
        }),
      ),
    onSuccess: (saved) => writeSettledItem(queryClient, heap, saved),
    onError: (_error, item) => {
      void queryClient.invalidateQueries({ queryKey: itemKey(heap, item.key) });
    },
    onSettled: () => {
      refreshLists(queryClient);
    },
  });
}

/**
 * Sends back the work an agent brought to a stable state short of done, with a line saying what is wrong. The answer is
 * the whole item, with its new turn, which replaces the cached one and the lists' copies. Nothing left to send back
 * (the item was sent on first) fetches the item again.
 */
export function useRedoTurn(heap: HeapRef) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async ({ item, line }: { item: Pick<Item, "key">; line: string }) =>
      unwrap(
        await api.POST("/api/v1/teams/{team}/heaps/{heap}/items/{item}/turn/redo", {
          params: { path: { ...heap, item: item.key } },
          body: { line },
        }),
      ),
    onSuccess: (saved) => writeListedItem(queryClient, heap, saved),
    // Returned, so the caller's error handler runs once the item has been fetched again.
    onError: (error, { item }) => {
      if (error instanceof ApiProblem && error.code === "nothing_to_redo") {
        return queryClient.invalidateQueries({ queryKey: itemKey(heap, item.key) });
      }
    },
    onSettled: () => {
      refreshLists(queryClient);
    },
  });
}
