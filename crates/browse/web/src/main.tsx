import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";

import { retryUnreachable } from "@grove/web-shared/http";
import { mount } from "@grove/web-shared/mount";
import { joinShell } from "@grove/web-shared/shell";
import { createAppRouter } from "./routes";
import { followThemeAcrossTabs } from "./theme";
import "./index.css";

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      retry: retryUnreachable,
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

mount(
  <QueryClientProvider client={queryClient}>
    <RouterProvider router={router} />
  </QueryClientProvider>,
);
