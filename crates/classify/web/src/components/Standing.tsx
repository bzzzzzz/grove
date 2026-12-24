// How a graph's classifier stands, beside what there is to go over.

export function Waiting({ count }: { count: number }) {
  if (count === 0) return null;
  return <span className="text-sm text-muted">{count} in the inbox, not classified yet</span>;
}

/** Why the last run failed, which may hold many lines of what the agent said. */
export function LastRun({ why }: { why: string | null | undefined }) {
  if (!why) return null;
  return (
    <span title={why} className="line-clamp-3 text-sm break-words text-overdue-ink">
      The last run failed: {why}
    </span>
  );
}
