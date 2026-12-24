import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { ApiError } from "@grove/web-shared/http";
import { createAppRouter } from "./routes";
import "./index.css";

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      // A record that isn't there won't come by asking again; only a reader that can't be reached might.
      retry: (failures, error) => (!(error instanceof ApiError) || error.status === 0) && failures < 2,
      // Records are read live from the graph; a page shows them as they were when it was loaded, and again on focus.
      refetchOnWindowFocus: true,
    },
  },
});

const router = createAppRouter();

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
