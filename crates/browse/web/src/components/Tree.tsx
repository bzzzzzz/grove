// The graph's tree, read one level at a time: a record's children are asked for when it is opened. The record on
// screen is highlighted, and the records above it are open.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ChevronRight } from "lucide-react";
import { rowClass } from "@grove/web-shared/ui/row";
import { useState } from "react";

import { childrenQuery, fullName, type Child } from "../api";
import { RecordIcon } from "./RecordIcon";
import { RecordName } from "./RecordName";

function Node({ graph, child, current, depth }: { graph: string; child: Child; current: string; depth: number }) {
  const above = current.startsWith(`${child.path}/`);
  // Opened or closed by hand, on the page it was done on; going to a record below opens it again.
  const [toggled, setToggled] = useState<{ open: boolean; at: string } | null>(null);
  const open = child.hasChildren && (toggled && (toggled.at === current || !above) ? toggled.open : above);
  const isCurrent = child.path === current;
  const queryClient = useQueryClient();
  // As the pointer comes over it, so that it opens at once.
  const preload = () => {
    if (child.hasChildren && !open) void queryClient.prefetchQuery(childrenQuery(graph, child.path));
  };
  return (
    <li>
      <div
        className="flex items-center"
        onPointerEnter={preload}
        onFocus={preload}
        style={{ paddingLeft: `${depth * 0.75}rem` }}
      >
        {child.hasChildren ? (
          <button
            type="button"
            aria-expanded={open}
            aria-label={`${open ? "Close" : "Open"} ${child.title}`}
            onClick={() => setToggled({ open: !open, at: current })}
            className="flex size-6 shrink-0 cursor-pointer items-center justify-center rounded text-muted hover:text-ink pointer-coarse:size-11"
          >
            <ChevronRight
              aria-hidden="true"
              className={`size-3.5 motion-safe:transition-transform ${open ? "rotate-90" : ""}`}
            />
          </button>
        ) : (
          <span aria-hidden="true" className="size-6 shrink-0 pointer-coarse:size-11" />
        )}
        <Link
          to="/g/$graph/$"
          params={{ graph, _splat: child.path }}
          aria-label={fullName(child)}
          aria-current={isCurrent ? "page" : undefined}
          onClick={() => child.hasChildren && setToggled({ open: true, at: child.path })}
          className={`flex-1 ${rowClass(isCurrent)}`}
        >
          <RecordIcon mediaType={child.mediaType} className="size-4 shrink-0 text-muted" />
          <RecordName child={child} />
        </Link>
      </div>
      {open && <Level graph={graph} path={child.path} current={current} depth={depth + 1} />}
    </li>
  );
}

function Level({ graph, path, current, depth }: { graph: string; path: string; current: string; depth: number }) {
  const children = useQuery(childrenQuery(graph, path));
  const indent = { paddingLeft: `${depth * 0.75 + 1.5}rem` };
  if (children.isPending) {
    return (
      <p className="py-1 text-xs text-muted" style={indent}>
        <span className="late">Loading…</span>
      </p>
    );
  }
  if (children.isError) {
    return (
      <p role="alert" className="py-1 text-xs text-overdue-ink" style={indent}>
        {children.error.message}
      </p>
    );
  }
  if (children.data.length === 0 && depth === 0) {
    return <p className="px-2 py-1 text-sm text-muted">The graph is empty.</p>;
  }
  return (
    <ul className="flex flex-col gap-px">
      {children.data.map((child) => (
        <Node key={child.path} graph={graph} child={child} current={current} depth={depth} />
      ))}
    </ul>
  );
}

export function Tree({ graph, current }: { graph: string; current: string }) {
  return <Level graph={graph} path="" current={current} depth={0} />;
}
