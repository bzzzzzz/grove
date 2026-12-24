import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, ensureOk, unwrap } from "../client";
import type { PersonalToken, PersonalTokenExpiry, PersonalTokenList } from "../schema";
import { apiKey } from "./keys";

const personalTokensKey = apiKey("/api/v1/me/personal-tokens");

/**
 * The signed-in user's live personal tokens, newest first, and the expiries they may pick for a new one. Only the
 * personal tokens section asks.
 */
export function usePersonalTokens() {
  return useQuery({
    queryKey: personalTokensKey,
    queryFn: async () => unwrap(await api.GET("/api/v1/me/personal-tokens")),
    staleTime: 30_000,
  });
}

/**
 * Makes a personal token. The answer holds the secret, which is shown once: it is kept in the caller's state and the
 * mutation is dropped as soon as nothing watches it (`gcTime: 0`), so it isn't kept in the cache. The list is read
 * again for the new row.
 */
export function useMakePersonalToken() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async (body: { name: string; expires_in: PersonalTokenExpiry }) =>
      unwrap(await api.POST("/api/v1/me/personal-tokens", { body })),
    gcTime: 0,
    onSuccess: () => queryClient.invalidateQueries({ queryKey: personalTokensKey }),
  });
}

/** Revokes a personal token on the server. Revoking one that's gone already succeeds, so it's fine to repeat. */
export function useRevokePersonalToken() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async (token: PersonalToken) =>
      ensureOk(await api.DELETE("/api/v1/me/personal-tokens/{id}", { params: { path: { id: token.id } } })),
    onSuccess: (_, token) =>
      queryClient.setQueryData<PersonalTokenList>(
        personalTokensKey,
        (list) => list && { ...list, tokens: list.tokens.filter((other) => other.id !== token.id) },
      ),
    // A 404 means the list is out of date, so it is read again either way.
    onSettled: () => queryClient.invalidateQueries({ queryKey: personalTokensKey }),
  });
}
