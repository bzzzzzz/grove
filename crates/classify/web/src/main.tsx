import { retryUnreachable } from "@grove/web-shared/http";
import { mount } from "@grove/web-shared/mount";
import { joinShell } from "@grove/web-shared/shell";
import { focusManager, QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";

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

const queryClient = new QueryClient({ defaultOptions: { queries: { retry: retryUnreachable } } });

joinShell();

const router = createAppRouter();

followThemeAcrossTabs();

mount(
  <QueryClientProvider client={queryClient}>
    <RouterProvider router={router} />
  </QueryClientProvider>,
);
