// The review's addresses: `/` lists the graphs, `/g/<graph>` goes over one, and `/g/<graph>/<path>` opens it at a
// record, where a notice leads.
import { Centred } from "@grove/web-shared/ui/states";
import { createRootRoute, createRoute, createRouter, Outlet } from "@tanstack/react-router";

import { Graphs } from "./components/Graphs";
import { Review } from "./components/Review";

const rootRoute = createRootRoute({ component: Outlet });

const homeRoute = createRoute({ getParentRoute: () => rootRoute, path: "/", component: Graphs });

function ReviewRoute() {
  const { graph, _splat } = reviewRoute.useParams();
  return <Review key={graph} graph={graph} at={_splat ?? ""} />;
}

const reviewRoute = createRoute({ getParentRoute: () => rootRoute, path: "/g/$graph/$", component: ReviewRoute });

function NotFound() {
  return <Centred>There is no such page.</Centred>;
}

const routeTree = rootRoute.addChildren([homeRoute, reviewRoute]);

export function createAppRouter() {
  return createRouter({ routeTree, defaultNotFoundComponent: NotFound });
}

declare module "@tanstack/react-router" {
  interface Register {
    router: ReturnType<typeof createAppRouter>;
  }
}
