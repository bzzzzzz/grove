import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { api, unwrap } from "../client";
import type { Team } from "../schema";
import { teamKey, invalidateMe, invalidateTeam } from "./keys";

/** The team whose slug is `team`. */
export function useTeam(team: string) {
  return useQuery({
    queryKey: teamKey(team),
    queryFn: async () => unwrap(await api.GET("/api/v1/teams/{team}", { params: { path: { team } } })),
  });
}

/** Starts a team. Without a `slug`, the server makes one from the name. */
export function useCreateTeam() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async (body: { name: string; slug?: string }) => unwrap(await api.POST("/api/v1/teams", { body })),
    onSuccess: (team) => queryClient.setQueryData(teamKey(team.slug), team),
    onSettled: () => invalidateMe(queryClient),
  });
}

/**
 * Renames the team or gives it a new slug. A new slug is a new path, so the app moves there before the old one is
 * refetched into a "not found".
 */
export function useUpdateTeam() {
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  return useMutation({
    mutationFn: async ({ team, patch }: { team: Team; patch: { name?: string; slug?: string } }) =>
      unwrap(
        await api.PATCH("/api/v1/teams/{team}", {
          params: { path: { team: team.slug }, header: { "If-Match": `"${team.version}"` } },
          body: patch,
        }),
      ),
    onSuccess: async (saved, { team }) => {
      queryClient.setQueryData(teamKey(saved.slug), saved);
      if (saved.slug !== team.slug) {
        await navigate({ to: "/teams/$team", params: { team: saved.slug }, replace: true });
      }
    },
    onSettled: (saved, _error, { team }) => invalidateTeam(queryClient, saved?.slug ?? team.slug),
  });
}
