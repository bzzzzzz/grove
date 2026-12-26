import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, ensureOk, unwrap } from "../client";
import type { Agents, PersonalTokenExpiry } from "../schema";
import { agentsKey, apiKey } from "./keys";

/**
 * The worker that shows `code`, before it is let in. Asked again on each visit: a code lasts ten minutes, and what the
 * page says about the worker has to be so now.
 */
export const useWaitingWorker = (code: string) =>
  useQuery({
    queryKey: apiKey("/api/v1/workers/waiting/{code}", { path: { code } }),
    queryFn: async () => unwrap(await api.GET("/api/v1/workers/waiting/{code}", { params: { path: { code } } })),
    enabled: code !== "",
    gcTime: 0,
  });

/** Lets in the worker that shows `code`, which makes the agent of its name when there is none. */
export function useLetWorkerIn() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async (code: string) =>
      ensureOk(await api.POST("/api/v1/workers/waiting/{code}/let-in", { params: { path: { code } } })),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: agentsKey }),
  });
}

/** How long a token for a worker's environment may last. */
export const useWorkerTokenExpiries = () =>
  useQuery({
    queryKey: apiKey("/api/v1/me/worker-tokens"),
    queryFn: async () => unwrap(await api.GET("/api/v1/me/worker-tokens")),
    staleTime: Infinity,
  });

/** Makes a token for a worker's environment. The answer holds the secret, so it isn't kept in the cache (`gcTime: 0`). */
export function useMakeWorkerToken() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async (body: { name: string; expires_in: PersonalTokenExpiry }) =>
      unwrap(await api.POST("/api/v1/me/worker-tokens", { body })),
    gcTime: 0,
    onSuccess: () => queryClient.invalidateQueries({ queryKey: agentsKey }),
  });
}

/** Signs out the worker that is let in under the agent's name. The agent and its heaps stay. */
export function useSignWorkerOut() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async (agent: string) =>
      ensureOk(await api.DELETE("/api/v1/me/agents/{agent}/worker", { params: { path: { agent } } })),
    onSuccess: (_, agent) =>
      queryClient.setQueryData<Agents>(
        agentsKey,
        (cached) =>
          cached && {
            agents: cached.agents.map((each) => (each.name === agent ? { ...each, worker: null } : each)),
          },
      ),
    onSettled: () => queryClient.invalidateQueries({ queryKey: agentsKey }),
  });
}
