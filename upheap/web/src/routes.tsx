// The URL is the state: the heap and the page live in the route, so links and reloads work. Paths name teams, heaps
// and items by their handles (architecture.md, Handles), and `/h/…` short links expand to them.
import { Centred } from "@grove/web-shared/ui/states";
import type { QueryClient } from "@tanstack/react-query";
import {
  type AnyRouteMatch,
  type AnyRouter,
  createRootRouteWithContext,
  createRoute,
  createRouter,
  Link,
  Outlet,
  redirect,
  useLocation,
  useParams,
  useRouter,
  useSearch,
} from "@tanstack/react-router";

import { PageError } from "./components/ErrorText";
import { api, isNotFound, isUnauthenticated } from "./api/client";
import { useHeap } from "./api/queries/heaps";
import { meQuery } from "./api/queries/me";
import { parseAcrossSearch, parseListSearch, type ListSearch } from "./components/listView";
import { HeapNotFound, NotFound } from "./components/NotFound";
import { AllItemsPage } from "./pages/AllItemsPage";
import { AccountPage } from "./pages/AccountPage";
import { AllActivityPage, HeapActivityPage, TeamActivityPage } from "./pages/ActivityPage";
import { AppLayout } from "./pages/AppLayout";
import { AgentsPage } from "./pages/AgentsPage";
import { AllClosedPage, ClosedPage } from "./pages/ClosedPage";
import { DocumentPage } from "./pages/DocumentPage";
import { HtmlBlockPage } from "./pages/HtmlBlockPage";
import { htmlBlockAddress } from "./components/htmlBlocks";
import { HeapPage } from "./pages/HeapPage";
import { HeapContextSettings, HeapGeneralSettings, HeapSettingsLayout } from "./pages/HeapSettingsPage";
import { HeapRankingSettings } from "./pages/RankingPage";
import { LetInWorkerPage } from "./pages/LetInWorkerPage";
import { SignedOutPage } from "./pages/SignedOut";
import { TagsPage } from "./pages/TagsPage";
import { TeamPage } from "./pages/TeamPage";
import { TeamsPage } from "./pages/TeamsPage";
import { WaitingPage } from "./pages/WaitingPage";

const linkClass = "text-sky-700 hover:underline dark:text-sky-400";

/** What route options need of the router, which they can't reach: the router's own matching of a path. */
type RouteMatcher = { matchRoutes: (pathname: string, search: object) => AnyRouteMatch[] };

const rootRoute = createRootRouteWithContext<{ queryClient: QueryClient; router: RouteMatcher }>()({
  component: Outlet,
});

/**
 * The page for a visitor with no session: one line saying to run `grove upheap open`, which opens the app signed in.
 * Outside the app's shell. With a session it goes to the app, so reloading it after signing in again does. It asks the
 * API past the query cache, whose handler of a `401` leads here.
 */
const signedOutRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/signed-out",
  beforeLoad: async ({ location }) => {
    const me = await api.GET("/api/v1/me").catch(() => undefined);
    // The code of a worker, which the link that led here brought.
    if (me?.data && location.hash) throw redirect({ to: "/let-in-worker", hash: location.hash, replace: true });
    if (me?.data) throw redirect({ to: "/", replace: true });
  },
  component: SignedOutPage,
});

/** Whether `pathname` is the signed-out page's, by the router's matching. */
export function isSignedOutPath(router: ReturnType<typeof useRouter>, pathname: string): boolean {
  return router.matchRoutes(pathname, {}).some((match) => match.routeId === signedOutRoute.id);
}

/** The page that lets a worker in, whose address has the worker's code after `#`, which no server sees. */
const LET_IN_WORKER = "/let-in-worker";

type At = { pathname: string; hash: string };

/** The way from `location` to the signed-out page, which keeps a worker's code for when the person is signed in. */
export const toSignedOut = ({ pathname, hash }: At) => ({
  to: "/signed-out" as const,
  hash: pathname.endsWith(LET_IN_WORKER) ? hash : "",
  replace: true,
});

/** Sends someone who isn't signed in to the signed-out page. */
async function requireSignIn({
  context,
  location,
}: {
  context: { queryClient: QueryClient };
  location: At;
}): Promise<void> {
  try {
    await context.queryClient.ensureQueryData(meQuery);
  } catch (error) {
    if (isUnauthenticated(error)) throw redirect(toSignedOut(location));
    throw error;
  }
}

const appRoute = createRoute({
  getParentRoute: () => rootRoute,
  id: "app",
  beforeLoad: requireSignIn,
  component: AppLayout,
});

/**
 * An HTML block of a version of a document, alone and full width, in a page of its own (ux.md, Documents). Outside the
 * app's shell, with a bar of its own above the frame, so the frame takes the window's full width. The block is always
 * in a frame: its own address is served to frames only, and the frame can't navigate this tab.
 */
const htmlBlockRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/teams/$team/heaps/$heap/items/$item/$document/versions/$version/blocks/$key",
  beforeLoad: requireSignIn,
  component: function HtmlBlockRoute() {
    const { team, heap, item, document, version, key } = htmlBlockRoute.useParams();
    const number = documentNumber(document);
    const versionNumber = /^[1-9]\d*$/.test(version) ? Number(version) : undefined;
    if (number === undefined || versionNumber === undefined) {
      return <NotFound heading="Page not found" line="There's nothing at this address." />;
    }
    return (
      <HtmlBlockPage
        heap={{ team, heap }}
        item={item}
        number={number}
        version={versionNumber}
        address={htmlBlockAddress({ team, heap }, item, number, versionNumber, key)}
      />
    );
  },
});

const indexRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/",
  beforeLoad: async ({ context }) => {
    const me = await context.queryClient.ensureQueryData(meQuery);
    // The person's default heap, while it is active and still one of theirs; otherwise the first active heap of the
    // first team that has one.
    const heaps = me.teams.flatMap((team) => team.heaps.map((heap) => ({ team, heap })));
    const start =
      heaps.find(({ heap }) => heap.id === me.default_heap && !heap.archived) ??
      heaps.find(({ heap }) => !heap.archived);
    if (start) {
      throw redirect({
        to: "/teams/$team/heaps/$heap",
        params: { team: start.team.slug, heap: start.heap.slug },
      });
    }
  },
  component: function NoHeaps() {
    return (
      <p className="py-16 text-center text-stone-500">
        You don't have any heaps yet.{" "}
        <Link to="/teams" className={linkClass}>
          Create a team
        </Link>{" "}
        to start one.
      </p>
    );
  },
});

const heapRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/teams/$team/heaps/$heap",
  validateSearch: parseListSearch,
  component: function HeapRoute() {
    const { team, heap } = heapRoute.useParams();
    // The item route is a child, so the list stays mounted, and keeps its place, while an item opens over it.
    const { item } = useParams({ strict: false });
    // The heap under this one that the open item is in, set by the item route.
    const { in: itemHeap } = useSearch({ strict: false });
    const view = heapRoute.useSearch();
    const navigate = heapRoute.useNavigate();
    // A new key per heap resets the session-stable ranking time. View changes replace the history entry, so Back
    // leaves the list instead of stepping through filter clicks.
    return (
      <HeapPage
        key={`${team}/${heap}`}
        heap={{ team, heap }}
        itemKey={item}
        itemHeap={itemHeap}
        view={view}
        // Select mode stays, so changing the view doesn't leave it; the rest of the history state goes, as before.
        onViewChange={(next) =>
          void navigate({
            // The open item stays: `in` is not a view setting, but without it the item would be another one.
            // (The route's own search type doesn't list the item route's `in`.)
            search: { ...parseListSearch(next), in: itemHeap } as ListSearch,
            replace: true,
            state: (prev) => (prev.selecting ? { selecting: true } : {}),
          })
        }
      />
    );
  },
});

/** An item, by its key, open over its heap's list (ux.md, The item). `HeapPage` shows it. */
const itemRoute = createRoute({
  getParentRoute: () => heapRoute,
  path: "items/$item",
  // `full=1` shows the item full screen (ux.md, The item); any other value means nothing.
  // `in` is the slug of the heap under this one that the item is in, when the list shows its items too (ux.md, The list).
  validateSearch: (search: Record<string, unknown>): { full?: 1; in?: string } => ({
    ...(search.full === 1 || search.full === "1" ? { full: 1 as const } : {}),
    ...(typeof search.in === "string" && search.in !== "" ? { in: search.in } : {}),
  }),
});

function isPositiveInteger(value: unknown): value is number {
  return typeof value === "number" && Number.isInteger(value) && value > 0;
}

/** `d3` as a document's number, 3; anything else isn't a document. */
function documentNumber(segment: string): number | undefined {
  const match = /^d([1-9]\d*)$/.exec(segment);
  return match ? Number(match[1]) : undefined;
}

/**
 * A document of an item, by its number as `d1`, on a page of its own (ux.md, Documents). `v` is the version to read, a
 * positive integer; without it, the latest. `from`, also a positive integer, turns on the Show changes view: the
 * version compared with version `from`.
 */
const documentRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/teams/$team/heaps/$heap/items/$item/$document",
  validateSearch: (search: Record<string, unknown>): { v?: number; from?: number } => ({
    ...(isPositiveInteger(search.v) ? { v: search.v } : {}),
    ...(isPositiveInteger(search.from) ? { from: search.from } : {}),
  }),
  component: function DocumentRoute() {
    const { team, heap, item, document } = documentRoute.useParams();
    const { v, from } = documentRoute.useSearch();
    const navigate = documentRoute.useNavigate();
    const number = documentNumber(document);
    if (number === undefined) {
      return <NotFound heading="Page not found" line="There's nothing at this address." />;
    }
    // Each pick is a step of the history, so Back returns to the version or view before.
    return (
      <DocumentPage
        key={`${team}/${heap}/${item}/${number}`}
        heap={{ team, heap }}
        item={item}
        number={number}
        version={v}
        from={from}
        onSearch={(next) => void navigate({ search: next })}
      />
    );
  },
});

const closedRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/teams/$team/heaps/$heap/closed",
  component: function ClosedRoute() {
    const { team, heap } = closedRoute.useParams();
    return <ClosedPage heap={{ team, heap }} />;
  },
});

/** The heap's settings, a tab per child route (ux.md, Heap settings). */
const heapSettingsRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/teams/$team/heaps/$heap/settings",
  component: function HeapSettingsRoute() {
    const { team, heap } = heapSettingsRoute.useParams();
    const record = useHeap({ team, heap });
    // Another heap starts afresh, but a new link name for this one keeps the page as it is, with focus where it was.
    // So it's keyed by the heap's ID, and waits for it rather than rendering once under another key. A new link
    // name's heap is already cached under it, so it doesn't load again.
    // A failed refetch keeps the heap it had, so the page stays; the error shows only when there's no heap to show.
    if (record.data) return <HeapSettingsLayout key={record.data.id} heap={{ team, heap }} />;
    if (record.isError) {
      if (isNotFound(record.error)) return <HeapNotFound />;
      return <PageError error={record.error} />;
    }
    return <Centred>Loading…</Centred>;
  },
});

const heapGeneralSettingsRoute = createRoute({
  getParentRoute: () => heapSettingsRoute,
  path: "/",
  component: function HeapGeneralSettingsRoute() {
    const { team, heap } = heapGeneralSettingsRoute.useParams();
    return <HeapGeneralSettings heap={{ team, heap }} />;
  },
});

const heapContextSettingsRoute = createRoute({
  getParentRoute: () => heapSettingsRoute,
  path: "context",
  component: function HeapContextSettingsRoute() {
    const { team, heap } = heapContextSettingsRoute.useParams();
    return <HeapContextSettings heap={{ team, heap }} />;
  },
});

const tagsRoute = createRoute({
  getParentRoute: () => heapSettingsRoute,
  path: "tags",
  component: function TagsRoute() {
    const { team, heap } = tagsRoute.useParams();
    return <TagsPage heap={{ team, heap }} />;
  },
});

const rankingRoute = createRoute({
  getParentRoute: () => heapSettingsRoute,
  path: "ranking",
  component: function RankingRoute() {
    const { team, heap } = rankingRoute.useParams();
    return <HeapRankingSettings heap={{ team, heap }} />;
  },
});

// Tags were the heap's own page before it became a tab of its settings; links to it still work.
const oldTagsRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/teams/$team/heaps/$heap/tags",
  beforeLoad: ({ params }) => {
    throw redirect({ to: "/teams/$team/heaps/$heap/settings/tags", params, replace: true });
  },
});

const heapActivityRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/teams/$team/heaps/$heap/activity",
  component: function HeapActivityRoute() {
    const { team, heap } = heapActivityRoute.useParams();
    return <HeapActivityPage key={`${team}/${heap}`} heap={{ team, heap }} />;
  },
});

const teamsRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/teams",
  component: TeamsPage,
});

const teamRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/teams/$team",
  component: function TeamRoute() {
    const { team } = teamRoute.useParams();
    return <TeamPage key={team} team={team} />;
  },
});

const teamActivityRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/teams/$team/activity",
  component: function TeamActivityRoute() {
    const { team } = teamActivityRoute.useParams();
    return <TeamActivityPage key={team} team={team} />;
  },
});

// Short links (architecture.md, Handles): the handles alone, in fixed positions, swapped for the full path as they open.
// The router does it, so the server needs no route for them.
const shortTeamRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/h/$team",
  beforeLoad: ({ params }) => {
    throw redirect({ to: "/teams/$team", params, replace: true });
  },
});

const shortHeapRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/h/$team/$heap",
  beforeLoad: ({ params }) => {
    throw redirect({ to: "/teams/$team/heaps/$heap", params, replace: true });
  },
});

const shortItemRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/h/$team/$heap/$item",
  beforeLoad: ({ params }) => {
    throw redirect({ to: "/teams/$team/heaps/$heap/items/$item", params, replace: true });
  },
});

const shortDocumentRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/h/$team/$heap/$item/$document",
  validateSearch: documentRoute.options.validateSearch,
  beforeLoad: ({ params, search }) => {
    throw redirect({
      to: "/teams/$team/heaps/$heap/items/$item/$document",
      params,
      search,
      replace: true,
    });
  },
});

