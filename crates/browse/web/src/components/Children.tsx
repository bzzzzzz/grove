// The records directly under the one on screen, as Upheap shows the heaps under a heap (docs/dev/upheap/ux.md, The
// list): a card of rows that open them. One that holds others has its icon in a tile, how many records it holds and a
// chevron; the files come after those, quieter.
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ErrorText } from "@grove/web-shared/ui/states";
import { ChevronRight } from "lucide-react";

import { childrenQuery, countsQuery, fullName, isFile, type Child, type Count } from "../api";
import { RecordIcon } from "./RecordIcon";
import { RecordName } from "./RecordName";

/** "3 records" when nothing is below those, "3 records · 15 in all" when there is. */
function countText({ children, below }: Count): string {
  const own = children === 1 ? "1 record" : `${children} records`;
  return below > children ? `${own} · ${below} in all` : own;
}

function FolderRow({ graph, folder, count }: { graph: string; folder: Child; count?: Count }) {
  return (
    <Link
      to="/g/$graph/$"
      params={{ graph, _splat: folder.path }}
      className="flex min-h-11 items-center gap-2.5 px-2.5 py-2 text-sm hover:bg-sunken focus-visible:-outline-offset-2"
    >
      <span className="flex size-6 shrink-0 items-center justify-center rounded-md bg-sunken text-ink-soft">
        <RecordIcon mediaType={folder.mediaType} className="size-3.5" />
      </span>
      <span className="min-w-0 flex-1 font-medium break-words">{folder.title}</span>
      {count && count.children > 0 && (
        <span className="shrink-0 text-[13px] text-muted tabular-nums">{countText(count)}</span>
      )}
      <ChevronRight aria-hidden="true" className="size-4 shrink-0 text-muted" />
    </Link>
  );
}

function FileRow({ graph, file }: { graph: string; file: Child }) {
  return (
    <Link
      to="/g/$graph/$"
      params={{ graph, _splat: file.path }}
      aria-label={fullName(file)}
      title={fullName(file)}
      className="flex min-h-9 items-center gap-2.5 bg-sunken px-2.5 text-sm text-ink-soft hover:bg-line/60 hover:text-ink focus-visible:-outline-offset-2 pointer-coarse:min-h-11"
    >
      {/* As wide as a folder's tile, so the names line up. */}
      <span className="flex size-6 shrink-0 items-center justify-center text-muted">
        <RecordIcon mediaType={file.mediaType} className="size-4" />
      </span>
      <RecordName child={file} />
    </Link>
  );
}

export function Children({ graph, path }: { graph: string; path: string }) {
  const children = useQuery(childrenQuery(graph, path));
  // The counts join the rows, and nothing moves when they do.
  const counts = useQuery(countsQuery(graph, path));
  if (children.isPending) return <p className="late text-sm text-muted">Loading…</p>;
  if (children.isError) return <ErrorText error={children.error} />;
  return (
    <ul className="overflow-hidden rounded-xl border border-line bg-surface">
      {children.data.map((child) => (
        <li key={child.path} className="border-t border-line first:border-t-0">
          {isFile(child) ? (
            <FileRow graph={graph} file={child} />
          ) : (
            <FolderRow graph={graph} folder={child} count={counts.data?.find((one) => one.path === child.path)} />
          )}
        </li>
      ))}
    </ul>
  );
}
