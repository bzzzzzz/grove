// The reader's addresses: `/` goes to the first graph that can be used, and `/g/<graph>/<path>` is a record, so a
// record's address can be bookmarked.
import { createRootRoute, createRoute, createRouter, Navigate, Outlet } from "@tanstack/react-router";

import { useGraphs } from "./api";
import { Shell } from "./components/Shell";
import { Centred, ErrorText } from "@grove/web-shared/states";

const rootRoute = createRootRoute({ component: Outlet });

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
  return <Shell graph={graph} path={_splat ?? ""} or={or} />;
}

export const recordRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/g/$graph/$",
  // `or`: where a link in text names its record from the root, tried when the path finds nothing (links.ts, readPath).
  validateSearch: (search: Record<string, unknown>): { or?: string } =>
    typeof search.or === "string" ? { or: search.or } : {},
  component: RecordRoute,
});

function NotFound() {
  return <Centred>There is no such page. Go to the first graph from the start page.</Centred>;
}

const routeTree = rootRoute.addChildren([homeRoute, recordRoute]);

export function createAppRouter() {
  return createRouter({ routeTree, defaultNotFoundComponent: NotFound, scrollRestoration: true });
}

declare module "@tanstack/react-router" {
  interface Register {
    router: ReturnType<typeof createAppRouter>;
  }
}