/** What agents finished, across the heaps (ux.md, Agents). */
const agentsRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/agents",
  component: AgentsPage,
});

/** Letting a worker in by the code it shows (ux.md, Agents): the link the worker shows has it after `#`. */
const letInWorkerRoute = createRoute({
  getParentRoute: () => appRoute,
  path: LET_IN_WORKER,
  component: function LetInWorkerRoute() {
    const code = useLocation({ select: (location) => location.hash });
    const navigate = letInWorkerRoute.useNavigate();
    return <LetInWorkerPage code={code} onCode={(next) => void navigate({ hash: next, replace: true })} />;
  },
});

/** Every open question across the heaps (ux.md, Waiting for me). */
const waitingRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/waiting",
  component: WaitingPage,
});

/**
 * Every open item across the heaps in one list (ux.md, All items). The item open over it is in the search, as
 * `team/heap/key`, because a key is only unique within its heap.
 */
const allRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/all",
  validateSearch: parseAcrossSearch,
  component: function AllRoute() {
    const view = allRoute.useSearch();
    const navigate = allRoute.useNavigate();
    // View changes replace the history entry, as the heap list's do, and the open item stays open. Choosing another
    // team is a step of its own, so Back returns to the list as it was.
    return (
      <AllItemsPage
        view={view}
        onViewChange={(next) =>
          void navigate({
            search: parseAcrossSearch({ ...next, item: view.item }),
            replace: next.team === view.team,
          })
        }
      />
    );
  },
});

/** The team a page across heaps is limited to: `?team=<slug>`, and nothing else. */
const parseAcrossTeam = (search: Record<string, unknown>): { team?: string } =>
  typeof search.team === "string" && search.team !== "" ? { team: search.team } : {};

/** The closed items of every heap, or of one team's (ux.md, All items). */
const allClosedRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/all/closed",
  validateSearch: parseAcrossTeam,
  component: function AllClosedRoute() {
    return <AllClosedPage team={allClosedRoute.useSearch().team} />;
  },
});

/** What happened in every heap, or in one team's (ux.md, All items). */
const allActivityRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/all/activity",
  validateSearch: parseAcrossTeam,
  component: function AllActivityRoute() {
    return <AllActivityPage team={allActivityRoute.useSearch().team} />;
  },
});

const accountRoute = createRoute({ getParentRoute: () => appRoute, path: "/account", component: AccountPage });

/** Any address nothing else answers. Under the app, so it signs in first and shows inside the shell. */
const notFoundRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "$",
  component: () => (
    <NotFound
      heading="Page not found"
      line="There's nothing at this address. Check the link, or start again from Waiting for me."
    />
  ),
});

const routeTree = rootRoute.addChildren([
  signedOutRoute,
  shortTeamRoute,
  shortHeapRoute,
  shortItemRoute,
  shortDocumentRoute,
  htmlBlockRoute,
  appRoute.addChildren([
    indexRoute,
    heapRoute.addChildren([itemRoute]),
    documentRoute,
    closedRoute,
    heapSettingsRoute.addChildren([heapGeneralSettingsRoute, heapContextSettingsRoute, tagsRoute, rankingRoute]),
    oldTagsRoute,
    heapActivityRoute,
    teamsRoute,
    teamRoute,
    teamActivityRoute,
    waitingRoute,
    agentsRoute,
    letInWorkerRoute,
    allRoute,
    allClosedRoute,
    allActivityRoute,
    accountRoute,
    notFoundRoute,
  ]),
]);

export function createAppRouter(queryClient: QueryClient) {
  // Route options see the router's context but not the router, so it carries the one thing they need of it.
  const created: { router?: AnyRouter } = {};
  const matcher: RouteMatcher = {
    matchRoutes: (pathname, search) => created.router?.matchRoutes(pathname, search) ?? [],
  };
  const router = createRouter({
    routeTree,
    context: { queryClient, router: matcher },
    defaultPreload: "intent",
    // Vite's base, which is the root unless the app is built for another.
    basepath: import.meta.env.BASE_URL,
  });
  created.router = router;
  return router;
}

declare module "@tanstack/react-router" {
  interface Register {
    router: ReturnType<typeof createAppRouter>;
  }
}

declare module "@tanstack/history" {
  interface HistoryState {
    /** Set on the way into an item from a page of the app, so closing the item goes back there. */
    closesBack?: boolean;
    /** Set on the way from an item's pane to its full screen, so leaving full screen goes back to the pane. */
    fullBack?: boolean;
    /** Set on the entry of a heap's list in select mode, so Back leaves select mode. */
    selecting?: boolean;
    /** Set on the entry the Find palette opens, so Back closes it. */
    finding?: boolean;
    /** Set on each click of an agent's mark in a history, so a second click on the same run is a new location. */
    runLinkedAt?: number;
  }
}
