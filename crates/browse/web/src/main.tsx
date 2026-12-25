import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { ApiError } from "@grove/web-shared/http";
import { joinShell } from "@grove/web-shared/shell";
import { createAppRouter } from "./routes";
import { followThemeAcrossTabs } from "./theme";
import "./index.css";

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      // A record that isn't there won't come by asking again; only a reader that can't be reached might.
      retry: (failures, error) => (!(error instanceof ApiError) || error.status === 0) && failures < 2,
      // Records are read live from the graph: asked for again when it changes (useChanges), and on focus.
      refetchOnWindowFocus: true,
      // What was loaded as the pointer came over a link isn't loaded again by the click.
      staleTime: 2_000,
    },
  },
});

joinShell();

const router = createAppRouter(queryClient);

followThemeAcrossTabs();

const root = document.getElementById("root");
if (root) {
  createRoot(root).render(
    <StrictMode>
      <QueryClientProvider client={queryClient}>
        <RouterProvider router={router} />
      </QueryClientProvider>
    </StrictMode>,
  );
}
