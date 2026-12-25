import { joinShell } from "@grove/web-shared/shell";
import { MutationCache, QueryCache, QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, type NavigateOptions, type ToOptions } from "@tanstack/react-router";
import { MotionConfig } from "motion/react";
import { StrictMode } from "react";
import { RouterProvider as AriaRouterProvider } from "react-aria-components";
import { createRoot } from "react-dom/client";

import { ApiProblem, isUnauthenticated } from "./api/client";
import { historyKeys, removeUserQueries } from "./api/queries/keys";
import { followThemeAcrossTabs } from "./components/theme";
import { createAppRouter, isSignedOutPath } from "./routes";
import "./index.css";

/**
 * Sends a user whose session has ended to the signed-out page, as the guard (`appRoute`) does. It replaces the page, so
 * Back doesn't return to it signed out. The user's cache goes first, so neither Back nor a sign-in from another tab
 * lets the guard pass on the last user's `me`, or shows their rows.
 */
function onUnauthenticated(error: Error) {
  if (!isUnauthenticated(error)) return;
  const { location } = router.state;
  removeUserQueries(queryClient);
  if (isSignedOutPath(router, location.pathname)) return;
  void router.navigate({ to: "/signed-out", replace: true });
}

const queryClient = new QueryClient({
  // Every write records an audit entry, so any open history is out of date after one, even a failed one that the
  // server may have applied. Not awaited: a returned promise would hold every mutation until the histories reload.
  mutationCache: new MutationCache({
    onError: onUnauthenticated,
    onSettled: () => {
      for (const queryKey of historyKeys) {
        void queryClient.invalidateQueries({ queryKey });
      }
    },
  }),
  queryCache: new QueryCache({ onError: onUnauthenticated }),
  defaultOptions: {
    queries: {
      // Client errors won't fix themselves; retry only server and network failures (status 0).
      retry: (failures, error) =>
        (!(error instanceof ApiProblem) || error.status >= 500 || error.status === 0) && failures < 2,
      refetchOnWindowFocus: true,
    },
    // An edit while offline fails at once, with the `offline` problem, rather than waiting for the connection.
    mutations: { networkMode: "always" },
  },
});

joinShell();

const router = createAppRouter(queryClient);

// A React Aria link's `href` is a typed route, as a TanStack `<Link>`'s is, so a renamed route or param fails the
// type check rather than shipping a broken link.
declare module "react-aria-components" {
  interface RouterConfig {
    href: ToOptions;
    routerOptions: Omit<NavigateOptions, keyof ToOptions>;
  }
}

followThemeAcrossTabs();

const root = document.getElementById("root");
if (root) {
  createRoot(root).render(
    <StrictMode>
      <QueryClientProvider client={queryClient}>
        <MotionConfig reducedMotion="user">
          {/* Links in React Aria components (heap rows) navigate through the router, under its base path. */}
          <AriaRouterProvider
            navigate={(to, options) => void router.navigate({ ...to, ...options })}
            // React Aria asks for an href for every item, with "" where it has none; only links need building.
            useHref={(to) => (to ? router.buildLocation(to).href : "")}
          >
            <RouterProvider router={router} />
          </AriaRouterProvider>
        </MotionConfig>
      </QueryClientProvider>
    </StrictMode>,
  );
}
