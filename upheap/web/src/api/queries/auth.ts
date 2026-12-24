import { useMutation, useQueryClient } from "@tanstack/react-query";
import { api, ensureOk } from "../client";
import { removeUserQueries } from "./keys";

/** Ends the session. The user's cache goes with it. */
export function useSignOut() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async () => ensureOk(await api.POST("/api/v1/auth/logout")),
    // The mutations go too: their variables may hold what the user typed.
    onSuccess: () => {
      removeUserQueries(queryClient);
      queryClient.getMutationCache().clear();
    },
  });
}
