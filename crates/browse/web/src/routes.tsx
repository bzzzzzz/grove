// The reader's addresses: `/` goes to the first graph that can be used, `/g/<graph>/<path>` is a record, so a record's
// address can be bookmarked, and `/confirm/<graph>` lists what an agent wrote there and nobody has confirmed.
import type { QueryClient } from "@tanstack/react-query";
import { createRootRouteWithContext, createRoute, createRouter, Navigate, Outlet } from "@tanstack/react-router";

import { childrenQuery, recordQuery, unconfirmedQuery, useGraphs } from "./api";
import { RecordPage } from "./components/RecordPage";
import { Shell } from "./components/Shell";
import { ToConfirm } from "./components/ToConfirm";
import { Centred, ErrorText } from "@grove/web-shared/ui/states";

const rootRoute = createRootRouteWithContext<{ queryClient: QueryClient }>()({ component: Outlet });

function Home() {
  const graphs = useGraphs();
  if (graphs.isPending) return <Centred>Loading…</Centred>;
  if (graphs.isError) return <ErrorText error={graphs.error} />;
  const first = graphs.data.find((graph) => graph.usable);
  if (!first) {
    return (
      <Centred>
        No graph can be read. Name your graphs in <code className="font-mono">~/.config/typed-graph/config.toml</code>.
      </Centred>
    );
  }
  return <Navigate to="/g/$graph/$" params={{ graph: first.name, _splat: "" }} replace />;
}

const homeRoute = createRoute({ getParentRoute: () => rootRoute, path: "/", component: Home });

function RecordRoute() {
  const { graph, _splat } = recordRoute.useParams();
  const { or } = recordRoute.useSearch();
  const path = _splat ?? "";
  return (
    <Shell graph={graph} path={path}>
      <RecordPage graph={graph} path={path} or={or} />
    </Shell>
  );
}

const recordRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/g/$graph/$",
  // `or`: where a link in text names its record from the root, tried when the path finds nothing (links.ts, readPath).
  validateSearch: (search: Record<string, unknown>): { or?: string } =>
    typeof search.or === "string" ? { or: search.or } : {},
  // Starts to load the record as the pointer comes over a link to it. Not waited for: the page says how it stands.
  loaderDeps: ({ search }) => ({ or: search.or }),
  loader: ({ context, params, deps }) => {
    void context.queryClient.prefetchQuery(recordQuery(params.graph, params._splat ?? "", deps.or));
    void context.queryClient.prefetchQuery(childrenQuery(params.graph, params._splat ?? ""));
  },
  component: RecordRoute,
});

function ConfirmRoute() {
  const { graph } = confirmRoute.useParams();
  return (
    <Shell graph={graph}>
      <ToConfirm graph={graph} />
    </Shell>
  );
}

const confirmRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/confirm/$graph",
  loader: ({ context, params }) => void context.queryClient.prefetchQuery(unconfirmedQuery(params.graph)),
  component: ConfirmRoute,
});

function NotFound() {
  return <Centred>There is no such page. Go to the first graph from the start page.</Centred>;
}

const routeTree = rootRoute.addChildren([homeRoute, recordRoute, confirmRoute]);

export function createAppRouter(queryClient: QueryClient) {
  return createRouter({
    routeTree,
    context: { queryClient },
    defaultNotFoundComponent: NotFound,
    defaultPreload: "intent",
    // The queries know how fresh each record is.
    defaultPreloadStaleTime: 0,
    scrollRestoration: true,
  });
}

declare module "@tanstack/react-router" {
  interface Register {
    router: ReturnType<typeof createAppRouter>;
  }
}
