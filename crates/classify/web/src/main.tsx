import { ApiError } from "@grove/web-shared/http";
import { joinShell } from "@grove/web-shared/shell";
import { focusManager, QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { createAppRouter } from "./routes";
import { followThemeAcrossTabs } from "./theme";
import "./index.css";

// Also when the window comes to the front without having been hidden, as beside a terminal.
focusManager.setEventListener((onFocus) => {
  const focused = () => onFocus();
  window.addEventListener("focus", focused);
  document.addEventListener("visibilitychange", focused);
  return () => {
    window.removeEventListener("focus", focused);
    document.removeEventListener("visibilitychange", focused);
  };
});

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      // What the server refused it refuses again; only one that can't be reached might come back.
      retry: (failures, error) => (!(error instanceof ApiError) || error.status === 0) && failures < 2,
    },
  },
});

joinShell();

const router = createAppRouter();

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
