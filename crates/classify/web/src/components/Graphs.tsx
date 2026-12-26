// The graphs the classifier is on for, and those with suggestions, each with what waits in it.
import { leaveIfSignedOut } from "@grove/web-shared/http";
import { Centred, ErrorText } from "@grove/web-shared/ui/states";
import { pageTitleClass } from "@grove/web-shared/ui/text";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useEffect } from "react";

import { graphsQuery, type GraphEntry } from "../api";
import { LastRun, Waiting } from "./Standing";

function Entry({ graph }: { graph: GraphEntry }) {
  if (graph.problem !== undefined) {
    return (
      <div className="flex flex-col gap-1 p-4">
        <span className="font-semibold text-muted">{graph.name}</span>
        <span className="text-sm text-overdue-ink">{graph.problem}</span>
      </div>
    );
  }
  return (
    <Link
      to="/g/$graph/$"
      params={{ graph: graph.name, _splat: "" }}
      className="flex flex-col gap-1 rounded-xl p-4 hover:bg-line/40"
    >
      <span className="flex items-baseline justify-between gap-3">
        <span className="font-semibold">{graph.name}</span>
        <span className={graph.attention ? "text-accent-ink" : "text-muted"}>{graph.line}</span>
      </span>
      <Waiting count={graph.waiting ?? 0} />
      <LastRun why={graph.last_run} />
    </Link>
  );
}

export function Graphs() {
  const graphs = useQuery(graphsQuery);
  useEffect(() => {
    document.title = "Go over";
  }, []);
  useEffect(() => leaveIfSignedOut(graphs.error), [graphs.error]);
  if (graphs.isPending) return <Centred>Counting…</Centred>;
  if (!graphs.data) return <ErrorText error={graphs.error} />;
  if (graphs.data.length === 0) {
    return (
      <Centred>
        The classifier isn't on for any graph. Turn it on in Grove's settings, or run{" "}
        <code className="font-mono">grove extensions enable classify --graph &lt;folder&gt;</code>.
      </Centred>
    );
  }
  return (
    <main className="mx-auto flex max-w-2xl flex-col gap-4 px-4 py-8">
      <h1 className={pageTitleClass}>Go over what was suggested</h1>
      <ul className="divide-y divide-line rounded-xl border border-line bg-surface">
        {graphs.data.map((graph) => (
          <li key={graph.name}>
            <Entry graph={graph} />
          </li>
        ))}
      </ul>
    </main>
  );
}
