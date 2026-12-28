// The records of a graph with a part that an agent wrote and nobody has confirmed. Each is confirmed on its own page,
// where what was written can be seen.
import { ErrorText } from "@grove/web-shared/ui/states";
import { pageSubtitleClass, pageTitleClass } from "@grove/web-shared/ui/text";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ChevronRight } from "lucide-react";

import { unconfirmedQuery, type Unconfirmed } from "../api";
import { partName } from "../parts";

function Row({ graph, record }: { graph: string; record: Unconfirmed }) {
  const above = record.path.split("/").slice(0, -1).join(" / ");
  return (
    <Link
      to="/g/$graph/$"
      params={{ graph, _splat: record.path }}
      className="flex min-h-11 items-center gap-2.5 px-3 py-2 text-sm hover:bg-sunken focus-visible:-outline-offset-2"
    >
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="break-words">
          <span className="font-medium">{record.title}</span>
          {above !== "" && <span className="text-[13px] text-muted"> in {above}</span>}
        </span>
        <span className="text-[13px] break-words text-muted">{record.parts.map(partName).join(" · ")}</span>
      </span>
      <ChevronRight aria-hidden="true" className="size-4 shrink-0 text-muted" />
    </Link>
  );
}

export function ToConfirm({ graph }: { graph: string }) {
  const read = useQuery(unconfirmedQuery(graph));
  return (
    <div className="flex max-w-3xl flex-col gap-4 pt-4">
      <header>
        <h1 className={pageTitleClass}>To confirm</h1>
        <p className={pageSubtitleClass}>
          What an agent wrote in {graph} and nobody has confirmed. Open one to see it.
        </p>
      </header>
      {read.isPending ? (
        <p className="late text-sm text-muted">Loading…</p>
      ) : read.data === undefined ? (
        <ErrorText error={read.error} />
      ) : read.data.length === 0 ? (
        <p className="text-sm text-muted">Nothing to confirm.</p>
      ) : (
        <ul aria-label="Records to confirm" className="overflow-hidden rounded-xl border border-line bg-surface">
          {read.data.map((record) => (
            <li key={record.path} className="border-t border-line first:border-t-0">
              <Row graph={graph} record={record} />
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
